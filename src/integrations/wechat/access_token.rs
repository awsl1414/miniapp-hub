use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    sync::{Arc, Mutex},
    time::Duration,
};

use sha2::{Digest, Sha256};
use tokio::{
    sync::{Semaphore, watch},
    time::{Instant, timeout_at},
};

use super::WechatCredentials;
use crate::{platform::applications::AppId, telemetry::LogDomain};

mod transport;

use transport::{IssuedToken, PlainTokenClient, StableTokenClient};

const SAFETY_MARGIN: Duration = Duration::from_secs(30);
const EARLY_REFRESH: Duration = Duration::from_secs(120);
const MIN_REFRESH_INTERVAL: Duration = Duration::from_secs(10);
const MAX_CONCURRENT_REFRESHES: usize = 4;
const MAX_REJECTED_VALUES: usize = 64;

type TokenFingerprint = [u8; 32];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenError {
    Disabled,
    UnusableLease,
    RejectedToken,
    QuarantineFull,
    Timeout,
    Saturated,
    Transport,
    Busy,
    Throttled,
    DailyQuota,
    Configuration,
    UnexpectedUpstream,
    Malformed,
    ShortLifetime,
}

impl TokenError {
    fn allows_fallback(self) -> bool {
        matches!(
            self,
            Self::Timeout
                | Self::Saturated
                | Self::Transport
                | Self::Busy
                | Self::Throttled
                | Self::DailyQuota
                | Self::ShortLifetime
                | Self::RejectedToken
        )
    }

    /// 端点自身不成立（例如该 AppID 不支持 `stable_token`，返回 `40125`）时，
    /// 换普通端点可能拿到同一份 `client_credential` 凭证；上游限流、日配额、
    /// 超时与传输失败属于同一主机的共同条件，换端点只会放大请求量。
    fn suggests_other_endpoint(self) -> bool {
        matches!(
            self,
            Self::Configuration | Self::UnexpectedUpstream | Self::Malformed
        )
    }

    fn backoff(self, consecutive: u32) -> Duration {
        Duration::from_secs(match self {
            Self::DailyQuota => 24 * 60 * 60,
            Self::Throttled | Self::Configuration | Self::Malformed | Self::UnexpectedUpstream => {
                60
            }
            Self::RejectedToken | Self::ShortLifetime => MIN_REFRESH_INTERVAL.as_secs(),
            Self::Saturated => 1,
            _ => (1_u64 << consecutive.min(6)).min(60),
        })
    }
}

impl fmt::Display for TokenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Disabled => "应用未启用微信凭证",
            Self::UnusableLease => "微信凭证已不可用",
            Self::RejectedToken => "微信仍返回已被拒绝的凭证",
            Self::QuarantineFull => "已拒绝的微信凭证过多，需核对应用配置",
            Self::Timeout => "微信凭证请求超时",
            Self::Saturated => "微信凭证刷新并发已达上限",
            Self::Transport => "微信凭证传输失败",
            Self::Busy => "微信凭证服务暂不可用",
            Self::Throttled => "微信凭证请求频率受限",
            Self::DailyQuota => "微信凭证请求日额度已耗尽",
            Self::Configuration => "微信拒绝应用凭证配置",
            Self::UnexpectedUpstream => "微信凭证返回未知错误",
            Self::Malformed => "微信凭证响应不符合协议",
            Self::ShortLifetime => "微信凭证剩余有效期不足",
        })
    }
}

impl Error for TokenError {}

/// 具体端点只能用有文档依据的响应判定 `Rejected`；未知结果不得自动重发副作用请求。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutboundFailure {
    NotSent,
    Rejected,
    Unknown,
    UnknownTimeout,
}

#[derive(Clone)]
pub struct AccessTokenLease(Arc<Lease>);

impl fmt::Debug for AccessTokenLease {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccessTokenLease").finish_non_exhaustive()
    }
}

struct Lease {
    app: AppId,
    epoch: Arc<()>,
    token: String,
    fingerprint: TokenFingerprint,
    usable_until: Instant,
}

