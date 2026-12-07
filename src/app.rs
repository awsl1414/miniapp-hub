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
use serde::Deserialize;
use std::{path::Path, sync::Arc};

use crate::{
    controllers::{
        self,
        miniapps::precision_speed_community::{self, BindingUnavailable},
    },
    miniapps::precision_speed::{
        candidates::{CandidateRuntime, PublicationReader, SnapshotReader},
        catalog::publication_gate::publication_snapshot::{DatabaseEvidence, TrustedSource},
        public_egress::PublicEgress,
        startup,
    },
    platform::{
        applications::{AppId, Product},
        runtime::{PlatformRuntime, StartupGate},
        settings::{Object, PlatformSettings, TelemetrySettings, ValidatedPlatform},
    },
    tasks, telemetry,
};
#[allow(unused_imports)]
use loco_rs::bgworker::BackgroundWorker;

use crate::middleware::access_log::{AccessLog, PublicEntryRequestId, ScopedFrameworkLog};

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
                let (platform, _) = start_settings(config)?;
                platform.validate_standard_callbacks()
            }
            Self::PrivateFileReap => {
                PlatformSettings::validate_reap_with_products::<ProductSettings>(config)
            }
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ProductSettings {
    precision_speed: Object<startup::Settings>,
}

/// 独立调度任务不经过 HTTP 启动，但仍需与启动完全相同的产品参数校验。
pub(crate) fn precision_speed_settings(config: &Config) -> Result<startup::Startup> {
    start_settings(config).map(|(_, product)| product)
}

fn start_settings(config: &Config) -> Result<(ValidatedPlatform, startup::Startup)> {
    let (platform, products) = PlatformSettings::parse_with_products::<ProductSettings>(config)?;
    platform.validate_start(config)?;
    let precision_speed = products.precision_speed.0.validate(&platform)?;
    Ok((platform, precision_speed))
}

