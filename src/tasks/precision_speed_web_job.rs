use loco_rs::prelude::*;

use crate::miniapps::precision_speed::catalog::web_job;

/// 由独立调度进程按固定周期调用；HTTP 副本不注册也不触发。
/// 调度进程启动时的有序预热由 `precision_speed_evidence_chain` 统一调用本作业的实现。
pub struct PrecisionSpeedWebJob;

#[async_trait]
impl Task for PrecisionSpeedWebJob {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "precision_speed_web_job".to_owned(),
            detail: "从 speedtest.cn 网页接口采集测速节点并记录探测证据".to_owned(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        if !vars.args().is_empty() {
            return Err(Error::string("此任务不接受参数"));
        }
        collect(ctx).await
    }
}

pub(crate) async fn collect(ctx: &AppContext) -> Result<()> {
    let settings = web_job::Settings::parse(&ctx.config)?;
    let report = web_job::run(&ctx.db, &settings).await?;
    // 只有完整批次推进当前目录；失败分类保留上一份有效目录，原因随批次落库。
    println!(
        "classification={} fault={} generation={} reported={} accepted={} duplicates={} probed={} handshake_ok={}",
        report.classification.as_str(),
        report.fault.unwrap_or("-"),
        report.generation,
        report.reported,
        report.accepted,
        report.duplicates,
        report.probed,
        report.handshake_ok,
    );
    if !report.exclusions.is_empty() {
        println!("exclusions={:?}", report.exclusions);
    }
    Ok(())
}
