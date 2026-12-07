use std::{sync::Arc, time::Duration};

use loco_rs::{Error, Result, app::AppContext, environment::Environment};
use sea_orm::{DatabaseConnection, TransactionTrait};
use tokio::sync::Mutex;

use super::{
    applications::{Binding, ProductBindings},
    auth::{Clock, Dependencies, Sessions},
    content_safety::{
        media::MediaReviews,
        text::{TextReviewers, TextSafety},
    },
    customer_service::register_program_consumers,
    settings::{PlatformSettings, ValidatedPlatform, ValidatedRedis, request_timeout},
    storage::PrivateFiles,
    users::{
        phone::Phones,
        privacy::{Privacy, Publication},
    },
};
use crate::{
    integrations::{
        redis::{Redis, RedisFailure, RedisTransport},
        wechat::{
            EnvSecretReader, SecretReader,
            callback::{CallbackHandlers, Callbacks},
        },
    },
    models::miniapp_applications::ensure_bindings_in,
    telemetry::LogDomain,
};

#[derive(Default)]
pub(crate) struct StartupGate(Mutex<bool>);

pub(crate) struct PlatformRuntime {
    pub products: ProductBindings,
    pub sessions: Option<Arc<Sessions>>,
    pub callbacks: Arc<Callbacks>,
    pub text_review: Option<Arc<dyn TextSafety>>,
    pub media_reviews: Option<Arc<MediaReviews>>,
    pub privacy: Arc<Privacy>,
    pub phones: Arc<Phones>,
    pub private_files: Option<Arc<PrivateFiles>>,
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
    pub fn get(ctx: &AppContext) -> Option<Arc<Self>> {
        ctx.shared_store.get::<Arc<Self>>()
    }

    pub async fn assemble(ctx: &AppContext) -> Result<()> {
        Self::assemble_inner(
            ctx,
            || PlatformSettings::parse(&ctx.config),
            |_, _, _, _| Ok(()),
            persist,
        )
        .await
    }

    // 先构造但不发布附属运行态；只有平台登记提交确认后，App 才取得它。
    pub(crate) async fn assemble_app<T: Send>(
        ctx: &AppContext,
        settings: ValidatedPlatform,
        prepare: impl FnOnce(
            &dyn SecretReader,
            Option<Clock>,
            Option<Arc<dyn TextSafety>>,
            Duration,
        ) -> Result<T>
        + Send,
    ) -> Result<T> {
        Self::assemble_inner(ctx, || Ok(settings), prepare, persist).await
    }

    #[cfg(test)]
    pub(crate) async fn assemble_with(
        ctx: &AppContext,
        persist_candidate: impl AsyncFnOnce(
            &DatabaseConnection,
            &[Binding],
            &[Publication],
            &Phones,
        ) -> Result<()>
        + Send,
    ) -> Result<()> {
        Self::assemble_inner(
            ctx,
            || PlatformSettings::parse(&ctx.config),
            |_, _, _, _| Ok(()),
            persist_candidate,
        )
        .await
    }

    async fn assemble_inner<T: Send>(
        ctx: &AppContext,
        settings: impl FnOnce() -> Result<ValidatedPlatform> + Send,
        prepare: impl FnOnce(
            &dyn SecretReader,
            Option<Clock>,
            Option<Arc<dyn TextSafety>>,
            Duration,
        ) -> Result<T>
        + Send,
        persist_candidate: impl AsyncFnOnce(
            &DatabaseConnection,
            &[Binding],
            &[Publication],
            &Phones,
        ) -> Result<()>
        + Send,
    ) -> Result<T> {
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
        let settings = settings()?;
        settings.validate_start(&ctx.config)?;
        // 装配结果只在这里说一次：配置校验各调用点都会跑，日志只该出现在真正装配时。
        // 三种结果互斥，靠事件名就能分流告警：装好了 info、缺依赖 warn、显式关闭 debug。
        for app in &settings.enabled {
            let app_id = app.binding.key();
            for (domain, reason) in &app.assembly.skipped {
                crate::log_warn!(
                    LogDomain::PLATFORM,
                    app_id = %app_id,
                    domain = *domain,
                    reason = reason.as_str(),
                    "capability_skipped"
                );
            }
            for domain in &app.assembly.disabled {
                crate::log_debug!(
                    LogDomain::PLATFORM,
                    app_id = %app_id,
                    domain = *domain,
                    "capability_disabled"
                );
            }
            crate::log_info!(
                LogDomain::PLATFORM,
                app_id = %app_id,
                domains = ?app.assembly.assembled,
                "app_assembled"
            );
        }
        let timeout = request_timeout(&ctx.config);
        let private_files = PrivateFiles::prepare(ctx, settings.private_files)?;
        let env = EnvSecretReader;
        let secrets = controlled
            .as_ref()
            .map_or(&env as &dyn SecretReader, |deps| deps.auth.secrets.as_ref());
        // 没有任何启用的应用就不构造会话：换码客户端只服务于这些应用。
        let sessions = if settings.enabled.is_empty() {
            None
        } else {
            Some(Arc::new(Sessions::prepare(
                &settings.enabled,
                timeout,
                controlled.as_ref().map(|deps| &deps.auth),
                secrets,
                controlled.as_ref().and_then(|deps| deps.stable_token_addr),
            )?))
        };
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
            timeout,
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
        let clock = controlled
            .as_ref()
            .map(|deps| Arc::clone(&deps.auth.unix_millis));
        let product = prepare(secrets, clock, text_review.clone(), timeout)?;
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
        let phones = Arc::new(Phones::prepare(
            &settings.enabled,
            secrets,
            controlled.as_ref().and_then(|deps| deps.phone_addr),
            timeout,
        )?);
        let mut publications: Vec<_> = settings
            .enabled
            .into_iter()
            .filter_map(|app| {
                app.domains().profile_privacy.as_ref().map(|notice| {
                    notice
                        .clone()
                        .into_publication(app.binding.id(), app.domains().profile_avatar)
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
            _redis: redis,
        });
        persist_candidate(&ctx.db, &settings.bindings, &publications, &phones).await?;
        ctx.shared_store.insert(candidate);
        crate::log_debug!(LogDomain::PLATFORM, redis_status, "platform_runtime_ready");
        Ok(product)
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
