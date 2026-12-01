use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    num::NonZeroU32,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::http::HeaderMap;
use loco_rs::{Error, Result, app::AppContext};
use sea_orm::DatabaseConnection;
use tokio::time::{Instant, timeout_at};

use super::{
    catalog::publication_gate::{
        CandidatePublication, Unavailable,
        publication_snapshot::{self, CurrentPublication, EvidenceReader, TrustedSource},
    },
    ingress::{Ingress, IngressMode},
    ip_region::{COMMUNITY_V3_19_0, OfflineRegionLookup, RegionHint, RegionLookup},
};
use crate::platform::applications::{AppId, Binding};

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

#[async_trait::async_trait]
pub(crate) trait PublicationReader: Send + Sync {
    async fn current(
        &self,
        app: &Binding,
        hint: Option<&RegionHint>,
        now_ms: u64,
    ) -> std::result::Result<Option<CurrentPublication>, Unavailable>;
}

#[allow(dead_code, reason = "标准装配不注册未获准的权威来源")]
pub(crate) struct SnapshotReader {
    pub(crate) db: DatabaseConnection,
    pub(crate) sources: HashMap<AppId, TrustedSource>,
    pub(crate) evidence: Arc<dyn EvidenceReader>,
}

#[async_trait::async_trait]
impl PublicationReader for SnapshotReader {
    async fn current(
        &self,
        app: &Binding,
        _hint: Option<&RegionHint>,
        now_ms: u64,
    ) -> std::result::Result<Option<CurrentPublication>, Unavailable> {
        let Some(source) = self.sources.get(&app.id()) else {
            return Ok(None);
        };
        publication_snapshot::current(&self.db, source, self.evidence.as_ref(), app, now_ms).await
    }
}

pub(crate) struct CandidateRuntime {
    apps: HashMap<AppId, (Binding, Quota)>,
    budget: Duration,
    limit: NonZeroU32,
    ingress: Ingress,
    region: OfflineRegionLookup,
    source: Option<Arc<dyn PublicationReader>>,
    #[cfg(test)]
    fixture_now: Option<u64>,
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
    BadRequest,
    InvalidInput,
    Limited(u64),
    Unavailable,
}

#[derive(Debug, Default)]
struct Selection {
    has_system_proxy: Option<bool>,
    use_ip_hint: bool,
}

impl Selection {
    fn parse(raw: Option<&str>) -> std::result::Result<Self, CandidateError> {
        let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
            return Ok(Self::default());
        };
        let (mut proxy, mut hint, mut invalid) = (None, None, false);
        for part in raw.split('&') {
            let (key, value) = part.split_once('=').ok_or(CandidateError::BadRequest)?;
            let key = decode(key)?;
            let value = decode(value)?;
            match (key.as_str(), value.as_str()) {
                ("has_system_proxy", "true" | "false") => {
                    invalid |= proxy.replace(value == "true").is_some();
                }
                ("use_ip_hint", "true" | "false") => {
                    invalid |= hint.replace(value == "true").is_some();
                }
                _ => invalid = true,
            }
        }
        if invalid {
            return Err(CandidateError::InvalidInput);
        }
        Ok(Self {
            has_system_proxy: proxy,
            use_ip_hint: hint.unwrap_or(false),
        })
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
        lookup.lookup(ingress.source(peer, headers)?).await
    }
}

fn decode(raw: &str) -> std::result::Result<String, CandidateError> {
    let mut bytes = raw.bytes();
    let mut decoded = Vec::with_capacity(raw.len());
    let hex = |byte: Option<u8>| {
        byte.and_then(|b| char::from(b).to_digit(16))
            .ok_or(CandidateError::BadRequest)
    };
    while let Some(byte) = bytes.next() {
        decoded.push(match byte {
            b'%' => ((hex(bytes.next())? << 4) | hex(bytes.next())?) as u8,
            b'+' => b' ',
            _ => byte,
        });
    }
    String::from_utf8(decoded).map_err(|_| CandidateError::BadRequest)
}

impl CandidateRuntime {
    pub(crate) async fn prepare<'a>(
        settings: CandidateSettings,
        apps: impl Iterator<Item = &'a Binding>,
        source: Option<Arc<dyn PublicationReader>>,
    ) -> Result<Self> {
        let apps: HashMap<_, _> = apps
            .map(|app| (app.id(), (app.clone(), Quota::default())))
            .collect();
        let ingress = settings.validated_ingress()?;
        let region = OfflineRegionLookup::default();
        if !matches!(ingress, Ingress::Unknown)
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
            source,
            #[cfg(test)]
            fixture_now: None,
        })
    }

    pub(crate) fn get(ctx: &AppContext) -> Option<Arc<Self>> {
        ctx.shared_store.get()
    }

    fn now_ms(&self) -> std::result::Result<u64, CandidateError> {
        #[cfg(test)]
        if let Some(now) = self.fixture_now {
            return Ok(now);
        }
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|duration| duration.as_millis().try_into().ok())
            .ok_or(CandidateError::Unavailable)
    }

    pub(crate) async fn read(
        &self,
        app: AppId,
        raw: Option<&str>,
        peer: Option<SocketAddr>,
        headers: &HeaderMap,
    ) -> std::result::Result<CandidatePublication, CandidateError> {
        let (binding, quota) = self.apps.get(&app).ok_or(CandidateError::NotFound)?;
        let selection = Selection::parse(raw)?;
        quota
            .take(Instant::now(), self.limit)
            .map_err(CandidateError::Limited)?;
        let source = self.source.as_ref().ok_or(CandidateError::Unavailable)?;
        let deadline = Instant::now() + self.budget;
        let (publication, started_at_ms) = timeout_at(deadline, async {
            let hint = selection
                .hint(&self.ingress, &self.region, peer, headers)
                .await;
            let started_at_ms = self.now_ms()?;
            let publication = source
                .current(binding, hint.as_ref(), started_at_ms)
                .await
                .map_err(|_| CandidateError::Unavailable)?
                .ok_or(CandidateError::Unavailable)?;
            Ok((publication, started_at_ms))
        })
        .await
        .map_err(|_| CandidateError::Unavailable)??;
        let now_ms = self.now_ms()?;
        if now_ms < started_at_ms {
            return Err(CandidateError::Unavailable);
        }
        let result = self.project(binding, publication, now_ms);
        if Instant::now() >= deadline {
            return Err(CandidateError::Unavailable);
        }
        result
    }

    fn project(
        &self,
        binding: &Binding,
        publication: CurrentPublication,
        now: u64,
    ) -> std::result::Result<CandidatePublication, CandidateError> {
        let wechat_app = binding.wechat_app_id();
        #[cfg(test)]
        if self.fixture_now.is_some() {
            return publication
                .snapshot
                .project_fixture(wechat_app, &publication.hub_url, now)
                .map_err(|_| CandidateError::Unavailable);
        }
        publication
            .snapshot
            .project(wechat_app, &publication.hub_url, now)
            .map_err(|_| CandidateError::Unavailable)
    }
}

#[cfg(test)]
#[path = "candidate_tests.rs"]
mod tests;
