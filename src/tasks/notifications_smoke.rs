use loco_rs::prelude::*;

use crate::platform::notifications;

pub struct NotificationsSmoke;

#[async_trait]
impl Task for NotificationsSmoke {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "notifications_smoke".to_owned(),
            detail: "向独立样例目标投递固定通知".to_owned(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        if !vars.args().is_empty() {
            return Err(Error::string("此任务不接受参数"));
        }
        notifications::smoke(ctx).await
    }
}
