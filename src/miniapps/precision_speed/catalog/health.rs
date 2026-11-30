use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::Arc,
    time::{Duration, SystemTime},
};

use futures_util::{StreamExt, stream};
use reqwest::{ClientBuilder, StatusCode, Url, header};
use sea_orm::{
    DatabaseConnection,
    prelude::{DateTimeUtc, DateTimeWithTimeZone},
};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::Instant,
};

use crate::platform::applications::AppId;

use super::{Catalog, EndpointUrls, Observation, ProbeResult, ProbeTarget, Revision};

const REQUEST_BUDGET: Duration = Duration::from_secs(2);
const CONCURRENCY: usize = 4;
const HELLO: &[u8] = b"hello\n";
static PROBE_SLOTS: std::sync::LazyLock<Arc<Semaphore>> =
    std::sync::LazyLock::new(|| Arc::new(Semaphore::new(CONCURRENCY)));

#[derive(Default)]
pub(crate) struct Counts {
    pub recorded: usize,
    pub stale: usize,
    pub skipped: usize,
    pub failed: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("Precision Speed 健康作业存储失败")]
pub(crate) struct StorageFailure;

pub(crate) async fn run(
    db: &DatabaseConnection,
    apps: &[AppId],
    allowed: &BTreeSet<Url>,
    slot: Arc<File>,
) -> Result<Counts, StorageFailure> {
    let mut counts = Counts::default();
    if apps.is_empty() {
        return Ok(counts);
    }
    let clock = (Instant::now(), wall_time());
    let now = clock.1;
    let mut endpoints = BTreeMap::<String, (Url, Revision)>::new();
    for app in apps {
        for target in Catalog::probe_targets(db, *app, now)
            .await
            .map_err(|_| StorageFailure)?
        {
            if let Some(url) = endpoint(target.urls()).filter(|url| allowed.contains(url)) {
                endpoints.insert(url.to_string(), (url, target.revision));
            }
        }
    }
    let mut probes = stream::iter(endpoints.into_values())
        .map(|(url, revision)| {
            run_one(
                db,
                apps,
                (url, revision),
                clock,
                Arc::clone(&slot),
                system_answers,
            )
        })
        .buffer_unordered(CONCURRENCY);
    while let Some(result) = probes.next().await {
        match result? {
            Some(batch) => {
                counts.recorded += batch.recorded;
                counts.stale += batch.stale;
                counts.failed += batch.failed;
            }
            None => counts.skipped += 1,
        }
    }
    Ok(counts)
}

async fn run_one(
    db: &DatabaseConnection,
    apps: &[AppId],
    (url, revision): (Url, Revision),
    clock: (Instant, DateTimeWithTimeZone),
    batch_slot: Arc<File>,
    resolve: impl AsyncFnOnce(
        String,
        u16,
        (Arc<OwnedSemaphorePermit>, Arc<File>),
    ) -> Option<Vec<SocketAddr>>,
) -> Result<Option<Counts>, StorageFailure> {
    if !clock_stable(clock) {
        return Ok(None);
    }
    let Ok(slot) = Arc::clone(&PROBE_SLOTS).try_acquire_owned() else {
        return Ok(None);
    };
    let start = Instant::now();
    let Ok(reservation) = tokio::time::timeout_at(
        start + REQUEST_BUDGET,
        Catalog::reserve_health_probe(db, apps, &url, revision),
    )
    .await
    else {
        return Ok(None);
    };
    let reserved = reservation.map_err(|_| StorageFailure)?;
    if reserved.is_empty() || start.elapsed() >= REQUEST_BUDGET || !clock_stable(clock) {
        return Ok(None);
    }
    let slot = Arc::new(slot);
    let result = run_probe(
        url.clone(),
        start + REQUEST_BUDGET,
        async |host, port| resolve(host, port, (Arc::clone(&slot), batch_slot)).await,
        async || Ok(still_current(db, &url, revision, &reserved).await? && clock_stable(clock)),
    )
    .await?;
    let Some(result) = result.filter(|_| clock_stable(clock)) else {
        return Ok(None);
    };
    let observed_at = wall_time();
    let targets = reserved
        .into_iter()
        .filter(|target| apps.contains(&target.app))
        .collect();
    write_results(db, targets, observed_at, result)
        .await
        .map(Some)
}

pub(crate) fn configured_endpoint(raw: &str) -> Option<Url> {
    let origin = raw.strip_suffix("/hello")?;
    endpoint(&EndpointUrls {
        ping_url: raw.to_owned(),
        download_url: format!("{origin}/download"),
        upload_url: format!("{origin}/upload"),
    })
}

pub(crate) fn endpoint(urls: &EndpointUrls) -> Option<Url> {
    urls.supports_protocol()
        .then(|| Url::parse(&urls.ping_url).ok())
        .flatten()
}

fn wall_time() -> DateTimeWithTimeZone {
    DateTimeUtc::from(SystemTime::now()).fixed_offset()
}

fn clock_stable((start, wall): (Instant, DateTimeWithTimeZone)) -> bool {
    (wall_time() - (wall + start.elapsed()))
        .num_milliseconds()
        .unsigned_abs()
        <= 500
}

async fn write_results(
    db: &DatabaseConnection,
    targets: Vec<ProbeTarget>,
    observed_at: DateTimeWithTimeZone,
    result: ProbeResult,
) -> Result<Counts, StorageFailure> {
    let mut counts = Counts {
        failed: usize::from(result == ProbeResult::Failure),
        ..Counts::default()
    };
    for target in targets {
        match Catalog::record_probe(db, &target, observed_at, wall_time(), result)
            .await
            .map_err(|_| StorageFailure)?
        {
            Observation::Recorded => counts.recorded += 1,
            Observation::Stale => counts.stale += 1,
        }
    }
    Ok(counts)
}