/// 候选读取器用它核对微信 `requestdomain` 是否覆盖 Hub 自身入口。
///
/// 只接受普通 HTTPS 公网入口；本机开发地址、带查询或片段的地址不登记来源，
/// 该应用随后按「没有当前发布」返回 503，而不是退回硬编码地址或放行任意入口。
fn hub_candidates_url(config: &loco_rs::config::Config) -> Option<String> {
    let raw = config.server.host.trim();
    if raw.len() > 2048 || raw.bytes().any(|byte| !byte.is_ascii_graphic()) {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    Some(raw.to_owned())
}

/// 社区是否作为整组路由登记。
///
/// 配置在加载与 `before_run` 阶段已校验，能走到路由装配说明配置有效；解析失败
/// 只可能来自直接调用 `App::routes` 的测试，此时保留登记（与开关引入前的装配一致），
/// 不因一个读不出的开关悄悄隐藏整组接口。
fn community_module_enabled(config: &loco_rs::config::Config) -> bool {
    start_settings(config).is_ok_and(|(_, product)| product.community_enabled())
}

fn resolve_community(
    ctx: &AppContext,
    key: &str,
) -> std::result::Result<Option<AppId>, BindingUnavailable> {
    let runtime = PlatformRuntime::get(ctx).ok_or(BindingUnavailable)?;
    Ok(runtime.products.resolve(key, Product::PrecisionSpeed))
}

#[cfg(test)]
#[path = "app/startup_tests.rs"]
pub(crate) mod startup_tests;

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
        let (platform, product) = start_settings(&ctx.config)?;
        let community_enabled = product.community_enabled();
        let public_egress = PublicEgress::new(
            product.public_egress,
            Arc::clone(&product.ingress),
            &platform.products,
            platform.bindings.iter().map(|binding| binding.id()),
        );
        let candidates = if platform.products.has_enabled(Product::PrecisionSpeed) {
            // 生产读取器只在产品绑定存在时装配。来源键与采集作业共用同一常量，
            // 微信双栏尚未接入写口，因此没有证据时仍安全返回 503。
            let sources = platform
                .bindings
                .iter()
                .filter(|binding| {
                    platform.products.product_for(binding.id()) == Some(Product::PrecisionSpeed)
                })
                .filter_map(|binding| {
                    Some((
                        binding.id(),
                        TrustedSource {
                            catalog: crate::miniapps::precision_speed::catalog::CATALOG_SOURCE
                                .to_owned(),
                            domains: crate::miniapps::precision_speed::catalog::DOMAIN_SOURCE
                                .to_owned(),
                            hub_url: hub_candidates_url(&ctx.config)?,
                        },
                    ))
                })
                .collect::<std::collections::HashMap<_, _>>();
            let reader: Arc<dyn PublicationReader> = Arc::new(SnapshotReader {
                db: ctx.db.clone(),
                sources,
                evidence: Arc::new(DatabaseEvidence),
            });
            Some(
                CandidateRuntime::prepare_with_ingress(
                    product.candidates,
                    product.ingress,
                    platform.bindings.iter().filter(|binding| {
                        platform.products.product_for(binding.id()) == Some(Product::PrecisionSpeed)
                    }),
                    Some(reader),
                )
                .await?,
            )
        } else {
            None
        };
        // 能力发现复用这一次装配的结果：请求期不重新推导依赖，否则日志与响应会脱节。
        let capabilities = controllers::platform::capabilities::Catalog::from_assembly(&platform);
        let (community, results) =
            PlatformRuntime::assemble_app(ctx, platform, |secrets, clock, review, timeout| {
                let results = product.results.prepare(secrets)?;
                // 关闭的模块不装运行时：没有任何路由会用到它。
                let community = if community_enabled {
                    product.community.prepare(clock, review, timeout)?
                } else {
                    None
                };
                Ok((community, results))
            })
            .await?;
        if let Some(results) = results {
            results.install(ctx)?;
        }
        // 装配成功才发布，避免把「没装上」的能力当成可用。
        ctx.shared_store.insert(Arc::new(capabilities));
        if let Some(community) = community {
            ctx.shared_store.insert(community);
        }
        if let Some(candidates) = candidates {
            ctx.shared_store.insert(Arc::new(candidates));
        }
        ctx.shared_store.insert(Arc::new(public_egress));
        Ok(())
    }

    async fn after_context(ctx: AppContext) -> Result<AppContext> {
        if !ctx.shared_store.contains::<Arc<StartupGate>>() {
            ctx.shared_store.insert(Arc::new(StartupGate::default()));
        }
        Ok(ctx)
    }

    fn middlewares(ctx: &AppContext) -> Vec<Box<dyn MiddlewareLayer>> {
        // 产品路由在自己的模块里声明中间件策略，通用层只读取这份声明。
        let policies = controllers::miniapps::ROUTE_POLICIES;
        let mut stack = default_middleware_stack(ctx);
        stack.replace("logger", Box::new(ScopedFrameworkLog::new(ctx, policies)));
        stack.insert_before("request_id", Box::new(AccessLog { policies }));
        stack.insert_after(
            "request_id",
            Box::new(PublicEntryRequestId {
                framework_enabled: ctx
                    .config
                    .server
                    .middlewares
                    .request_id
                    .as_ref()
                    .is_none_or(|setting| setting.enable),
                policies,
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
        let routes = AppRoutes::with_default_routes();
        // 社区是部署级模块开关：关闭时整组 /community/** 不挂载，这些路径因此不存在
        // （404），而不是逐接口返回「临时故障」。
        let routes = if community_module_enabled(&ctx.config) {
            routes.add_route(precision_speed_community::routes(resolve_community))
        } else {
            routes
        };
        routes
            .add_route(controllers::webhooks::wechat_media_read::routes())
            .add_route(controllers::miniapps::miniprogram_demo::routes())
            .add_route(controllers::miniapps::precision_speed::routes())
            .add_route(controllers::miniapps::precision_speed_results::routes())
            .add_route(controllers::platform::miniapp_sessions::routes())
            .add_route(controllers::platform::profile_privacy::routes())
            .add_route(controllers::platform::private_files::routes())
            .add_route(controllers::platform::capabilities::routes())
            .add_route(controllers::webhooks::wechat_callback::routes())
    }

    #[allow(unused_variables)]
    async fn connect_workers(ctx: &AppContext, queue: &Queue) -> Result<()> {
        Ok(())
    }

    fn register_tasks(tasks: &mut Tasks) {
        tasks.register(tasks::purge_miniapp_sessions::PurgeMiniappSessions);
        tasks.register(tasks::miniapp_privacy_purge::MiniappPrivacyPurge);
        tasks.register(tasks::miniapp_phone_purge::MiniappPhonePurge);
        tasks.register(tasks::miniapp_private_file_reap::MiniappPrivateFileReap);
        tasks.register(tasks::sweep_media_reviews::SweepMediaReviews);
        tasks.register(tasks::advance_community_media::AdvanceCommunityMedia);
        tasks.register(tasks::reconcile_profile_avatars::ReconcileProfileAvatars);
        tasks.register(tasks::precision_speed_web_job::PrecisionSpeedWebJob);
        tasks.register(tasks::precision_speed_catalog_bridge::PrecisionSpeedCatalogBridge);
        tasks.register(tasks::precision_speed_health_measure::PrecisionSpeedHealthMeasure);
        tasks.register(tasks::precision_speed_domain_sync::PrecisionSpeedDomainSync);
        tasks.register(tasks::precision_speed_evidence_chain::PrecisionSpeedEvidenceChain);
        // tasks-inject：Loco 生成器在此注册任务。
    }

    async fn truncate(_ctx: &AppContext) -> Result<()> {
        Ok(())
    }

    async fn seed(_ctx: &AppContext, _base: &Path) -> Result<()> {
        Ok(())
    }
}
