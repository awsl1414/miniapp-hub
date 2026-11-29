use std::time::Duration;

use loco_rs::prelude::*;

use crate::platform::users::phone::purge_expired;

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
        if !vars.args().is_empty() {
            return Err(Error::string("此任务不接受参数"));
        }
        let (claims, attempts) =
            tokio::time::timeout(Duration::from_secs(2), purge_expired(&ctx.db))
                .await
                .map_err(|_| Error::string("手机号清理结果未确认"))?
                .map_err(|_| Error::string("无法清理过期手机号认领或尝试"))?;
        tracing::info!(claims, attempts, "过期手机号认领与尝试清理完成");
        Ok(())
    }
}
