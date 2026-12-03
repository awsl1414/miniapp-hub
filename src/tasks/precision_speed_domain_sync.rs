//! 微信 `getDomainInfo` 双栏同步作业。
//!
//! 对已启用且显式绑定 `precision-speed` 的应用读取服务器域名配置，把
//! `requestdomain` / `wsrequestdomain` 推进为 domains 发布事实。读取失败、
//! 无稳定凭证或当前没有目录时都不写双栏，既有有效证据保持到自身截止时间。
//!
//! 调度条目默认 `run_on_start: false`；未显式触发时任务不运行。没有合格应用
//! 时在建立网络客户端之前返回，不产生任何外部请求。

use loco_rs::prelude::*;

use crate::{
    integrations::wechat::domain_info::WechatDomainInfo,
    miniapps::precision_speed::catalog::domain_sync::{self, Synced},
    platform::{applications::Product, runtime::PlatformRuntime},
    telemetry::LogDomain,
};

pub struct PrecisionSpeedDomainSync;

#[async_trait]
impl Task for PrecisionSpeedDomainSync {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "precision_speed_domain_sync".to_owned(),
            detail: "读取微信服务器域名双栏并推进候选的 domains 发布事实".to_owned(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        crate::tasks::logged!(LogDomain::TASK_PRECISION_SPEED_DOMAIN_SYNC, async {
            if !vars.args().is_empty() {
                return Err(Error::string("此任务不接受参数"));
            }
            // 任务进程与 HTTP 进程分开启动：独立调度进程需要自己完成平台登记。
            if PlatformRuntime::get(ctx).is_none() {
                PlatformRuntime::assemble(ctx).await?;
            }
            let runtime =
                PlatformRuntime::get(ctx).ok_or_else(|| Error::string("平台运行时不可用"))?;
            let bindings = crate::platform::settings::PlatformSettings::parse(&ctx.config)?
                .bindings
                .into_iter()
                .filter(|binding| {
                    runtime.products.product_for(binding.id()) == Some(Product::PrecisionSpeed)
                })
                .collect::<Vec<_>>();
            if bindings.is_empty() {
                crate::log_info!(
                    LogDomain::TASK_PRECISION_SPEED_DOMAIN_SYNC,
                    reason = "no_bound_app",
                    "domain_sync_skipped"
                );
                return Ok(());
            }
            let sessions = runtime
                .sessions
                .clone()
                .ok_or_else(|| Error::string("平台未启用微信凭证"))?;
            let now = || {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |elapsed| elapsed.as_millis() as u64)
            };
            let mut client = None::<WechatDomainInfo>;
            for binding in bindings {
                let key = binding.key().to_owned();
                let binding = &binding;
                let Some(app) = sessions.resolve_id(binding.id()) else {
                    crate::log_info!(
                        LogDomain::TASK_PRECISION_SPEED_DOMAIN_SYNC,
                        app = key.as_str(),
                        reason = "not_enabled",
                        "domain_sync_skipped"
                    );
                    continue;
                };
                if client.is_none() {
                    client = Some(WechatDomainInfo::new().map_err(Error::wrap)?);
                }
                let client = client.as_ref().expect("客户端刚初始化");
                let outcome = domain_sync::sync_app(&ctx.db, app, binding, client, &now)
                    .await
                    .map_err(Error::wrap)?;
                match &outcome {
                    Synced::Applied { generation } => {
                        crate::log_info!(
                            LogDomain::TASK_PRECISION_SPEED_DOMAIN_SYNC,
                            app = key.as_str(),
                            generation,
                            "domain_sync_applied"
                        );
                    }
                    Synced::FetchFailed(error) => {
                        // 单轮读取失败不清既有事实，可自动恢复，但要知道是哪种失败。
                        crate::log_warn!(
                            LogDomain::TASK_PRECISION_SPEED_DOMAIN_SYNC,
                            app = key.as_str(),
                            error = %error,
                            "domain_sync_fetch_failed"
                        );
                    }
                    other => {
                        crate::log_info!(
                            LogDomain::TASK_PRECISION_SPEED_DOMAIN_SYNC,
                            app = key.as_str(),
                            outcome = other.outcome(),
                            "domain_sync_unchanged"
                        );
                    }
                }
            }
            Ok(())
        })
        .await
    }
}
