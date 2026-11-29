use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::http::{HeaderMap, header};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use loco_rs::{Error, Result, app::AppContext};
use sea_orm::{ConnectionTrait, DatabaseConnection, prelude::Uuid};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::sync::{Semaphore, SemaphorePermit};

use super::applications::{AppId, Binding, ensure_bindings, is_valid_key, validate_bindings};
use crate::{
    integrations::wechat::{
        CodeSessionExchange, DEFAULT_EXCHANGE_TIMEOUT, EnvSecretReader, ExchangeError,
        SecretReader, WechatClient, WechatCredentials,
    },
    models::miniapp_sessions::{IssuedSession, Model as Session, UserId},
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

pub(crate) struct Sessions {
    apps: HashMap<String, EnabledApp>,
    in_flight: Semaphore,
    exchange: Arc<dyn CodeSessionExchange>,
    unix_millis: Clock,
}

pub(crate) struct EnabledApp {
    id: AppId,
    credentials: WechatCredentials,
    quota: Mutex<Minute>,
}

#[derive(Default)]
struct Minute {
    number: u64,
    used: u8,
}

#[derive(Debug)]
pub(crate) enum AuthError {
    Unauthorized,
    RateLimited(u64),
    Exchange(ExchangeError),
    Internal,
}

impl Sessions {
    pub(crate) async fn initialize(ctx: &AppContext) -> Result<()> {
        let settings = ctx
            .config
            .settings::<Settings>()
            .map_err(|_| Error::string("小程序会话设置格式无效"))?
            .miniapp_sessions;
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

        if settings.apps.is_empty() {
            return Ok(());
        }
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
                apps.insert(
                    entry.key,
                    EnabledApp {
                        id: binding.id(),
                        credentials: WechatCredentials::new(entry.wechat_app_id, secret),
                        quota: Mutex::default(),
                    },
                );
            }
        }
        ensure_bindings(&ctx.db, &bindings).await?;
        ctx.shared_store.insert(Arc::new(Self {
            apps,
            in_flight: Semaphore::new(MAX_IN_FLIGHT),
            exchange: deps.exchange,
            unix_millis: deps.unix_millis,
        }));
        Ok(())
    }

    pub(crate) fn get(ctx: &AppContext) -> Option<Arc<Self>> {
        ctx.shared_store.get::<Arc<Self>>()
    }

    pub(crate) fn resolve(&self, key: &str) -> Option<&EnabledApp> {
        if !is_valid_key(key) {
            return None;
        }
        self.apps.get(key)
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
pub(crate) struct Authenticated {
    app: AppId,
    user: UserId,
    digest: [u8; 32],
}

impl Authenticated {
    pub(crate) const fn app_id(&self) -> AppId {
        self.app
    }
    pub(crate) const fn user_id(&self) -> UserId {
        self.user
    }

    pub(crate) async fn revalidate(&self, db: &impl ConnectionTrait) -> Result<(), AuthError> {
        (find_active(db, self.app, self.digest).await? == self.user)
            .then_some(())
            .ok_or(AuthError::Unauthorized)
    }
}

impl EnabledApp {
    pub(crate) const fn id(&self) -> AppId {
        self.id
    }

    pub(crate) async fn authenticate(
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

pub(crate) fn bearer(headers: &HeaderMap) -> Option<&str> {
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
