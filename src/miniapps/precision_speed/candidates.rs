use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    num::NonZeroU32,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, SystemTime},
};

use axum::http::HeaderMap;
use loco_rs::{Error, Result};
use sea_orm::prelude::DateTimeUtc;
use tokio::time::{Instant, timeout};

use super::{
    catalog::{CandidateSnapshot, Catalog},
    ingress::{Ingress, IngressMode},
    ip_region::{COMMUNITY_V3_19_0, OfflineRegionLookup, RegionHint, RegionLookup},
};
use crate::platform::applications::{AppId, Binding, is_valid_key};

pub(crate) const NETWORK_TYPES: [&str; 7] = ["wifi", "2g", "3g", "4g", "5g", "unknown", "none"];

const WINDOW: Duration = Duration::from_secs(60);

#[derive(serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct CandidateSettings {
    requests_per_minute: NonZeroU32,
    query_timeout_ms: u64,
    ingress: IngressMode,
    trusted_proxies: Vec<IpAddr>,
    xdb_directory: Option<PathBuf>,
}

impl Default for CandidateSettings {
    fn default() -> Self {
        Self {
            requests_per_minute: NonZeroU32::new(600).unwrap_or(NonZeroU32::MIN),
            query_timeout_ms: 1000,
            ingress: IngressMode::Unknown,
            trusted_proxies: Vec::new(),
            xdb_directory: None,
        }
    }
}

impl CandidateSettings {
    fn validated_ingress(&self) -> Result<Ingress> {
        let invalid = || Error::string("精准测速候选设置无效");
        let proxies: Vec<_> = self
            .trusted_proxies
            .iter()
            .map(|ip| ip.to_canonical())
            .collect();
        if !(1..=1500).contains(&self.query_timeout_ms)
            || proxies
                .iter()
                .any(|ip| ip.is_unspecified() || ip.is_multicast())
        {
            return Err(invalid());
        }
        match self.ingress {
            IngressMode::Unknown if proxies.is_empty() => Ok(Ingress::Unknown),
            IngressMode::Direct if proxies.is_empty() => Ok(Ingress::Direct),
            IngressMode::Proxy if !proxies.is_empty() => Ok(Ingress::Proxy(proxies)),
            _ => Err(invalid()),
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        self.validated_ingress().map(|_| ())
    }
}

pub(crate) struct CandidateRuntime {
    apps: HashMap<String, (AppId, Quota)>,
    budget: Duration,
    limit: NonZeroU32,
    ingress: Ingress,
    region: OfflineRegionLookup,
}

#[derive(Default)]
struct Quota(Mutex<Option<(Instant, u32)>>);

impl Quota {
    fn take(&self, now: Instant, limit: NonZeroU32) -> std::result::Result<(), u64> {
        let mut quota = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (started, count) = quota.get_or_insert((now, 0));
        let elapsed = now.saturating_duration_since(*started);
        if elapsed >= WINDOW {
            *started = now;
            *count = 0;
        }
        if *count == limit.get() {
            let remaining = WINDOW - elapsed;
            return Err(remaining.as_secs() + u64::from(remaining.subsec_nanos() != 0));
        }
        *count += 1;
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CandidateError {
    NotFound,
    InvalidInput,
    Limited(u64),
    Unavailable,
}

#[derive(Default)]
struct Selection {
    has_system_proxy: Option<bool>,
    use_ip_hint: bool,
}

impl Selection {
    fn parse(raw: Option<&str>) -> Option<Self> {
        let mut query = Self::default();
        let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
            return Some(query);
        };
        if raw.len() > 512
            || raw.as_bytes().iter().enumerate().any(|(i, &b)| {
                b == b'%'
                    && !raw
                        .as_bytes()
                        .get(i + 1..i + 3)
                        .is_some_and(|pair| pair.iter().all(u8::is_ascii_hexdigit))
            })
        {
            return None;
        }
        for item in raw.split('&') {
            if !item.contains('=') {
                return None;
            }
        }
        let mut seen = 0;
        for (key, value) in url::form_urlencoded::parse(raw.as_bytes()) {
            let bit = match (key.as_ref(), value.as_ref()) {
                ("network_type", network) if NETWORK_TYPES.contains(&network) => 1,
                ("has_system_proxy", "true" | "false") => {
                    query.has_system_proxy = Some(value == "true");
                    2
                }
                ("use_ip_hint", "true" | "false") => {
                    query.use_ip_hint = value == "true";
                    4
                }
                _ => return None,
            };
            if seen & bit != 0 {
                return None;
            }
            seen |= bit;
        }
        Some(query)
    }

    async fn hint(
        &self,
        ingress: &Ingress,
        lookup: &impl RegionLookup,
        peer: Option<SocketAddr>,
        headers: &HeaderMap,
    ) -> Option<RegionHint> {
        if !self.use_ip_hint || self.has_system_proxy == Some(true) {
            return None;
        }
        let Some(ip) = ingress.source(peer, headers) else {
            tracing::debug!(reason = "source_unavailable", "精准测速使用通用候选");
            return None;
        };
        let hint = lookup.lookup(ip).await;
        if hint.is_none() {
            tracing::debug!(reason = "region_unavailable", "精准测速使用通用候选");
        }
        hint
    }
}

impl CandidateRuntime {
    pub(crate) async fn prepare(
        settings: CandidateSettings,
        apps: impl Iterator<Item = &Binding>,
    ) -> Result<Self> {
        let apps: HashMap<_, _> = apps
            .map(|app| (app.key().to_owned(), (app.id(), Quota::default())))
            .collect();
        let ingress = settings.validated_ingress()?;
        let region = OfflineRegionLookup::default();
        if !apps.is_empty()
            && let Some(directory) = settings.xdb_directory
            && region.reload(directory, COMMUNITY_V3_19_0).await.is_err()
        {
            tracing::warn!("精准测速双栈归属数据不可用");
        }
        Ok(Self {
            apps,
            budget: Duration::from_millis(settings.query_timeout_ms),
            limit: settings.requests_per_minute,
            ingress,
            region,
        })
    }

