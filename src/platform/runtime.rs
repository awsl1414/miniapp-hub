use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};

use loco_rs::{Error, Result, app::AppContext, environment::Environment};
use sea_orm::{DatabaseConnection, TransactionTrait};
use tokio::sync::Mutex;

use super::{
    applications::{AppId, Binding, Product, ProductBindings},
    auth::{Dependencies, Sessions},
    content_safety::{
        media::MediaReviews,
        text::{TextReviewers, TextSafety},
    },
    customer_service::register_program_consumers,
    settings::{PlatformSettings, ValidatedRedis},
    storage::PrivateFiles,
    users::{
        phone::Phones,
        privacy::{Privacy, Publication},
    },
};
use crate::{
    controllers::miniapps::precision_speed_community::BindingUnavailable,
    integrations::{
        redis::{Redis, RedisFailure, RedisTransport},
        wechat::{
            EnvSecretReader, SecretReader,
            callback::{CallbackHandlers, Callbacks},
        },
    },
    miniapps::precision_speed::{candidates::CandidateRuntime, community::Community},
    models::miniapp_applications::ensure_bindings_in,
};

#[derive(Default)]
pub(crate) struct StartupGate(Mutex<bool>);

pub(crate) struct PlatformRuntime {
    products: ProductBindings,
    pub sessions: Option<Arc<Sessions>>,
    pub callbacks: Arc<Callbacks>,
    pub text_review: Option<Arc<dyn TextSafety>>,
    pub media_reviews: Option<Arc<MediaReviews>>,
    pub privacy: Arc<Privacy>,
    pub phones: Arc<Phones>,
    pub private_files: Option<Arc<PrivateFiles>>,
    pub speed_test_candidates: CandidateRuntime,
    _redis: Option<Redis>,
}

/// 受控夹具显式提供依赖；标准启动不从配置选择替身。
pub struct ControlledDependencies {
    auth: Dependencies,
    callbacks: CallbackHandlers,
    text_review: Option<Arc<dyn TextSafety>>,
    pub(crate) stable_token_addr: Option<std::net::SocketAddr>,
    #[cfg(test)]
    pub(crate) text_review_addr: Option<std::net::SocketAddr>,
    #[cfg(test)]
    pub(crate) media_review_addr: Option<std::net::SocketAddr>,
    pub(crate) phone_addr: Option<std::net::SocketAddr>,
}

struct StagedDependencies(ControlledDependencies);

impl ControlledDependencies {
    pub fn new(auth: Dependencies) -> Self {
        Self {
            auth,
            callbacks: CallbackHandlers::default(),
            text_review: None,
            stable_token_addr: None,
            #[cfg(test)]
            text_review_addr: None,
            #[cfg(test)]
            media_review_addr: None,
            phone_addr: None,
        }
    }

    pub fn with_loopback_phone(mut self, addr: std::net::SocketAddr) -> Result<Self> {
        if !addr.ip().is_loopback() {
            return Err(Error::string("合成微信手机号上游必须为回环地址"));
        }
        self.stable_token_addr = Some(addr);
        self.phone_addr = Some(addr);
        Ok(self)
    }

    pub fn with_callbacks(mut self, callbacks: CallbackHandlers) -> Self {
        self.callbacks = callbacks;
        self
    }

    pub fn with_text_review(mut self, review: Arc<dyn TextSafety>) -> Self {
        self.text_review = Some(review);
        self
    }

    /// 依赖在启动时一次性消费，不是运行态的替换入口。
    pub fn stage(self, ctx: &AppContext) -> Result<()> {
        if self.phone_addr.is_some() && ctx.environment != Environment::Test {
            return Err(Error::string("只允许在测试环境注入合成手机号上游"));
        }
        let gate = ctx
            .shared_store
            .get::<Arc<StartupGate>>()
            .ok_or_else(missing_gate)?;
        let attempted = gate.0.try_lock().map_err(|_| already_started())?;
        if *attempted || ctx.shared_store.contains::<StagedDependencies>() {
            return Err(already_started());
        }
        ctx.shared_store.insert(StagedDependencies(self));
        Ok(())
    }
}

