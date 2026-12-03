use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::http::{HeaderMap, header};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use loco_rs::{Error, Result, app::AppContext};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction};
use sha2::{Digest, Sha256};
use tokio::{
    sync::{Semaphore, SemaphorePermit},
    time::Instant,
};

use super::{
    applications::{AppId, is_valid_key},
    runtime::PlatformRuntime,
    settings::EnabledSettings,
};
use crate::{
    integrations::wechat::{
        CodeSessionExchange, ExchangeError, SecretReader, WechatClient, WechatCredentials,
        access_token::{AccessTokenLease, AppAccessTokens, TokenError},
    },
    models::{
        miniapp_identities::Model as Identity,
        miniapp_sessions::{IssuedSession, Model as Session, UserId},
    },
    observe_dependency,
    telemetry::LogDomain,
};

const MINUTE_MS: u64 = 60_000;
const PER_MINUTE: u8 = 60;
const MAX_IN_FLIGHT: usize = 16;

pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

#[derive(Clone)]
pub struct Dependencies {
    pub secrets: Arc<dyn SecretReader>,
    pub exchange: Arc<dyn CodeSessionExchange>,
    pub unix_millis: Clock,
}

pub struct Sessions {
    apps: HashMap<String, EnabledApp>,
    in_flight: Semaphore,
    exchange: Arc<dyn CodeSessionExchange>,
    unix_millis: Clock,
}

pub struct EnabledApp {
    id: AppId,
    credentials: WechatCredentials,
    quota: Mutex<Minute>,
    stable_tokens: Option<Arc<AppAccessTokens>>,
}

#[derive(Default)]
struct Minute {
    number: u64,
    used: u8,
}

#[derive(Debug)]
pub enum AuthError {
    Unauthorized,
    RateLimited(u64),
    Exchange(ExchangeError),
    Internal,
}

impl Sessions {
    /// `timeout` 是请求总预算：换码与凭证刷新都直接用它，不再另设更短的预算。
    pub(crate) fn prepare(
        settings: &[EnabledSettings],
        timeout: Duration,
        controlled: Option<&Dependencies>,
        secrets: &dyn SecretReader,
        token_addr: Option<std::net::SocketAddr>,
    ) -> Result<Self> {
        let (exchange, unix_millis) = if let Some(deps) = controlled {
            (Arc::clone(&deps.exchange), Arc::clone(&deps.unix_millis))
        } else {
            let exchange: Arc<dyn CodeSessionExchange> = Arc::new(
                WechatClient::new(timeout).map_err(|err| Error::string(&err.to_string()))?,
            );
            let clock: Clock = Arc::new(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64
            });
            (exchange, clock)
        };
        let mut apps = HashMap::new();
        let mut token_bindings = HashMap::new();
        for entry in settings {
            let binding = &entry.binding;
            let secret = entry
                .wechat
                .secret_env
                .read(secrets, "已启用小程序缺少可用的微信秘密")?;
            let credentials = WechatCredentials::new(binding.wechat_app_id().to_owned(), secret);
            if entry.wechat.stable_token {
                token_bindings.insert(binding.id(), credentials.clone());
            }
            apps.insert(
                binding.key().to_owned(),
                EnabledApp {
                    id: binding.id(),
                    credentials,
                    quota: Mutex::default(),
                    stable_tokens: None,
                },
            );
        }
        if !token_bindings.is_empty() {
            let tokens = Arc::new(
                AppAccessTokens::prepare(token_bindings, token_addr, timeout)
                    .map_err(|_| Error::string("无法初始化微信稳定凭证客户端"))?,
            );
            for entry in settings.iter().filter(|entry| entry.wechat.stable_token) {
                if let Some(app) = apps.get_mut(entry.binding.key()) {
                    app.stable_tokens = Some(Arc::clone(&tokens));
                }
            }
        }
        Ok(Self {
            apps,
            in_flight: Semaphore::new(MAX_IN_FLIGHT),
            exchange,
            unix_millis,
        })
    }

    pub fn get(ctx: &AppContext) -> Option<Arc<Self>> {
        PlatformRuntime::get(ctx)?.sessions.clone()
    }

    pub fn resolve(&self, key: &str) -> Option<&EnabledApp> {
        if !is_valid_key(key) {
            return None;
        }
        self.apps.get(key)
    }

    pub(crate) fn key_for_id(&self, id: AppId) -> Option<&str> {
        self.apps
            .iter()
            .find_map(|(key, app)| (app.id == id).then_some(key.as_str()))
    }

    pub fn resolve_id(&self, id: AppId) -> Option<&EnabledApp> {
        self.apps.values().find(|app| app.id == id)
    }

    pub(crate) async fn login(
        &self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        code: &str,
    ) -> Result<(String, IssuedSession), AuthError> {
        let code_session = {
            let _permit = self.admit(app)?;
            observe_dependency!(
                LogDomain::INTEGRATION_WECHAT,
                "wechat.code2session",
                self.exchange.exchange(&app.credentials, code),
                |result| match result {
                    Ok(_) => "ok",
                    Err(error) => match error {
                        ExchangeError::InvalidCode => "invalid_code",
                        ExchangeError::Blocked => "blocked",
                        ExchangeError::Throttled => "throttled",
                        ExchangeError::Busy => "busy",
                        ExchangeError::Timeout => "timeout",
                        ExchangeError::Transport => "transport",
                        ExchangeError::Malformed => "malformed",
                        ExchangeError::UnexpectedUpstream => "unexpected_upstream",
                    },
                },
            )
            .await
            .map_err(AuthError::Exchange)?
        };
        let mut random = [0_u8; 32];
        getrandom::fill(&mut random).map_err(|_| AuthError::Internal)?;
        let token = URL_SAFE_NO_PAD.encode(random);
        let issued = observe_dependency!(
            LogDomain::PLATFORM,
            "postgresql.session.issue",
            Session::issue(db, app.id, code_session.open_id(), digest(&token)),
            database_outcome,
        )
        .await
        .map_err(|_| AuthError::Internal)?;
        crate::log_info!(
            LogDomain::PLATFORM,
            app = self.key_for_id(app.id()).unwrap_or("-"),
            "miniapp_session_issued"
        );
        Ok((token, issued))
    }

    fn admit(&self, app: &EnabledApp) -> Result<SemaphorePermit<'_>, AuthError> {
        let mut quota = app.quota.lock().map_err(|_| AuthError::Internal)?;
        let now = (self.unix_millis)();
        let minute = now / MINUTE_MS;
        if quota.number != minute {
            *quota = Minute {
                number: minute,
                used: 0,
            };
        }
        if quota.used >= PER_MINUTE {
            let retry_after_s = (MINUTE_MS - now % MINUTE_MS).div_ceil(1000);
            crate::log_warn!(
                LogDomain::PLATFORM,
                app = self.key_for_id(app.id()).unwrap_or("-"),
                retry_after_s,
                "miniapp_session_rate_limited"
            );
            return Err(AuthError::RateLimited(retry_after_s));
        }
        let permit = self.in_flight.try_acquire().map_err(|_| {
            crate::log_warn!(
                LogDomain::PLATFORM,
                app = self.key_for_id(app.id()).unwrap_or("-"),
                "miniapp_session_in_flight_full"
            );
            AuthError::RateLimited(1)
        })?;
        quota.used += 1;
        Ok(permit)
    }
}