async fn still_current(
    db: &DatabaseConnection,
    url: &Url,
    revision: Revision,
    reserved: &[ProbeTarget],
) -> Result<bool, StorageFailure> {
    Catalog::health_approvals_current(db, url, revision, reserved)
        .await
        .map_err(|_| StorageFailure)
}

async fn run_probe(
    url: Url,
    deadline: Instant,
    resolve: impl AsyncFnOnce(String, u16) -> Option<Vec<SocketAddr>>,
    authorized: impl AsyncFnOnce() -> Result<bool, StorageFailure>,
) -> Result<Option<ProbeResult>, StorageFailure> {
    let start = Instant::now();
    let addr = match authorize_endpoint(&url, deadline, resolve, authorized).await? {
        Authorization::Ready(addr) => addr,
        Authorization::ResolutionFailed => return Ok(Some(ProbeResult::Failure)),
        Authorization::Stale => return Ok(None),
    };
    let result = tokio::time::timeout_at(deadline, request_hello(url, addr, client())).await;
    Ok(Some(match result {
        Ok(Some(())) => ProbeResult::Success {
            latency_ms: start.elapsed().as_millis().try_into().unwrap_or(i32::MAX),
        },
        _ => ProbeResult::Failure,
    }))
}

#[derive(Debug, PartialEq, Eq)]
enum Authorization {
    Ready(SocketAddr),
    ResolutionFailed,
    Stale,
}

async fn authorize_endpoint(
    url: &Url,
    deadline: Instant,
    resolve: impl AsyncFnOnce(String, u16) -> Option<Vec<SocketAddr>>,
    authorized: impl AsyncFnOnce() -> Result<bool, StorageFailure>,
) -> Result<Authorization, StorageFailure> {
    let resolved = tokio::time::timeout_at(deadline, async {
        let host = url.domain()?.to_owned();
        let port = url.port_or_known_default()?;
        public_endpoint(resolve(host, port).await?.into_iter(), port)
    })
    .await;
    let Ok(Some(addr)) = resolved else {
        return Ok(Authorization::ResolutionFailed);
    };
    if !tokio::time::timeout_at(deadline, authorized())
        .await
        .unwrap_or(Ok(false))?
        || Instant::now() >= deadline
    {
        return Ok(Authorization::Stale);
    }
    Ok(Authorization::Ready(addr))
}

async fn system_answers(
    host: String,
    port: u16,
    slots: (Arc<OwnedSemaphorePermit>, Arc<File>),
) -> Option<Vec<SocketAddr>> {
    spawn_blocking_answers(slots, move || {
        Some(
            (format!("{host}."), port)
                .to_socket_addrs()
                .ok()?
                .take(33)
                .collect(),
        )
    })
    .await
    .ok()
    .flatten()
}

fn spawn_blocking_answers(
    slots: (Arc<OwnedSemaphorePermit>, Arc<File>),
    lookup: impl FnOnce() -> Option<Vec<SocketAddr>> + Send + 'static,
) -> tokio::task::JoinHandle<Option<Vec<SocketAddr>>> {
    tokio::task::spawn_blocking(move || {
        // 系统解析不能取消；返回前保留并发名额和作业独占槽位，避免超时后另一进程叠加探测。
        let _slots = slots;
        lookup()
    })
}

fn public_endpoint(answers: impl Iterator<Item = SocketAddr>, port: u16) -> Option<SocketAddr> {
    let mut picked = None;
    for (i, addr) in answers.enumerate() {
        if i >= 32
            || addr.port() != port
            || !is_public(addr.ip())
            || matches!(addr, SocketAddr::V6(v6) if v6.scope_id() != 0 || v6.flowinfo() != 0)
        {
            return None;
        }
        picked.get_or_insert(addr);
    }
    picked
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !matches!(
                (a, b, c),
                (0 | 10 | 127 | 224..=255, _, _)
                    | (100, 64..=127, _)
                    | (169, 254, _)
                    | (172, 16..=31, _)
                    | (192, 0, 0 | 2)
                    | (192, 88, 99)
                    | (192, 168, _)
                    | (198, 18 | 19, _)
                    | (198, 51, 100)
                    | (203, 0, 113)
            )
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            matches!(a, 0x2000..=0x3fff)
                && !matches!((a, b), (0x2001, 0..=0x01ff | 0x0db8) | (0x2002 | 0x3fff, _))
        }
    }
}

fn client() -> ClientBuilder {
    reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .pool_max_idle_per_host(0)
        .http1_only()
        .http1_max_headers(32)
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .timeout(REQUEST_BUDGET)
}

async fn request_hello(url: Url, addr: SocketAddr, builder: ClientBuilder) -> Option<()> {
    // URL 仍用批准域名做 SNI 与证书校验；覆盖解析避免连接端再次查询 DNS。
    let client = builder.resolve(url.domain()?, addr).build().ok()?;
    let mut response = client
        .get(url)
        .header(header::ACCEPT_ENCODING, "identity")
        .send()
        .await
        .ok()?;
    if response.remote_addr() != Some(addr)
        || response.status() != StatusCode::OK
        || response.headers().contains_key(header::CONTENT_ENCODING)
        || response
            .content_length()
            .is_some_and(|n| n != HELLO.len() as u64)
    {
        return None;
    }
    let mut remaining = HELLO;
    while let Some(chunk) = response.chunk().await.ok()? {
        remaining = remaining.strip_prefix(chunk.as_ref())?;
    }
    remaining.is_empty().then_some(())
}

#[cfg(test)]
#[path = "health_tests.rs"]
mod tests;
