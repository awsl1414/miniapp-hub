use async_trait::async_trait;
use loco_rs::{
    Result,
    app::{AppContext, Hooks},
    bgworker::Queue,
    boot::{BootResult, StartMode, create_app},
    config::Config,
    controller::{
        AppRoutes,
        middleware::{MiddlewareLayer, MiddlewareStackExt, default_middleware_stack},
    },
    environment::Environment,
    task::Tasks,
};
use migration::Migrator;
use std::{path::Path, sync::Arc};

use crate::{
    controllers,
    platform::{
        runtime::{PlatformRuntime, StartupGate},
        settings::{PlatformSettings, TelemetrySettings},
    },
    tasks, telemetry,
};
#[allow(unused_imports)]
use loco_rs::bgworker::BackgroundWorker;

use crate::middleware::access_log::AccessLog;

#[derive(Clone, Copy)]
pub enum ConfigCheckTarget {
    Start,
    PrivateFileReap,
}

tokio::task_local! {
    static CONFIG_CHECK_TARGET: ConfigCheckTarget;
}

impl ConfigCheckTarget {
    // Loco 在解析 CLI 后、连接运行依赖前加载配置，但加载钩子拿不到子命令。
    pub async fn scope<T>(self, run: impl std::future::Future<Output = T>) -> T {
        CONFIG_CHECK_TARGET.scope(self, run).await
    }

    fn validate(self, config: &Config) -> Result<()> {
        TelemetrySettings::parse(config)?;
        match self {
            Self::Start => {
                let settings = PlatformSettings::parse(config)?;
                settings.validate_start(config)?;
                settings.validate_standard_callbacks()
            }
            Self::PrivateFileReap => PlatformSettings::validate_reap(config),
        }
    }
}

pub struct App;
#[async_trait]
impl Hooks for App {
    fn app_name() -> &'static str {
        env!("CARGO_CRATE_NAME")
    }

    fn app_version() -> String {
        format!(
            "{} ({})",
            env!("CARGO_PKG_VERSION"),
            option_env!("BUILD_SHA")
                .or(option_env!("GITHUB_SHA"))
                .unwrap_or("dev")
        )
    }

    async fn boot(
        mode: StartMode,
        environment: &Environment,
        config: Config,
    ) -> Result<BootResult> {
        create_app::<Self, Migrator>(mode, environment, config).await
    }

    async fn load_config(environment: &Environment) -> Result<Config> {
        // 框架的 YAML 与模板错误可能带入渲染后的配置文本。
        let config = environment
            .load()
            .map_err(|_| loco_rs::Error::string("无法加载应用配置，请检查 YAML、模板和重复键"))?;
        if let Ok(target) = CONFIG_CHECK_TARGET.try_with(|target| *target) {
            target.validate(&config)?;
        }
        Ok(config)
    }

    fn init_logger(ctx: &AppContext) -> Result<bool> {
        telemetry::init(ctx)?;
        Ok(true)
    }

    async fn on_shutdown(ctx: &AppContext) {
        telemetry::shutdown(ctx).await;
    }

    async fn before_run(ctx: &AppContext) -> Result<()> {
        PlatformRuntime::assemble(ctx).await
    }

    async fn after_context(ctx: AppContext) -> Result<AppContext> {
        if !ctx.shared_store.contains::<Arc<StartupGate>>() {
            ctx.shared_store.insert(Arc::new(StartupGate::default()));
        }
        Ok(ctx)
    }

    fn middlewares(ctx: &AppContext) -> Vec<Box<dyn MiddlewareLayer>> {
        let mut stack = default_middleware_stack(ctx);
        stack.insert_before("request_id", Box::new(AccessLog));
        stack.insert_after(
            "request_id",
            Box::new(crate::middleware::access_log::CandidateRequestId {
                framework_enabled: ctx
                    .config
                    .server
                    .middlewares
                    .request_id
                    .as_ref()
                    .is_none_or(|setting| setting.enable),
            }),
        );
        stack.replace(
            "timeout_request",
            Box::new(crate::middleware::private_file_limits::PrivateFileTimeout(
                ctx.config
                    .server
                    .middlewares
                    .timeout_request
                    .clone()
                    .unwrap_or(loco_rs::controller::middleware::timeout::TimeOut {
                        enable: false,
                        timeout: 5000,
                    }),
            )),
        );
        stack
    }

    fn routes(ctx: &AppContext) -> AppRoutes {
        let routes = AppRoutes::with_default_routes()
            .add_route(controllers::webhooks::wechat_media_read::routes())
            .add_route(controllers::miniapps::precision_speed::routes())
            .add_route(controllers::platform::miniapp_sessions::routes())
            .add_route(controllers::platform::profile_privacy::routes())
            .add_route(controllers::platform::private_files::routes())
            .add_route(controllers::webhooks::wechat_callback::routes());
        if crate::miniapps::precision_speed::community::Community::get(ctx).is_some() {
            routes.add_route(controllers::miniapps::precision_speed_community::routes())
        } else {
            routes
        }
    }

    #[allow(unused_variables)]
    async fn connect_workers(ctx: &AppContext, queue: &Queue) -> Result<()> {
        Ok(())
    }

    fn register_tasks(tasks: &mut Tasks) {
        tasks.register(tasks::purge_miniapp_sessions::PurgeMiniappSessions);
        tasks.register(tasks::miniapp_privacy_purge::MiniappPrivacyPurge);
        tasks.register(tasks::miniapp_phone_purge::MiniappPhonePurge);
        tasks.register(tasks::miniapp_customer_service_inbox::MiniappCustomerServiceInbox);
        tasks.register(tasks::miniapp_private_file_reap::MiniappPrivateFileReap);
        tasks.register(tasks::precision_speed_sync::PrecisionSpeedSync);
        tasks.register(tasks::precision_speed_import::PrecisionSpeedImport);
        tasks.register(tasks::precision_speed_rollback::PrecisionSpeedRollback);
        tasks.register(tasks::notifications_check::NotificationsCheck);
        tasks.register(tasks::notifications_smoke::NotificationsSmoke);
        tasks.register(tasks::sweep_media_reviews::SweepMediaReviews);
        tasks.register(tasks::precision_speed_health::PrecisionSpeedHealth);
        tasks.register(tasks::reconcile_profile_avatars::ReconcileProfileAvatars);
        // tasks-inject：Loco 生成器在此注册任务。
    }

    async fn truncate(_ctx: &AppContext) -> Result<()> {
        Ok(())
    }

    async fn seed(_ctx: &AppContext, _base: &Path) -> Result<()> {
        Ok(())
    }
}