pub struct AppAccessTokens {
    slots: HashMap<AppId, Arc<Slot>>,
    refresh: Arc<Refresh>,
}

struct Refresh {
    stable: StableTokenClient,
    plain: PlainTokenClient,
    permits: Arc<Semaphore>,
    budget: Duration,
    now: Box<dyn Fn() -> Instant + Send + Sync>,
}

/// 一个绑定当前使用的发证端点。稳定端点优先；该 AppID 明确不支持稳定端点
/// 时切换到普通端点，并在本进程内保持，避免每轮刷新多打一次必然失败的请求。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Endpoint {
    #[default]
    Stable,
    Plain,
}

impl Endpoint {
    /// 端点名的稳定短标识，用于日志区分 `stable_token` 与普通凭证接口。
    const fn name(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Plain => "plain",
        }
    }
}

struct Slot {
    epoch: Arc<()>,
    credentials: WechatCredentials,
    state: Mutex<State>,
    changed: watch::Sender<()>,
}

#[derive(Default)]
struct State {
    in_flight: bool,
    current: Option<AccessTokenLease>,
    rejected: HashSet<TokenFingerprint>,
    quarantine_full: bool,
    next_attempt: Option<Instant>,
    failure: Option<TokenError>,
    consecutive_failures: u32,
    endpoint: Endpoint,
}

impl AppAccessTokens {
    /// `budget` 是请求总预算。刷新由 `get` 派生到独立任务，会背离发起者继续跑，
    /// 所以它拿不到调用链上的 deadline，只能以请求总预算为上界。
    pub(crate) fn prepare(
        bindings: HashMap<AppId, WechatCredentials>,
        addr: Option<std::net::SocketAddr>,
        budget: Duration,
    ) -> Result<Self, super::ClientBuildError> {
        if let Some(addr) = addr {
            return Ok(Self::with_client(
                StableTokenClient::loopback(addr),
                PlainTokenClient::loopback(addr),
                bindings,
                budget,
                MAX_CONCURRENT_REFRESHES,
                Instant::now,
            ));
        }
        Self::new(bindings, budget)
    }

    fn new(
        bindings: HashMap<AppId, WechatCredentials>,
        budget: Duration,
    ) -> Result<Self, super::ClientBuildError> {
        Ok(Self::with_client(
            StableTokenClient::new()?,
            PlainTokenClient::new()?,
            bindings,
            budget,
            MAX_CONCURRENT_REFRESHES,
            Instant::now,
        ))
    }

    fn with_client(
        stable: StableTokenClient,
        plain: PlainTokenClient,
        bindings: HashMap<AppId, WechatCredentials>,
        budget: Duration,
        concurrency: usize,
        now: impl Fn() -> Instant + Send + Sync + 'static,
    ) -> Self {
        Self {
            slots: bindings
                .into_iter()
                .map(|(app, credentials)| (app, Arc::new(Slot::new(credentials))))
                .collect(),
            refresh: Arc::new(Refresh {
                stable,
                plain,
                permits: Arc::new(Semaphore::new(concurrency)),
                budget,
                now: Box::new(now),
            }),
        }
    }

