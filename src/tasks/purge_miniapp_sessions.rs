use loco_rs::prelude::*;

use crate::{models::miniapp_sessions::Model as Session, telemetry::LogDomain};

pub struct PurgeMiniappSessions;

#[async_trait]
impl Task for PurgeMiniappSessions {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "purge_miniapp_sessions".to_owned(),
            detail: "删除最多 1000 条已撤销或过期的小程序会话".to_owned(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        crate::tasks::logged!(LogDomain::TASK_PURGE_MINIAPP_SESSIONS, async {
            if !vars.args().is_empty() {
                return Err(Error::string("此任务不接受参数"));
            }
            let removed = Session::purge_inactive(&ctx.db, 1000).await?;
            crate::log_info!(
                LogDomain::TASK_PURGE_MINIAPP_SESSIONS,
                removed,
                "miniapp_sessions_purged"
            );
            Ok(())
        })
        .await
    }
}