impl PlatformRuntime {
    pub(crate) fn resolve_precision_speed(
        ctx: &AppContext,
        key: &str,
    ) -> std::result::Result<Option<AppId>, BindingUnavailable> {
        let runtime = Self::get(ctx).ok_or(BindingUnavailable)?;
        Ok(runtime.products.resolve(key, Product::PrecisionSpeed))
    }

    pub fn get(ctx: &AppContext) -> Option<Arc<Self>> {
        ctx.shared_store.get::<Arc<Self>>()
    }

    pub async fn assemble(ctx: &AppContext) -> Result<()> {
        Self::assemble_with(ctx, persist).await
    }

    async fn assemble_with(
        ctx: &AppContext,
        persist_candidate: impl AsyncFnOnce(
            &DatabaseConnection,
            &[Binding],
            &[Publication],
            &Phones,
        ) -> Result<()>
        + Send,
    ) -> Result<()> {
        let gate = ctx
            .shared_store
            .get::<Arc<StartupGate>>()
            .ok_or_else(missing_gate)?;
        let mut attempted = gate.0.try_lock().map_err(|_| already_started())?;
        if *attempted {
            return Err(already_started());
        }
        *attempted = true;
        let controlled = ctx
            .shared_store
            .remove::<StagedDependencies>()
            .map(|deps| deps.0);
        let settings = PlatformSettings::parse(&ctx.config)?;
        let budget = settings.validate_start(&ctx.config)?;
        let private_files = PrivateFiles::prepare(ctx, settings.private_files)?;
        let env = EnvSecretReader;
        let secrets = controlled
            .as_ref()
            .map_or(&env as &dyn SecretReader, |deps| deps.auth.secrets.as_ref());
        let sessions = budget
            .map(|budget: Duration| {
                Sessions::prepare(
                    &settings.enabled,
                    budget,
                    controlled.as_ref().map(|deps| &deps.auth),
                    secrets,
                    controlled.as_ref().and_then(|deps| deps.stable_token_addr),
                )
            })
            .transpose()?
            .map(Arc::new);
        let mut handlers = controlled
            .as_ref()
            .map(|deps| deps.callbacks.clone())
            .unwrap_or_default();
        register_program_consumers(&ctx.db, &settings.enabled, &mut handlers)?;
        let media_reviews = MediaReviews::prepare(
            &ctx.db,
            &settings.enabled,
            private_files.clone(),
            sessions.clone(),
            &mut handlers,
            #[cfg(test)]
            controlled.as_ref().and_then(|deps| deps.media_review_addr),
        )?;
        let callbacks = Arc::new(Callbacks::prepare(&settings.enabled, handlers, secrets)?);
        let text_review = TextReviewers::prepare(
            &settings.enabled,
            controlled
                .as_ref()
                .and_then(|deps| deps.text_review.clone()),
            #[cfg(test)]
            controlled.as_ref().and_then(|deps| deps.text_review_addr),
        )?;
        let community = settings
            .community_cursor_key_env
            .as_ref()
            .map(|reference| {
                let invalid =
                    || Error::string("Precision Speed 社区游标签名秘密不可用或不足 32 字节");
                let value = reference.read_value(secrets).ok_or_else(invalid)?;
                let key = STANDARD.decode(value).map_err(|_| invalid())?;
                if key.len() < 32 {
                    return Err(invalid());
                }
                let clock = controlled
                    .as_ref()
                    .map(|deps| deps.auth.unix_millis.clone())
                    .unwrap_or_else(|| {
                        Arc::new(|| {
                            SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_millis() as u64
                        })
                    });
                Ok(Arc::new(Community::new(
                    clock,
                    Sha256::digest(key).into(),
                    text_review.clone(),
                    Duration::from_millis(700),
                )))
            })
            .transpose()?;
        let redis = match settings.redis {
            ValidatedRedis::Disabled => None,
            ValidatedRedis::Enabled(reference) => {
                let uri = reference
                    .read_value(secrets)
                    .ok_or_else(|| Error::wrap(RedisFailure::InvalidConfig))?;
                let transport = match ctx.environment {
                    Environment::Development | Environment::Test => RedisTransport::Development,
                    _ => RedisTransport::TlsOnly,
                };
                Some(Redis::connect(&uri, transport).await.map_err(Error::wrap)?)
            }
        };
        let redis_status = if redis.is_some() { "ready" } else { "disabled" };
        let speed_test_candidates = CandidateRuntime::prepare(
            settings.speed_test_candidates,
            settings
                .enabled
                .iter()
                .filter(|app| app.capabilities.speed_test_candidates)
                .map(|app| &app.binding),
        )
        .await?;
        let phones = Arc::new(Phones::prepare(
            &settings.enabled,
            secrets,
            controlled.as_ref().and_then(|deps| deps.phone_addr),
        )?);
        let mut publications: Vec<_> = settings
            .enabled
            .into_iter()
            .filter_map(|app| {
                app.capabilities.profile_privacy.map(|notice| {
                    notice.into_publication(app.binding.id(), app.capabilities.profile_avatar)
                })
            })
            .collect();
        publications.sort_by_key(|p| p.app);
        let candidate = Arc::new(Self {
            products: settings.products,
            sessions,
            callbacks,
            text_review,
            media_reviews,
            privacy: Arc::new(Privacy::prepare(&publications)),
            phones: Arc::clone(&phones),
            private_files,
            speed_test_candidates,
            _redis: redis,
        });
        persist_candidate(&ctx.db, &settings.bindings, &publications, &phones).await?;
        if let Some(community) = community {
            ctx.shared_store.insert(community);
        }
        ctx.shared_store.insert(candidate);
        tracing::debug!(redis_status, "平台运行态已发布");
        Ok(())
    }
}

