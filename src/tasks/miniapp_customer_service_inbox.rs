use loco_rs::prelude::*;

use crate::platform::customer_service::jobs::{self, Action};

pub struct MiniappCustomerServiceInbox;

#[async_trait]
impl Task for MiniappCustomerServiceInbox {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "miniapp_customer_service_inbox".into(),
            detail: "在受信作业范围内查询或清理客服收件".into(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        let action = match vars.args() {
            [action] if action == "read" => Action::Read,
            [action] if action == "clean" => Action::Clean,
            _ => return Err(Error::string("客服收件作业只接受固定动作")),
        };
        jobs::run(ctx, action).await
    }
}
