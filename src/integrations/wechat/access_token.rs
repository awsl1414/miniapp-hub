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
use crate::platform::applications::AppId;

mod transport;

use transport::StableTokenClient;

const SAFETY_MARGIN: Duration = Duration::from_secs(30);
const EARLY_REFRESH: Duration = Duration::from_secs(120);
const MIN_REFRESH_INTERVAL: Duration = Duration::from_secs(10);
const REFRESH_BUDGET: Duration = Duration::from_secs(2);
const MAX_CONCURRENT_REFRESHES: usize = 4;
const MAX_REJECTED_VALUES: usize = 64;

type TokenFingerprint = [u8; 32];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenError {
    Disabled,
    StaleBinding,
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
            Self::StaleBinding => "微信应用凭据世代已变更",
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
    slots: Mutex<HashMap<AppId, Arc<Slot>>>,
    refresh: Arc<Refresh>,
}

struct Refresh {
    client: StableTokenClient,
    permits: Arc<Semaphore>,
    budget: Duration,
    now: Box<dyn Fn() -> Instant + Send + Sync>,
}

struct Slot {
    state: Mutex<State>,
    changed: watch::Sender<()>,
}

#[derive(Default)]
struct State {
    binding: Option<Binding>,
    in_flight: bool,
}

struct Binding {
    generation: u64,
    epoch: Arc<()>,
    credentials: Option<WechatCredentials>,
    current: Option<AccessTokenLease>,
    rejected: HashSet<TokenFingerprint>,
    quarantine_full: bool,
    next_attempt: Option<Instant>,
    failure: Option<TokenError>,
    consecutive_failures: u32,
}

#[cfg(test)]
#[derive(Clone)]
pub(crate) struct LoopbackFixture(pub(crate) std::net::SocketAddr);

impl AppAccessTokens {
    pub(crate) fn initialize(
        ctx: &loco_rs::app::AppContext,
    ) -> Result<Self, super::ClientBuildError> {
        #[cfg(not(test))]
        let _ = ctx;
        #[cfg(test)]
        if let Some(fixture) = ctx.shared_store.get::<LoopbackFixture>() {
            return Ok(Self::with_transport(StableTokenClient::loopback(fixture.0)));
        }
        Self::new()
    }

    fn new() -> Result<Self, super::ClientBuildError> {
        Ok(Self::with_transport(StableTokenClient::new()?))
    }

    fn with_transport(client: StableTokenClient) -> Self {
        Self::with_client(
            client,
            REFRESH_BUDGET,
            MAX_CONCURRENT_REFRESHES,
            Instant::now,
        )
    }

    fn with_client(
        client: StableTokenClient,
        budget: Duration,
        concurrency: usize,
        now: impl Fn() -> Instant + Send + Sync + 'static,
    ) -> Self {
        Self {
            slots: Mutex::default(),
            refresh: Arc::new(Refresh {
                client,
                permits: Arc::new(Semaphore::new(concurrency)),
                budget,
                now: Box::new(now),
            }),
        }
    }

    /// 从可靠的应用登记安装配置；停用传 `None` 并保留世代，迟到的配置不得重新启用旧凭据。
    pub(crate) fn set_binding(
        &self,
        app: AppId,
        generation: u64,
        credentials: Option<WechatCredentials>,
    ) -> Result<(), TokenError> {
        let slot = Arc::clone(
            self.slots
                .lock()
                .expect("微信应用索引锁中毒")
                .entry(app)
                .or_insert_with(|| Arc::new(Slot::new())),
        );
        let mut state = slot.state.lock().expect("微信凭证状态锁中毒");
        if state
            .binding
            .as_ref()
            .is_some_and(|b| generation <= b.generation)
        {
            return Err(TokenError::StaleBinding);
        }
        state.binding = Some(Binding::new(generation, credentials));
        slot.signal();
        Ok(())
    }

