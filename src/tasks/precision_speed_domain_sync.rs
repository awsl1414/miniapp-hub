//! 微信 `getDomainInfo` 双栏同步作业。
//!
//! 对已启用且显式绑定 `precision-speed` 的应用读取服务器域名配置，把
//! `requestdomain` / `wsrequestdomain` 推进为 domains 发布事实。读取失败、
//! 无稳定凭证或当前没有目录时都不写双栏，既有有效证据保持到自身截止时间。
//!
//! 开跑前先自查前置：当前代目录还没由桥接推进时记 `domain_sync_skipped` 并返回成功。
//! 双栏写入以当前目录为对账基准，先于目录推进就写只会写出一份没有目录可对的孤立双栏。
//! 调度进程给每个 `run_on_start` 作业各起一个子进程且不等待完成，启动瞬间四个单环节
//! 作业会并发，前置自查因此是顺序约束的可执行形式。
//!
//! 调度进程启动时的有序预热由 `precision_speed_evidence_chain` 统一调用本作业的实现。

use loco_rs::prelude::*;

use crate::{
    integrations::wechat::domain_info::WechatDomainInfo,
    miniapps::precision_speed::catalog::{
        domain_sync::{self, Synced},
        health,
        publication_gate::publication_facts::StreamState,
    },
    platform::{applications::Product, runtime::PlatformRuntime},
    telemetry::LogDomain,
};

/// 双栏同步的跳过原因闭集。与 `SkipReason` 同风格：告警按字面量聚合，
/// 拼接动态字符串会让规则随文案漂移。
mod skip_reason {
    /// 没有绑定 `precision-speed` 的应用。
    pub(super) const NO_BOUND_APP: &str = "no_bound_app";
    /// 当前代目录还没由桥接推进：双栏没有可对账的基准。
    pub(super) const CATALOG_NOT_CURRENT: &str = "catalog_not_current";
    /// 绑定应用未启用或未建立会话。
    pub(super) const NOT_ENABLED: &str = "not_enabled";
}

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
            sync(ctx).await
        })
        .await
    }
}

pub(crate) async fn sync(ctx: &AppContext) -> Result<()> {
    // 任务进程与 HTTP 进程分开启动：独立调度进程需要自己完成平台登记。
    if PlatformRuntime::get(ctx).is_none() {
        PlatformRuntime::assemble(ctx).await?;
    }
    let runtime = PlatformRuntime::get(ctx).ok_or_else(|| Error::string("平台运行时不可用"))?;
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
            reason = skip_reason::NO_BOUND_APP,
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
        // 前置自查：双栏写入以当前代目录为对账基准。目录没推进时数据链上游还没轮到
        // 本环节，直接跳过而不写孤立双栏；判据取自证据台账的只读汇总，与读侧准入同源。
        let state = health::evidence_state(&ctx.db, binding, now())
            .await
            .map_err(Error::wrap)?;
        if state.catalog != StreamState::Fresh {
            crate::log_warn!(
                LogDomain::TASK_PRECISION_SPEED_DOMAIN_SYNC,
                app = key.as_str(),
                reason = skip_reason::CATALOG_NOT_CURRENT,
                "domain_sync_skipped"
            );
            continue;
        }
        let Some(app) = sessions.resolve_id(binding.id()) else {
            crate::log_info!(
                LogDomain::TASK_PRECISION_SPEED_DOMAIN_SYNC,
                app = key.as_str(),
                reason = skip_reason::NOT_ENABLED,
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
}
