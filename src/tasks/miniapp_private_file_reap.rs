use loco_rs::prelude::*;

use crate::{
    platform::{settings::PlatformSettings, storage::PrivateFiles},
    telemetry::LogDomain,
};

pub struct MiniappPrivateFileReap;

#[async_trait]
impl Task for MiniappPrivateFileReap {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "miniapp_private_file_reap".into(),
            detail: "运行一批私有文件回收".into(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        crate::tasks::logged!(LogDomain::TASK_MINIAPP_PRIVATE_FILE_REAP, async {
            if !vars.args().is_empty() {
                return Err(Error::string("私有文件回收不接受参数"));
            }
            PlatformSettings::validate_reap(&ctx.config)?;
            let files =
                PrivateFiles::prepare(ctx, true)?.ok_or_else(|| Error::string("私有文件未启用"))?;
            let batch = files
                .reap(8)
                .await
                .map_err(|_| Error::string("私有文件回收不可用"))?;
            let confirmed = batch.removed - batch.needs_recheck;
            if batch.failed != 0 {
                crate::log_warn!(
                    LogDomain::TASK_MINIAPP_PRIVATE_FILE_REAP,
                    confirmed,
                    needs_recheck = batch.needs_recheck,
                    failed = batch.failed,
                    "private_file_reap_incomplete"
                );
                return Err(Error::string("部分私有对象未完成回收"));
            }
            crate::log_info!(
                LogDomain::TASK_MINIAPP_PRIVATE_FILE_REAP,
                confirmed,
                needs_recheck = batch.needs_recheck,
                failed = batch.failed,
                "private_files_reaped"
            );
            Ok(())
        })
        .await
    }
}
