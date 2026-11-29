use loco_rs::prelude::*;

use crate::platform::notifications;

pub struct NotificationsCheck;

#[async_trait]
impl Task for NotificationsCheck {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "notifications_check".to_owned(),
            detail: "检查启用的通知配置，不连接通知服务".to_owned(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        if !vars.args().is_empty() {
            return Err(Error::string("此任务不接受参数"));
        }
        notifications::check(ctx)
    }
}