async fn persist(
    db: &DatabaseConnection,
    bindings: &[Binding],
    publications: &[Publication],
    phones: &Phones,
) -> Result<()> {
    if bindings.is_empty() {
        return Ok(());
    }
    let txn = db
        .begin()
        .await
        .map_err(|_| Error::string("无法开启平台登记事务"))?;
    let outcome = async {
        ensure_bindings_in(&txn, bindings)
            .await
            .map_err(|err| Error::string(&err.to_string()))?;
        for notice in publications {
            notice
                .publish(&txn)
                .await
                .map_err(|_| Error::string("无法核对平台隐私声明"))?;
        }
        let mut apps: Vec<_> = bindings.iter().map(Binding::id).collect();
        apps.sort_unstable();
        for app in apps {
            let avatar = publications.iter().any(|p| p.app == app && p.avatar);
            crate::models::miniapp_profile_avatars::enable_in(&txn, app, avatar)
                .await
                .map_err(|_| Error::string("无法核对头像能力"))?;
            phones
                .publish(&txn, app)
                .await
                .map_err(|_| Error::string("无法核对手机号能力或摘要键轮换条件"))?;
        }
        Ok(())
    }
    .await;
    if let Err(error) = outcome {
        txn.rollback()
            .await
            .map_err(|_| Error::string("无法确认平台登记事务已回滚"))?;
        return Err(error);
    }
    txn.commit().await.map_err(|_| commit_unconfirmed())
}

fn commit_unconfirmed() -> Error {
    Error::string("平台登记提交未确认；发布前须从新连接核对持久状态")
}

#[cfg(test)]
#[path = "runtime/tests.rs"]
mod tests;

fn missing_gate() -> Error {
    Error::string("缺少平台启动上下文")
}
fn already_started() -> Error {
    Error::string("平台已装配或正在装配，禁止热重绑")
}
