//! 候选证据链：按依赖顺序跑完采集、桥接、双栏与健康测量。
//!
//! 链路顺序是业务约束，不是排程巧合：
//!
//! ```text
//! 采集 web_job → 桥接 catalog_bridge → 微信双栏 domain_sync → 健康 health_measure
//! ```
//!
//! - 桥接只把完整采集批次推进为当前代目录与端点事实；采集没跑完时它记
//!   `bridge_skipped`（`reason=no_complete_batch`）就退出，不写任何发布事实。
//! - 健康测量只测具备当前代端点事实的成员；桥接没推进时它记
//!   `health_measure_skipped`（`reason=catalog`）就退出，不写任何证据。
//! - 健康证据的绑定包含当前代目录与双栏版本，目录或双栏任一先推进都会把它作废。
//!   先测健康再让双栏推进时，每轮双栏都会清掉刚写的证据，候选在这段窗口里恒为 503。
//!
//! Loco 1.3.1 给每个 `run_on_start` 作业各起一个子进程，不等待完成（`scheduler.rs`
//! 的 `spawn_job`）。四个单环节作业现在各自带前置自查：它们随进程启动并发时，没轮到
//! 的环节只记一条跳过事件就退出，不会再写坏证据；上游到位后由本作业按序补齐。因此
//! 启动顺序不再取决于进程调度，而由每段自己的前置断言决定。本作业负责在启动时
//! **按序补齐**缺口：在一个进程内按 采集 → 桥接 → 双栏 → 健康 的顺序调用四段实现，
//! 任一环节失败即停。
//!
//! 前置自查不代替本作业：四个单环节作业并发启动时，采集没落地就没人把批次推进为
//! 目录，双栏与健康会一直跳到下一轮错峰。启动时真正能把整条链一次补齐的只有本作业。
//! 周期刷新仍由四个单环节作业按各自的错峰排程执行；它们单独触发时也走同一份实现。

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
/// 本作业是启动预热与周期性兜底，不是四段作业的替代：它只在「当前证据缺一环或
/// 临近到期」时才真跑，稳态下每次触发只是两条只读查询。判断依据是证据台账里的
/// 齐全度与最早的截止时间，不复制读侧准入判据（准入仍由读视图决定）。
///
/// 与四个单环节作业的分工：它们靠前置自查保证「不该写的不会写」，本作业保证
/// 「该补的按顺序补上」。两者用同一份台账判据（`EvidenceState::missing()`）。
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
