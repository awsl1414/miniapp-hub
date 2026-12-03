//! 把网页采集结果推进为候选目录与端点事实。
//!
//! 采集作业本身只写采集账本，不碰候选投影读取的发布事实；本任务负责在
//! 一轮完整采集后桥接两者。它不产出健康或计量：真实双向协议未逆向，
//! 缺少这两类证据时候选仍按设计返回 503。
//!
//! 只处理已启用且显式绑定 `precision-speed` 的应用；没有绑定时不外呼。

use loco_rs::prelude::*;

use crate::{
    miniapps::precision_speed::catalog::{
        bridge::{Bridged, WEB_JOB_ADAPTER, publish_catalog},
        publication_gate::publication_facts::StoreError,
    },
    platform::{applications::Product, runtime::PlatformRuntime},
    telemetry::LogDomain,
};

/// 适配器键由候选设置显式登记。默认空集合表示没有可测协议，桥接只登记目录。
fn adapter(settings: &crate::miniapps::precision_speed::startup::Startup) -> String {
    settings
        .candidates
        .adapters()
        .first()
        .cloned()
        .unwrap_or_else(|| WEB_JOB_ADAPTER.to_owned())
}

pub struct PrecisionSpeedCatalogBridge;

#[async_trait]
impl Task for PrecisionSpeedCatalogBridge {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "precision_speed_catalog_bridge".to_owned(),
            detail: "把网页采集的完整目录推进为候选发布事实与端点技术事实".to_owned(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        crate::tasks::logged!(LogDomain::TASK_PRECISION_SPEED_CATALOG_BRIDGE, async {
            if !vars.args().is_empty() {
                return Err(Error::string("此任务不接受参数"));
            }
            // 任务进程与 HTTP 进程分开启动：独立调度进程需要自己完成平台登记。
            if PlatformRuntime::get(ctx).is_none() {
                PlatformRuntime::assemble(ctx).await?;
            }
            let runtime =
                PlatformRuntime::get(ctx).ok_or_else(|| Error::string("平台运行时不可用"))?;
            let startup = crate::app::precision_speed_settings(&ctx.config)?;
            let adapter = adapter(&startup);
            let budget = startup.budget;
            let now = || {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |elapsed| elapsed.as_millis() as u64)
            };
            let bindings = crate::platform::settings::PlatformSettings::parse(&ctx.config)?
                .bindings
                .into_iter()
                .filter(|binding| {
                    runtime.products.product_for(binding.id()) == Some(Product::PrecisionSpeed)
                })
                .collect::<Vec<_>>();
            for binding in bindings {
                let binding = &binding;
                match publish_catalog(&ctx.db, binding, &adapter, budget, now).await {
                    Ok(Bridged::NotReady) => {
                        crate::log_info!(
                            LogDomain::TASK_PRECISION_SPEED_CATALOG_BRIDGE,
                            app = binding.key(),
                            "catalog_bridge_not_ready"
                        );
                    }
                    Ok(Bridged::Unchanged) => {
                        crate::log_info!(
                            LogDomain::TASK_PRECISION_SPEED_CATALOG_BRIDGE,
                            app = binding.key(),
                            "catalog_bridge_unchanged"
                        );
                    }
                    Ok(Bridged::Applied {
                        generation,
                        members,
                    }) => {
                        crate::log_info!(
                            LogDomain::TASK_PRECISION_SPEED_CATALOG_BRIDGE,
                            app = binding.key(),
                            generation,
                            members,
                            "catalog_bridge_applied"
                        );
                    }
                    Err(StoreError::InvalidInput) => {
                        // 候选目录的入参不合规属于上游数据问题，需要有人看。
                        crate::log_warn!(
                            LogDomain::TASK_PRECISION_SPEED_CATALOG_BRIDGE,
                            app = binding.key(),
                            "catalog_bridge_rejected"
                        );
                    }
                    Err(error) => {
                        return Err(Error::string(&format!(
                            "应用 {} 的候选目录桥接失败：{error}",
                            binding.key()
                        )));
                    }
                }
            }
            Ok(())
        })
        .await
    }
}
