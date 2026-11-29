use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::http::{HeaderMap, header};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use loco_rs::{Error, Result, app::AppContext};
use sea_orm::{ConnectionTrait, DatabaseConnection, prelude::Uuid};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::{
    sync::{Semaphore, SemaphorePermit},
    time::Instant,
};

use super::applications::{AppId, Binding, ensure_bindings, is_valid_key, validate_bindings};
use crate::{
    integrations::wechat::{
        CodeSessionExchange, DEFAULT_EXCHANGE_TIMEOUT, EnvSecretReader, ExchangeError,
        SecretReader, WechatClient, WechatCredentials,
        access_token::{AccessTokenLease, AppAccessTokens, TokenError},
    },
    models::{
        miniapp_identities::Model as Identity,
        miniapp_sessions::{IssuedSession, Model as Session, UserId},
    },
    telemetry::observe_dependency,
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

#[derive(Default, Deserialize)]
struct Settings {
    #[serde(default)]
    miniapp_sessions: SessionSettings,
    #[serde(default)]
    wechat: WechatSettings,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct WechatSettings {
    #[serde(default)]
    stable_token_apps: Vec<String>,
}

impl WechatSettings {
    fn stable_keys<'a>(&'a self, apps: &[AppSettings]) -> Result<HashSet<&'a str>> {
        let enabled_keys: HashSet<_> = apps
            .iter()
            .filter(|app| app.enabled)
            .map(|app| app.key.as_str())
            .collect();
        let mut stable_keys = HashSet::new();
        for key in &self.stable_token_apps {
            if !stable_keys.insert(key.as_str()) || !enabled_keys.contains(key.as_str()) {
                return Err(Error::string("稳定凭证须唯一引用已启用的小程序登记"));
            }
        }
        Ok(stable_keys)
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct SessionSettings {
    apps: Vec<AppSettings>,
    wechat_timeout_ms: u64,
}

impl Default for SessionSettings {
    fn default() -> Self {
        Self {
            apps: Vec::new(),
            wechat_timeout_ms: DEFAULT_EXCHANGE_TIMEOUT.as_millis() as u64,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppSettings {
    key: String,
    id: Uuid,
    wechat_app_id: String,
    secret_env: String,
    enabled: bool,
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

// 应用登记在进程启动时固定；修改密钥或开关须重启，不能沿用旧进程的票据。
const BOOT_GENERATION: u64 = 1;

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
    pub(crate) async fn initialize(ctx: &AppContext) -> Result<()> {
        let Settings {
            miniapp_sessions: settings,
            wechat,
        } = ctx
            .config
            .settings::<Settings>()
            .map_err(|_| Error::string("小程序会话设置格式无效"))?;
        let timeout = ctx
            .config
            .server
            .middlewares
            .timeout_request
            .as_ref()
            .filter(|timeout| timeout.enable);
        if settings.wechat_timeout_ms == 0
            || timeout.is_none_or(|timeout| settings.wechat_timeout_ms >= timeout.timeout)
        {
            return Err(Error::string(
                "微信兑换预算必须大于零且小于启用的请求总预算",
            ));
        }
        let mut bindings = Vec::with_capacity(settings.apps.len());
        for app in &settings.apps {
            let id = AppId::new(app.id).map_err(|err| Error::string(&err.to_string()))?;
            let binding = Binding::new(id, app.key.clone(), app.wechat_app_id.clone())
                .map_err(|err| Error::string(&err.to_string()))?;
            if !valid_env_name(&app.secret_env) {
                return Err(Error::string("小程序密钥环境变量名无效"));
            }
            bindings.push(binding);
        }
        validate_bindings(&bindings).map_err(|err| Error::string(&err.to_string()))?;

        let stable_keys = wechat.stable_keys(&settings.apps)?;
        if settings.apps.is_empty() {
            return Ok(());
        }
        let stable_tokens = if stable_keys.is_empty() {
            None
        } else {
            Some(Arc::new(
                AppAccessTokens::initialize(ctx).map_err(|err| Error::string(&err.to_string()))?,
            ))
        };
        let deps = match ctx.shared_store.get::<Dependencies>() {
            Some(deps) => deps,
            None => Dependencies {
                secrets: Arc::new(EnvSecretReader),
                exchange: Arc::new(
                    WechatClient::new(Duration::from_millis(settings.wechat_timeout_ms))
                        .map_err(|err| Error::string(&err.to_string()))?,
                ),
                unix_millis: Arc::new(|| {
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64
                }),
            },
        };
        let mut apps = HashMap::new();
        for (entry, binding) in settings.apps.into_iter().zip(&bindings) {
            if entry.enabled {
                let secret = deps
                    .secrets
                    .read(&entry.secret_env)
                    .ok()
                    .filter(|value| !value.trim().is_empty())
                    .ok_or_else(|| Error::string("已启用小程序缺少可用的微信秘密"))?;
                let credentials = WechatCredentials::new(entry.wechat_app_id, secret);
                let app_tokens = stable_tokens
                    .as_ref()
                    .filter(|_| stable_keys.contains(entry.key.as_str()))
                    .cloned();
                if let Some(tokens) = &app_tokens {
                    tokens
                        .set_binding(binding.id(), BOOT_GENERATION, Some(credentials.clone()))
                        .map_err(|err| Error::string(&err.to_string()))?;
                }
                apps.insert(
                    entry.key,
                    EnabledApp {
                        id: binding.id(),
                        credentials,
                        quota: Mutex::default(),
                        stable_tokens: app_tokens,
                    },
                );
            }
        }
        ensure_bindings(&ctx.db, &bindings).await?;
        if let Some(tokens) = stable_tokens {
            ctx.shared_store.insert(tokens);
        }
        ctx.shared_store.insert(Arc::new(Self {
            apps,
            in_flight: Semaphore::new(MAX_IN_FLIGHT),
            exchange: deps.exchange,
            unix_millis: deps.unix_millis,
        }));
        Ok(())
    }

    pub fn get(ctx: &AppContext) -> Option<Arc<Self>> {
        ctx.shared_store.get::<Arc<Self>>()
    }

    pub fn resolve(&self, key: &str) -> Option<&EnabledApp> {
        if !is_valid_key(key) {
            return None;
        }
        self.apps.get(key)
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
            observe_dependency(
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
        let issued = observe_dependency(
            "postgresql.session.issue",
            Session::issue(db, app.id, code_session.open_id(), digest(&token)),
            database_outcome,
        )
        .await
        .map_err(|_| AuthError::Internal)?;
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
            return Err(AuthError::RateLimited(
                (MINUTE_MS - now % MINUTE_MS).div_ceil(1000),
            ));
        }
        let permit = self
            .in_flight
            .try_acquire()
            .map_err(|_| AuthError::RateLimited(1))?;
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

    pub async fn revalidate(&self, db: &impl ConnectionTrait) -> Result<(), AuthError> {
        (find_active(db, self.app, self.digest).await? == self.user)
            .then_some(())
            .ok_or(AuthError::Unauthorized)
    }
}

impl EnabledApp {
    pub(crate) fn wechat_app_id(&self) -> &str {
        self.credentials.app_id()
    }

    /// 仅给当前可信操作临用；应用归属与会话存活须在查询身份的同一快照中验证。
    pub async fn open_id_for_actor(
        &self,
        db: &impl ConnectionTrait,
        actor: &Authenticated,
    ) -> Result<WechatOpenId, AuthError> {
        if actor.app != self.id {
            return Err(AuthError::Unauthorized);
        }
        observe_dependency(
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
            .get(self.id, BOOT_GENERATION, deadline)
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
        if observe_dependency(
            "postgresql.session.revoke_active",
            Session::revoke_active(db, self.id, digest(token)),
            database_outcome,
        )
        .await
        .map_err(|_| AuthError::Internal)?
        {
            Ok(())
        } else {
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
    observe_dependency(
        "postgresql.session.find_active",
        Session::find_active(db, app, digest),
        database_outcome,
    )
    .await
    .map_err(|_| AuthError::Internal)?
    .ok_or(AuthError::Unauthorized)
}

fn database_outcome<T, E>(result: &Result<T, E>) -> &'static str {
    if result.is_ok() {
        "ok"
    } else {
        "database_error"
    }
}

fn valid_env_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|byte| byte == b'_' || byte.is_ascii_alphabetic())
        && bytes.all(|byte| byte == b'_' || byte.is_ascii_alphanumeric())
}

fn digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}