#[derive(Clone, Copy)]
pub struct Authenticated {
    app: AppId,
    user: UserId,
    digest: [u8; 32],
}

pub(crate) struct SessionReference(i64);

impl SessionReference {
    pub(crate) fn row_id(&self) -> i64 {
        self.0
    }

    pub(crate) fn from_file_binding(id: i64) -> Self {
        Self(id)
    }

    pub(crate) async fn lock_for_write(
        &self,
        tx: &DatabaseTransaction,
        app: AppId,
        user: UserId,
    ) -> Result<(), AuthError> {
        observe_dependency!(
            LogDomain::PLATFORM,
            "postgresql.session.lock_for_write",
            Session::lock_active_reference(tx, app, user, self.0),
            database_outcome,
        )
        .await
        .map_err(|_| AuthError::Internal)?
        .then_some(())
        .ok_or(AuthError::Unauthorized)
    }
}

pub(crate) struct OriginalSessionFence<'a> {
    tx: &'a DatabaseTransaction,
    app: AppId,
    user: UserId,
    reference: SessionReference,
}

#[allow(dead_code, reason = "原会话后台领取仅在隔离装配验证")]
impl<'a> OriginalSessionFence<'a> {
    pub(crate) async fn lock(
        tx: &'a DatabaseTransaction,
        app: &EnabledApp,
        user: UserId,
        locator: i64,
    ) -> Result<Self, AuthError> {
        let app = app.id();
        if !crate::models::miniapp_privacy::Subject::lock_scope_in(tx, app, user)
            .await
            .map_err(|_| AuthError::Internal)?
        {
            return Err(AuthError::Unauthorized);
        }
        let reference = SessionReference(locator);
        reference.lock_for_write(tx, app, user).await?;
        Ok(Self {
            tx,
            app,
            user,
            reference,
        })
    }

    pub(super) fn parts(&self) -> (&'a DatabaseTransaction, AppId, UserId, i64) {
        (self.tx, self.app, self.user, self.reference.row_id())
    }
}

impl Authenticated {
    pub(crate) async fn session_reference(
        &self,
        db: &impl ConnectionTrait,
    ) -> Result<SessionReference, AuthError> {
        Session::active_reference(db, self.app, self.user, self.digest)
            .await
            .map_err(|_| AuthError::Internal)?
            .map(SessionReference)
            .ok_or(AuthError::Unauthorized)
    }

    pub const fn app_id(&self) -> AppId {
        self.app
    }
    pub const fn user_id(&self) -> UserId {
        self.user
    }

    /// 先取调用域需要的应用或主体锁，再取会话锁，最后取业务资源锁。
    /// 撤销等待该事务结束；事务内不得调用微信、审核或文件 IO。
    pub(crate) async fn lock_for_write(
        &self,
        tx: &DatabaseTransaction,
        app: AppId,
        user: UserId,
    ) -> Result<(), AuthError> {
        if self.app != app || self.user != user {
            return Err(AuthError::Unauthorized);
        }
        self.session_reference(tx)
            .await?
            .lock_for_write(tx, app, user)
            .await
    }

