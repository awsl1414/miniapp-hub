use loco_rs::prelude::*;

use crate::{
    models::miniapp_privacy::PrivacyError,
    platform::{runtime::PlatformRuntime, users::avatar},
    telemetry::LogDomain,
};

pub struct ReconcileProfileAvatars;

#[async_trait]
impl Task for ReconcileProfileAvatars {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "reconcile_profile_avatars".into(),
            detail: "收敛一批本人头像审核、替换与释放".into(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        crate::tasks::logged!(LogDomain::TASK_RECONCILE_PROFILE_AVATARS, async {
            if !vars.args().is_empty() {
                return Err(Error::string("头像收敛不接收参数"));
            }
            if PlatformRuntime::get(ctx).is_none() {
                PlatformRuntime::assemble(ctx).await?;
            }
            let checked = avatar::reconcile(ctx).await.map_err(|error| match error {
                PrivacyError::Conflict => Error::string("头像审核或引用已变更，请重新收敛"),
                _ => Error::string("头像收敛未确认，请从持久状态核对"),
            })?;
            crate::log_info!(
                LogDomain::TASK_RECONCILE_PROFILE_AVATARS,
                checked,
                "profile_avatars_reconciled"
            );
            Ok(())
        })
        .await
    }
}