    pub(crate) async fn get(
        &self,
        app: AppId,
        deadline: Instant,
    ) -> Result<AccessTokenLease, TokenError> {
        let slot = self.slot(app)?;
        let mut changed = slot.changed.subscribe();
        loop {
            if Instant::now() >= deadline {
                return Err(TokenError::Timeout);
            }
            {
                let mut b = slot.state.lock().expect("微信凭证状态锁中毒");
                let State {
                    current,
                    in_flight,
                    quarantine_full,
                    next_attempt,
                    failure,
                    ..
                } = &mut *b;
                if *quarantine_full {
                    return Err(TokenError::QuarantineFull);
                }
                let now = (self.refresh.now)();
                if Instant::now() >= deadline {
                    return Err(TokenError::Timeout);
                }
                let usable = current.as_ref().filter(|lease| now < lease.0.usable_until);
                if next_attempt.is_some_and(|next| now < next) {
                    return usable
                        .cloned()
                        .ok_or_else(|| failure.unwrap_or(TokenError::ShortLifetime));
                }
                if !*in_flight
                    && usable.is_none_or(|lease| lease.0.usable_until - now <= EARLY_REFRESH)
                {
                    let refresh = Arc::clone(&self.refresh);
                    let permit = match Arc::clone(&refresh.permits).try_acquire_owned() {
                        Ok(permit) => permit,
                        Err(_) => {
                            let fallback = usable.cloned();
                            b.record_failure(now, TokenError::Saturated);
                            return fallback.ok_or(TokenError::Saturated);
                        }
                    };
                    let slot = Arc::clone(&slot);
                    *in_flight = true;
                    // 刷新独立于发起者，任一等待者取消都不能撤销其他人的刷新。
                    tokio::spawn(async move {
                        refresh.run(&slot, app, permit).await;
                    });
                }
                if let Some(lease) = usable {
                    return Ok(lease.clone());
                }
            }
            if timeout_at(deadline, changed.changed()).await.is_err() {
                return Err(TokenError::Timeout);
            }
        }
    }

    /// 编码固定上游请求前再核对应用、当前票据及有效期；不可存储或记录返回值。
    pub(crate) fn token_for_request<'a>(
        &self,
        app: AppId,
        lease: &'a AccessTokenLease,
    ) -> Result<&'a str, TokenError> {
        let slot = self.slot(app)?;
        let state = slot.state.lock().expect("微信凭证状态锁中毒");
        let current = state.current.as_ref();
        let now = (self.refresh.now)();
        if current.is_some_and(|current| {
            app == lease.0.app
                && Arc::ptr_eq(&slot.epoch, &lease.0.epoch)
                && current.0.fingerprint == lease.0.fingerprint
                && now < current.0.usable_until.min(lease.0.usable_until)
        }) {
            Ok(&lease.0.token)
        } else {
            Err(TokenError::UnusableLease)
        }
    }

    /// 仅在端点明确拒绝所用票据时反馈；同一绑定下刷新返回同值不代表新票据。
    pub(crate) fn reject(&self, app: AppId, lease: &AccessTokenLease) {
        if app != lease.0.app {
            return;
        }
        let Ok(slot) = self.slot(app) else {
            return;
        };
        if !Arc::ptr_eq(&slot.epoch, &lease.0.epoch) {
            return;
        }
        let mut b = slot.state.lock().expect("微信凭证状态锁中毒");
        if b.rejected.contains(&lease.0.fingerprint) || b.quarantine_full {
            return;
        }
        // 不淘汰仍可能被普通模式返还的拒绝记录；达到上限时关闭此绑定。
        if b.rejected.len() == MAX_REJECTED_VALUES {
            b.quarantine_full = true;
            b.current = None;
        } else {
            b.rejected.insert(lease.0.fingerprint);
            if b.current
                .as_ref()
                .is_some_and(|current| current.0.fingerprint == lease.0.fingerprint)
            {
                b.current = None;
                if b.failure.is_none() {
                    b.next_attempt = None;
                }
            }
        }
        slot.signal();
    }

    fn slot(&self, app: AppId) -> Result<Arc<Slot>, TokenError> {
        self.slots.get(&app).cloned().ok_or(TokenError::Disabled)
    }
}

impl Slot {
    fn new(credentials: WechatCredentials) -> Self {
        Self {
            epoch: Arc::new(()),
            credentials,
            state: Mutex::default(),
            changed: watch::channel(()).0,
        }
    }

    fn signal(&self) {
        self.changed.send_modify(|()| ());
    }
}

impl State {
    fn record_failure(&mut self, now: Instant, error: TokenError) {
        if !error.allows_fallback() {
            self.current = None;
        }
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        self.next_attempt = Some(now + error.backoff(self.consecutive_failures));
        self.failure = Some(error);
    }
}