    pub(crate) async fn get(
        &self,
        app: AppId,
        generation: u64,
        deadline: Instant,
    ) -> Result<AccessTokenLease, TokenError> {
        let slot = self.slot(app)?;
        let mut changed = slot.changed.subscribe();
        loop {
            if Instant::now() >= deadline {
                return Err(TokenError::Timeout);
            }
            {
                let mut state = slot.state.lock().expect("微信凭证状态锁中毒");
                let State { binding, in_flight } = &mut *state;
                let b = binding.as_mut().ok_or(TokenError::Disabled)?;
                if b.generation != generation {
                    return Err(TokenError::StaleBinding);
                }
                let credentials = b.credentials.as_ref().ok_or(TokenError::Disabled)?;
                if b.quarantine_full {
                    return Err(TokenError::QuarantineFull);
                }
                let now = (self.refresh.now)();
                if Instant::now() >= deadline {
                    return Err(TokenError::Timeout);
                }
                let usable = b
                    .current
                    .as_ref()
                    .filter(|lease| now < lease.0.usable_until);
                if b.next_attempt.is_some_and(|next| now < next) {
                    return usable
                        .cloned()
                        .ok_or_else(|| b.failure.unwrap_or(TokenError::ShortLifetime));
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
                    let epoch = Arc::clone(&b.epoch);
                    let credentials = credentials.clone();
                    *in_flight = true;
                    // 刷新独立于发起者，任一等待者取消都不能撤销其他人的刷新。
                    tokio::spawn(async move {
                        refresh.run(&slot, app, &epoch, &credentials, permit).await;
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
        let current = state.binding.as_ref().and_then(|b| b.current.as_ref());
        let now = (self.refresh.now)();
        if current.is_some_and(|current| {
            Arc::ptr_eq(&current.0.epoch, &lease.0.epoch)
                && current.0.fingerprint == lease.0.fingerprint
                && now < current.0.usable_until.min(lease.0.usable_until)
        }) {
            Ok(&lease.0.token)
        } else {
            Err(TokenError::UnusableLease)
        }
    }

    /// 仅在端点明确拒绝所用票据时反馈；同世代同值的普通刷新并不会产生新票据。
    pub(crate) fn reject(&self, app: AppId, lease: &AccessTokenLease) {
        if app != lease.0.app {
            return;
        }
        let Ok(slot) = self.slot(app) else {
            return;
        };
        let mut state = slot.state.lock().expect("微信凭证状态锁中毒");
        let Some(b) = state
            .binding
            .as_mut()
            .filter(|b| Arc::ptr_eq(&b.epoch, &lease.0.epoch))
        else {
            return;
        };
        if b.rejected.contains(&lease.0.fingerprint) || b.quarantine_full {
            return;
        }
        // 不淘汰仍可能被普通模式返还的拒绝记录；达到上限时关闭此世代。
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
        self.slots
            .lock()
            .expect("微信应用索引锁中毒")
            .get(&app)
            .cloned()
            .ok_or(TokenError::Disabled)
    }
}

impl Slot {
    fn new() -> Self {
        Self {
            state: Mutex::default(),
            changed: watch::channel(()).0,
        }
    }

    fn signal(&self) {
        self.changed.send_modify(|()| ());
    }
}

impl Binding {
    fn new(generation: u64, credentials: Option<WechatCredentials>) -> Self {
        Self {
            generation,
            epoch: Arc::new(()),
            credentials,
            current: None,
            rejected: HashSet::new(),
            quarantine_full: false,
            next_attempt: None,
            failure: None,
            consecutive_failures: 0,
        }
    }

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
    async fn run(
        &self,
        slot: &Slot,
        app: AppId,
        epoch: &Arc<()>,
        credentials: &WechatCredentials,
        permit: tokio::sync::OwnedSemaphorePermit,
    ) {
        let is_current = slot
            .state
            .lock()
            .expect("微信凭证状态锁中毒")
            .binding
            .as_ref()
            .is_some_and(|b| Arc::ptr_eq(&b.epoch, epoch));
        let started = (self.now)();
        let result = if is_current {
            self.client
                .fetch(credentials, Instant::now() + self.budget)
                .await
        } else {
            Err(TokenError::StaleBinding)
        };
        drop(permit);
        let mut state = slot.state.lock().expect("微信凭证状态锁中毒");
        state.in_flight = false;
        if let Some(b) = state
            .binding
            .as_mut()
            .filter(|b| Arc::ptr_eq(&b.epoch, epoch))
            && !b.quarantine_full
        {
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
                    epoch: Arc::clone(epoch),
                    token: received.token,
                    fingerprint,
                    usable_until,
                })))
            }) {
                Ok(lease) => {
                    b.current = Some(lease);
                    b.failure = None;
                    b.next_attempt = Some(now + MIN_REFRESH_INTERVAL);
                    b.consecutive_failures = 0;
                }
                Err(error) => b.record_failure(now, error),
            }
        }
        slot.signal();
    }
}

#[cfg(test)]
mod tests;
