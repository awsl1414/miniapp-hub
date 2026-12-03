use loco_rs::prelude::*;

use crate::{models::miniapp_privacy::purge_expired_fences, telemetry::LogDomain};

pub struct MiniappPrivacyPurge;

#[async_trait]
impl Task for MiniappPrivacyPurge {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "miniapp_privacy_purge".into(),
            detail: "删除最多 1000 条已过期的小程序资料擦除栅栏".into(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        crate::tasks::logged!(LogDomain::TASK_MINIAPP_PRIVACY_PURGE, async {
            if !vars.args().is_empty() {
                return Err(Error::string("此任务不接受参数"));
            }
            let removed = purge_expired_fences(&ctx.db)
                .await
                .map_err(|_| Error::string("无法清理小程序资料擦除栅栏"))?;
            crate::log_info!(
                LogDomain::TASK_MINIAPP_PRIVACY_PURGE,
                removed,
                "miniapp_privacy_purged"
            );
            Ok(())
        })
        .await
    }
}
