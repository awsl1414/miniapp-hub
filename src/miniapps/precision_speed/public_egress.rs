use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    num::NonZeroU32,
    sync::{Arc, Mutex},
};

use axum::http::HeaderMap;
use tokio::time::Instant;

use super::{ingress::Ingress, public_read::QuotaWindow};
use crate::platform::{
    applications::{AppId, Product, ProductBindings},
    query::{KeyIssue, rejected_keys},
};

#[derive(serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct PublicEgressSettings {
    enabled: bool,
    requests_per_minute: NonZeroU32,
}

impl Default for PublicEgressSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            requests_per_minute: NonZeroU32::new(60).unwrap_or(NonZeroU32::MIN),
        }
    }
}

pub(crate) struct PublicEgress {
    settings: PublicEgressSettings,
    ingress: Arc<Ingress>,
    apps: HashMap<AppId, Mutex<QuotaWindow>>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PublicEgressError {
    NotFound,
    BadRequest,
    /// 自查不接受任何查询键，逐条回显被拒绝的键名。
    InvalidInput(Vec<KeyIssue>),
    Limited(u64),
    Unavailable,
}

impl PublicEgress {
    pub(crate) fn new(
        settings: PublicEgressSettings,
        ingress: Arc<Ingress>,
        products: &ProductBindings,
        apps: impl IntoIterator<Item = AppId>,
    ) -> Self {
        let apps = apps
            .into_iter()
            .filter(|&app| products.product_for(app) == Some(Product::PrecisionSpeed))
            .map(|app| (app, Mutex::default()))
            .collect();
        Self {
            settings,
            ingress,
            apps,
        }
    }

    pub(crate) fn read(
        &self,
        app: AppId,
        raw_query: Option<&str>,
        peer: Option<SocketAddr>,
        headers: &HeaderMap,
    ) -> Result<IpAddr, PublicEgressError> {
        self.read_at(
            app,
            raw_query,
            || self.ingress.source(peer, headers),
            Instant::now,
        )
    }

    fn read_at(
        &self,
        app: AppId,
        raw_query: Option<&str>,
        source: impl FnOnce() -> Option<IpAddr>,
        now: impl FnOnce() -> Instant,
    ) -> Result<IpAddr, PublicEgressError> {
        let quota = self.apps.get(&app).ok_or(PublicEgressError::NotFound)?;
        if let Some(raw) = raw_query.filter(|raw| !raw.is_empty()) {
            return Err(reject(raw));
        }
        quota
            .lock()
            .map_err(|_| PublicEgressError::Unavailable)?
            .take(now(), self.settings.requests_per_minute)
            .map_err(PublicEgressError::Limited)?;
        if !self.settings.enabled {
            return Err(PublicEgressError::Unavailable);
        }
        source().ok_or(PublicEgressError::Unavailable)
    }
}

/// 把拒绝原因换成带键名的错误。
fn reject(raw: &str) -> PublicEgressError {
    match rejected_keys(raw) {
        Ok(issues) if !issues.is_empty() => PublicEgressError::InvalidInput(issues),
        // 空查询串已在上游放行，这里只防编码损坏。
        Ok(_) | Err(_) => PublicEgressError::BadRequest,
    }
}

#[cfg(test)]
#[path = "public_egress_tests.rs"]
mod tests;
