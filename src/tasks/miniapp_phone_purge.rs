use std::time::Duration;

use loco_rs::prelude::*;

use crate::{platform::users::phone::purge_expired, telemetry::LogDomain};

pub struct MiniappPhonePurge;

#[async_trait]
impl Task for MiniappPhonePurge {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "miniapp_phone_purge".into(),
            detail: "按批清理过期手机号认领与尝试".into(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        crate::tasks::logged!(LogDomain::TASK_MINIAPP_PHONE_PURGE, async {
            if !vars.args().is_empty() {
                return Err(Error::string("此任务不接受参数"));
            }
            let (claims, attempts) =
                tokio::time::timeout(Duration::from_secs(2), purge_expired(&ctx.db))
                    .await
                    .map_err(|_| Error::string("手机号清理结果未确认"))?
                    .map_err(|_| Error::string("无法清理过期手机号认领或尝试"))?;
            crate::log_info!(
                LogDomain::TASK_MINIAPP_PHONE_PURGE,
                claims,
                attempts,
                "miniapp_phone_purged"
            );
            Ok(())
        })
        .await
    }
}