    /// 只确认读取时的状态，不能作为提交授权。
    pub async fn revalidate(&self, db: &impl ConnectionTrait) -> Result<(), AuthError> {
        (find_active(db, self.app, self.digest).await? == self.user)
            .then_some(())
            .ok_or(AuthError::Unauthorized)
    }
}

#[cfg(test)]
#[path = "../../../tests/fixtures/miniapp_phone_p3/auth.rs"]
pub(crate) mod phone_fixture;

impl EnabledApp {
    pub(crate) fn wechat_app_id(&self) -> &str {
        self.credentials.app_id()
    }

    pub async fn open_id_for_actor(
        &self,
        db: &impl ConnectionTrait,
        actor: &Authenticated,
    ) -> Result<WechatOpenId, AuthError> {
        if actor.app != self.id {
            return Err(AuthError::Unauthorized);
        }
        observe_dependency!(
            LogDomain::PLATFORM,
            "postgresql.identity.open_id_for_session",
            Identity::open_id_for_session(db, self.id, actor.user, actor.digest),
            database_outcome,
        )
        .await
        .map_err(|_| AuthError::Internal)?
        .map(WechatOpenId)
        .ok_or(AuthError::Unauthorized)
    }

    pub fn stable_token_enabled(&self) -> bool {
        self.stable_tokens.is_some()
    }

    pub async fn access_token(&self, deadline: Instant) -> Result<AccessTokenLease, TokenError> {
        self.stable_tokens
            .as_ref()
            .ok_or(TokenError::Disabled)?
            .get(self.id, deadline)
            .await
    }

    /// 原串只供固定微信端点编码，不得进入日志、持久化或 HTTP 响应。
    pub fn token_for_request<'a>(
        &self,
        lease: &'a AccessTokenLease,
    ) -> Result<&'a str, TokenError> {
        self.stable_tokens
            .as_ref()
            .ok_or(TokenError::Disabled)?
            .token_for_request(self.id, lease)
    }

    pub fn reject_access_token(&self, lease: &AccessTokenLease) {
        if let Some(tokens) = &self.stable_tokens {
            tokens.reject(self.id, lease);
        }
    }

    pub const fn id(&self) -> AppId {
        self.id
    }

    pub async fn authenticate(
        &self,
        db: &DatabaseConnection,
        token: &str,
    ) -> Result<Authenticated, AuthError> {
        let digest = digest(token);
        let user = find_active(db, self.id, digest).await?;
        Ok(Authenticated {
            app: self.id,
            user,
            digest,
        })
    }
    pub(crate) async fn find(
        &self,
        db: &DatabaseConnection,
        token: &str,
    ) -> Result<UserId, AuthError> {
        find_active(db, self.id, digest(token)).await
    }

    pub(crate) async fn revoke(
        &self,
        db: &DatabaseConnection,
        token: &str,
    ) -> Result<(), AuthError> {
        if observe_dependency!(
            LogDomain::PLATFORM,
            "postgresql.session.revoke_active",
            Session::revoke_active(db, self.id, digest(token)),
            database_outcome,
        )
        .await
        .map_err(|_| AuthError::Internal)?
        {
            crate::log_info!(LogDomain::PLATFORM, "miniapp_session_revoked");
            Ok(())
        } else {
            crate::log_debug!(
                LogDomain::PLATFORM,
                reason = "no_active_session",
                "miniapp_session_revoke_skipped"
            );
            Err(AuthError::Unauthorized)
        }
    }
}

pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let (scheme, token) = values.next()?.to_str().ok()?.split_once(' ')?;
    let token = token.trim_start_matches(' ');
    if values.next().is_some()
        || !scheme.eq_ignore_ascii_case("Bearer")
        || token.len() != 43
        || !token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return None;
    }
    Some(token)
}

/// 不实现序列化；仅在构造当前微信请求时借用。
pub struct WechatOpenId(String);

impl WechatOpenId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for WechatOpenId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WechatOpenId").finish_non_exhaustive()
    }
}

async fn find_active(
    db: &impl ConnectionTrait,
    app: AppId,
    digest: [u8; 32],
) -> Result<UserId, AuthError> {
    let found = observe_dependency!(
        LogDomain::PLATFORM,
        "postgresql.session.find_active",
        Session::find_active(db, app, digest),
        database_outcome,
    )
    .await
    .map_err(|_| AuthError::Internal)?;
    found.ok_or_else(|| {
        // 不存在、已撤销、已过期在这里合流，是鉴权失败的唯一出口；各控制器不要再
        // 各记一份。不记 token 原文。
        crate::log_debug!(
            LogDomain::PLATFORM,
            reason = "no_active_session",
            "miniapp_session_rejected"
        );
        AuthError::Unauthorized
    })
}

fn database_outcome<T, E>(result: &Result<T, E>) -> &'static str {
    if result.is_ok() {
        "ok"
    } else {
        "database_error"
    }
}

fn digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}