impl Refresh {
    /// 依次尝试各端点，直到拿到凭证或遇到没有回退理由的失败。返回值里的
    /// 端点表示本轮最终使用的发证端点；`stable_unavailable` 只在稳定端点
    /// 明确拒绝配置时为真，调用方据此长期记住「该 AppID 不支持稳定端点」。
    /// 未知上游或畸形响应只在本轮回退，不据此断言端点不支持该主体。
    async fn acquire(
        &self,
        credentials: &WechatCredentials,
        mut endpoint: Endpoint,
    ) -> (bool, Result<IssuedToken, TokenError>) {
        let mut stable_unavailable = endpoint == Endpoint::Plain;
        loop {
            let result = match endpoint {
                Endpoint::Stable => {
                    self.stable
                        .fetch(credentials, Instant::now() + self.budget)
                        .await
                }
                Endpoint::Plain => {
                    self.plain
                        .fetch(credentials, Instant::now() + self.budget)
                        .await
                }
            };
            match result {
                Ok(token) => return (stable_unavailable, Ok(token)),
                Err(error) if endpoint == Endpoint::Stable && error.suggests_other_endpoint() => {
                    stable_unavailable |= error == TokenError::Configuration;
                    endpoint = Endpoint::Plain;
                }
                Err(error) => return (stable_unavailable, Err(error)),
            }
        }
    }

    async fn run(&self, slot: &Slot, app: AppId, permit: tokio::sync::OwnedSemaphorePermit) {
        let started = (self.now)();
        let endpoint = slot.state.lock().expect("微信凭证状态锁中毒").endpoint;
        let (stable_unavailable, result) = self.acquire(&slot.credentials, endpoint).await;
        drop(permit);
        let mut b = slot.state.lock().expect("微信凭证状态锁中毒");
        b.in_flight = false;
        if !b.quarantine_full {
            let now = (self.now)();
            match result.and_then(|received| {
                let fingerprint = Sha256::digest(received.token.as_bytes()).into();
                if b.rejected.contains(&fingerprint) {
                    return Err(TokenError::RejectedToken);
                }
                // 从发起时刻扣除网络延迟和余量，短 TTL 不得靠本地策略延长。
                let usable_until = received
                    .ttl
                    .checked_sub(SAFETY_MARGIN)
                    .and_then(|ttl| started.checked_add(ttl))
                    .filter(|until| now < *until)
                    .ok_or(TokenError::ShortLifetime)?;
                Ok(AccessTokenLease(Arc::new(Lease {
                    app,
                    epoch: Arc::clone(&slot.epoch),
                    token: received.token,
                    fingerprint,
                    usable_until,
                })))
            }) {
                Ok(lease) => {
                    b.current = Some(lease);
                    // 只有稳定端点明确拒绝配置才长期改用普通端点；普通端点
                    // 因瞬时失败被借用后，下一轮仍先试稳定端点。
                    b.endpoint = if stable_unavailable {
                        Endpoint::Plain
                    } else {
                        Endpoint::Stable
                    };
                    b.failure = None;
                    b.next_attempt = Some(now + MIN_REFRESH_INTERVAL);
                    b.consecutive_failures = 0;
                    // 凭证只记端点与代次，不记任何可用于构造请求的片段。
                    crate::log_debug!(
                        LogDomain::INTEGRATION_WECHAT,
                        endpoint = endpoint.name(),
                        "wechat_access_token_fetched"
                    );
                }
                Err(error) => {
                    // 已确认的端点不支持关系跨失败保留，下一轮直接走备用端点，
                    // 不为必然失败的请求继续消耗稳定端点。
                    if stable_unavailable {
                        b.endpoint = Endpoint::Plain;
                    }
                    b.record_failure(now, error);
                    // 凭证失败会让所有微信接口跟着失败，必须能单独看到。
                    crate::log_warn!(
                        LogDomain::INTEGRATION_WECHAT,
                        endpoint = endpoint.name(),
                        error = %error,
                        consecutive_failures = b.consecutive_failures,
                        "wechat_access_token_unavailable"
                    );
                }
            }
        }
        slot.signal();
    }
}

#[cfg(test)]
mod tests;
