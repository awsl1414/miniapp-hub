//! 候选证据链：按依赖顺序跑完采集、桥接、双栏与健康测量。
//!
//! 链路顺序是业务约束，不是排程巧合：
//!
//! ```text
//! 采集 web_job → 桥接 catalog_bridge → 微信双栏 domain_sync → 健康 health_measure
//! ```
//!
//! - 桥接只把完整采集批次推进为当前代目录与端点事实；采集没跑完时它只能报
//!   `bridged=unchanged`。
//! - 健康测量只测具备当前代端点事实的成员；桥接没推进时它只会报 `nodes=0`。
//! - 健康证据的绑定包含当前代目录与双栏版本，目录或双栏任一先推进都会把它作废。
//!   先测健康再让双栏推进时，每轮双栏都会清掉刚写的证据，候选在这段窗口里恒为 503。
//!
//! Loco 1.3.1 给每个 `run_on_start` 作业各起一个子进程，不等待完成（`scheduler.rs`
//! 的 `spawn_job`）。四个单环节作业同时带 `run_on_start` 时，它们会在启动瞬间并发，
//! 顺序由进程调度决定，所以预热常常写出无效证据。启动预热因此集中到本作业：它在
//! 一个进程内按序调用四段实现，任一环节失败即停。
//!
//! 本作业只负责启动预热。周期刷新仍由四个单环节作业按各自的错峰排程执行；它们单独
//! 触发时也走同一份实现。启动时刻若正好落在错峰窗口前一刻，下一轮错峰仍会按序覆盖
//! 本轮证据，与稳态行为一致。

use loco_rs::prelude::*;

use crate::{
    miniapps::precision_speed::catalog::health,
    platform::{applications::Product, runtime::PlatformRuntime},
    tasks::{
        precision_speed_catalog_bridge::bridge, precision_speed_domain_sync::sync,
        precision_speed_health_measure::measure, precision_speed_web_job::collect,
    },
    telemetry::LogDomain,
};

pub struct PrecisionSpeedEvidenceChain;

#[async_trait]
impl Task for PrecisionSpeedEvidenceChain {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "precision_speed_evidence_chain".to_owned(),
            detail: "按采集、桥接、双栏、健康的顺序跑一轮候选证据链".to_owned(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        crate::tasks::logged!(LogDomain::TASK_PRECISION_SPEED_EVIDENCE_CHAIN, async {
            if !vars.args().is_empty() {
                return Err(Error::string("此任务不接受参数"));
            }
            run_chain(ctx).await
        })
        .await
    }
}

/// 按依赖顺序执行四段，前一环节失败时不再执行后续环节。
///
/// 失败即停可以避免用不完整的上游事实继续推进：例如桥接失败时若仍跑健康测量，
/// 健康证据会绑定上一代目录，写进去也立即失效。
///
/// 本作业是周期性兜底，不是四段作业的替代：它只在「当前证据缺一环或临近到期」时
/// 才真跑，稳态下每次触发只是两条只读查询。判断依据是证据台账里的齐全度与最早的
/// 截止时间，不复制读侧准入判据（准入仍由读视图决定）。
pub(crate) async fn run_chain(ctx: &AppContext) -> Result<()> {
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
    let mut gaps = Vec::new();
    for binding in &bindings {
        let state = health::evidence_state(&ctx.db, binding, now_ms())
            .await
            .map_err(Error::wrap)?;
        let reason = match state.missing() {
            Some(reason) => reason,
            None => match state.earliest_deadline_ms {
                // 证据齐全但最早一条临近到期：提前补跑，不等它真的过期。
                Some(deadline) if deadline <= now_ms().saturating_add(REFRESH_LEAD_MS) => {
                    "expiring"
                }
                _ => continue,
            },
        };
        crate::log_debug!(
            LogDomain::TASK_PRECISION_SPEED_EVIDENCE_CHAIN,
            app = binding.key(),
            reason,
            members = state.members,
            endpoint_facts = state.endpoint_facts,
            health = state.health,
            metering = state.metering,
            earliest_deadline_ms = state.earliest_deadline_ms.unwrap_or(0),
            "evidence_chain_gap"
        );
        gaps.push(format!("{}:{reason}", binding.key()));
    }
    if gaps.is_empty() {
        // 稳态：四段作业都在跑，最早截止在预警窗口之外。不建客户端、不发请求。
        crate::log_info!(
            LogDomain::TASK_PRECISION_SPEED_EVIDENCE_CHAIN,
            apps = bindings.len(),
            "evidence_chain_skipped"
        );
        return Ok(());
    }
    crate::log_info!(
        LogDomain::TASK_PRECISION_SPEED_EVIDENCE_CHAIN,
        gaps = ?gaps,
        "evidence_chain_warmup"
    );
    collect(ctx).await.map_err(stage("采集"))?;
    bridge(ctx).await.map_err(stage("目录桥接"))?;
    sync(ctx).await.map_err(stage("微信双栏同步"))?;
    measure(ctx).await.map_err(stage("健康测量"))?;
    Ok(())
}

/// 兜底检查的预警窗口：最早一条证据的截止进入该窗口时就补跑一整轮。
///
/// 取 15 分钟：不到一个周期（30 分钟）的一半，因此一次漏跑后最迟在到期前 15 分钟
/// 被发现；又明显大于一轮四段的最坏耗时（实测约 40 秒），不会因为「刚跑完就差一点
/// 到期」而反复触发。
const REFRESH_LEAD_MS: u64 = 15 * 60 * 1000;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

fn stage(name: &'static str) -> impl Fn(Error) -> Error {
    move |error| {
        Error::string(&format!(
            "候选证据链在「{name}」环节失败，后续环节不再执行：{error}"
        ))
    }
}