    pub(crate) async fn read(
        &self,
        db: &sea_orm::DatabaseConnection,
        app: &str,
        raw: Option<&str>,
        peer: Option<SocketAddr>,
        headers: &HeaderMap,
    ) -> std::result::Result<CandidateSnapshot, CandidateError> {
        let (app, quota) = is_valid_key(app)
            .then(|| self.apps.get(app))
            .flatten()
            .ok_or(CandidateError::NotFound)?;
        let selection = Selection::parse(raw).ok_or(CandidateError::InvalidInput)?;
        quota
            .take(Instant::now(), self.limit)
            .map_err(CandidateError::Limited)?;
        let hint = selection
            .hint(&self.ingress, &self.region, peer, headers)
            .await;
        match timeout(
            self.budget,
            Catalog::read_candidates(
                db,
                *app,
                DateTimeUtc::from(SystemTime::now()).fixed_offset(),
                hint.as_ref(),
            ),
        )
        .await
        {
            Ok(Ok(Some(snapshot))) => Ok(snapshot),
            outcome => {
                let reason = match outcome {
                    Ok(Ok(None)) => "no_candidates",
                    Ok(Err(_)) => "catalog_unavailable",
                    Err(_) => "catalog_timeout",
                    Ok(Ok(Some(_))) => unreachable!(),
                };
                tracing::debug!(reason, "精准测速候选不可用");
                Err(CandidateError::Unavailable)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_is_closed_and_decoded_before_duplicate_check() {
        for good in [
            "",
            "network_type=none",
            "network_type=%32g&has_system_proxy=false&use_ip_hint=true",
        ] {
            assert!(Selection::parse(Some(good)).is_some(), "{good}");
        }
        for bad in [
            "ip=8.8.8.8",
            "network_type=WIFI",
            "use_ip_hint=1",
            "has_system_proxy=False",
            "has_system_proxy",
            "network_type=%",
            "network_type=%FF",
            "network_type=%XZ",
            "use_ip_hint=true&use%5fip_hint=true",
            "&use_ip_hint=true",
            "use_ip_hint=true&",
        ] {
            assert!(Selection::parse(Some(bad)).is_none(), "{bad}");
        }
        assert_eq!(Selection::parse(None).unwrap().has_system_proxy, None);
    }

    #[tokio::test]
    async fn consent_and_transport_gate_both_address_families_before_offline_lookup() {
        struct Regions(Mutex<Vec<IpAddr>>);
        #[async_trait::async_trait]
        impl RegionLookup for Regions {
            async fn lookup(&self, ip: IpAddr) -> Option<RegionHint> {
                self.0.lock().unwrap().push(ip);
                Some(RegionHint {
                    province: Some(if ip.is_ipv4() { "广东" } else { "上海" }.into()),
                    ..RegionHint::default()
                })
            }
        }
        let regions = Regions(Mutex::new(Vec::new()));
        let peer = Some("127.0.0.1:123".parse().unwrap());
        let proxy = Ingress::Proxy(vec!["127.0.0.1".parse().unwrap()]);
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "9.9.9.9".parse().unwrap());
        let consent = Selection::parse(Some("use_ip_hint=true")).unwrap();
        assert_eq!(consent.hint(&proxy, &regions, peer, &headers).await, None);
        for (ip, province) in [("8.8.4.4", "广东"), ("2400:3200::1", "上海")] {
            headers.insert("x-precision-speed-client-ip", ip.parse().unwrap());
            for raw in [
                None,
                Some("use_ip_hint=false"),
                Some("use_ip_hint=true&has_system_proxy=true"),
            ] {
                assert_eq!(
                    Selection::parse(raw)
                        .unwrap()
                        .hint(&proxy, &regions, peer, &headers)
                        .await,
                    None
                );
            }
            assert_eq!(
                consent
                    .hint(&proxy, &regions, peer, &headers)
                    .await
                    .unwrap()
                    .province
                    .as_deref(),
                Some(province)
            );
            assert_eq!(
                consent
                    .hint(&proxy, &OfflineRegionLookup::default(), peer, &headers)
                    .await,
                None
            );
        }
        assert_eq!(
            *regions.0.lock().unwrap(),
            ["8.8.4.4", "2400:3200::1"].map(|ip| ip.parse::<IpAddr>().unwrap())
        );
    }

    #[test]
    fn application_quota_is_atomic_and_uses_ceiling_seconds() {
        let a = Quota::default();
        let b = Quota::default();
        let now = Instant::now();
        let limit = NonZeroU32::new(4).unwrap();
        let winners = std::thread::scope(|scope| {
            (0..16)
                .map(|_| scope.spawn(|| a.take(now, limit)))
                .collect::<Vec<_>>()
                .into_iter()
                .filter_map(|thread| thread.join().unwrap().ok())
                .count()
        });
        assert_eq!(winners, 4);
        assert_eq!(a.take(now, limit), Err(60));
        assert_eq!(a.take(now + Duration::from_millis(59100), limit), Err(1));
        assert_eq!(b.take(now, limit), Ok(()));
        assert_eq!(a.take(now + WINDOW, limit), Ok(()));
    }
}
