use loco_rs::prelude::*;

use crate::{miniapps::precision_speed::catalog::web_job, telemetry::LogDomain};

/// 由独立调度进程按固定周期调用；HTTP 副本不注册也不触发。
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
        crate::tasks::logged!(LogDomain::TASK_PRECISION_SPEED_WEB_JOB, async {
            if !vars.args().is_empty() {
                return Err(Error::string("此任务不接受参数"));
            }
            let settings = web_job::Settings::parse(&ctx.config)?;
            let report = web_job::run(&ctx.db, &settings).await?;
            // 只有完整批次推进当前目录；失败分类保留上一份有效目录，原因随批次落库。
            crate::log_info!(
                LogDomain::TASK_PRECISION_SPEED_WEB_JOB,
                classification = report.classification.as_str(),
                fault = report.fault.unwrap_or("-"),
                generation = report.generation,
                reported = report.reported,
                accepted = report.accepted,
                duplicates = report.duplicates,
                probed = report.probed,
                handshake_ok = report.handshake_ok,
                "web_job_batch_done"
            );
            if !report.exclusions.is_empty() {
                crate::log_debug!(
                    LogDomain::TASK_PRECISION_SPEED_WEB_JOB,
                    exclusions = ?report.exclusions,
                    "web_job_excluded_nodes"
                );
            }
            Ok(())
        })
        .await
    }
}
