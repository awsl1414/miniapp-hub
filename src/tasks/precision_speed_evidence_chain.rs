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
pub(crate) async fn run_chain(ctx: &AppContext) -> Result<()> {
    collect(ctx).await.map_err(stage("采集"))?;
    bridge(ctx).await.map_err(stage("目录桥接"))?;
    sync(ctx).await.map_err(stage("微信双栏同步"))?;
    measure(ctx).await.map_err(stage("健康测量"))?;
    Ok(())
}

fn stage(name: &'static str) -> impl Fn(Error) -> Error {
    move |error| {
        Error::string(&format!(
            "候选证据链在「{name}」环节失败，后续环节不再执行：{error}"
        ))
    }
}
