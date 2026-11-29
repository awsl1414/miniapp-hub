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
use std::path::Path;

use crate::{
    controllers,
    integrations::wechat::callback::Callbacks,
    platform::{
        auth::Sessions, content_safety::text::TextReviewers, customer_service::ProgramApps,
        users::privacy::Privacy,
    },
    tasks, telemetry,
};
#[allow(unused_imports)]
use loco_rs::bgworker::BackgroundWorker;

use crate::middleware::access_log::AccessLog;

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

    fn init_logger(ctx: &AppContext) -> Result<bool> {
        telemetry::init(ctx)?;
        Ok(true)
    }

    async fn on_shutdown(ctx: &AppContext) {
        telemetry::shutdown(ctx).await;
    }

    async fn before_run(ctx: &AppContext) -> Result<()> {
        Sessions::initialize(ctx).await?;
        ProgramApps::initialize(ctx)?;
        Callbacks::initialize(ctx)?;
        TextReviewers::initialize(ctx)?;
        Privacy::initialize(ctx).await?;
        Ok(())
    }

    async fn after_context(ctx: AppContext) -> Result<AppContext> {
        crate::platform::storage::PrivateFiles::initialize(&ctx)?;
        Ok(ctx)
    }

    fn middlewares(ctx: &AppContext) -> Vec<Box<dyn MiddlewareLayer>> {
        let mut stack = default_middleware_stack(ctx);
        stack.insert_before("request_id", Box::new(AccessLog));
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
        tasks.register(tasks::miniapp_customer_service_inbox::MiniappCustomerServiceInbox);
        tasks.register(tasks::miniapp_private_file_reap::MiniappPrivateFileReap);
        // tasks-inject：Loco 生成器在此注册任务。
    }

    async fn truncate(_ctx: &AppContext) -> Result<()> {
        Ok(())
    }

    async fn seed(_ctx: &AppContext, _base: &Path) -> Result<()> {
        Ok(())
    }
}
