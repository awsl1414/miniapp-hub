use loco_rs::prelude::*;

use crate::{
    platform::{
        content_safety::media::{MediaReviews, reap_receipts},
        runtime::PlatformRuntime,
    },
    telemetry::LogDomain,
};

pub struct SweepMediaReviews;

#[async_trait]
impl Task for SweepMediaReviews {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "sweep_media_reviews".into(),
            detail: "为已启用应用领取一批图片审核并清理过期收件".into(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        crate::tasks::logged!(LogDomain::TASK_SWEEP_MEDIA_REVIEWS, async {
            if vars.args().len() != 1 {
                return Err(Error::string("图片审核任务要求唯一的 app:应用键 参数"));
            }
            let app = vars.cli_arg("app")?;
            if PlatformRuntime::get(ctx).is_none() {
                PlatformRuntime::assemble(ctx).await?;
            }
            let media = MediaReviews::get(ctx).ok_or_else(|| Error::string("图片审核未启用"))?;
            let claimed = media
                .submit_batch(app)
                .await
                .map_err(|_| Error::string("图片审核批次未完成，请按原尝试核对；不会重发"))?;
            let removed = reap_receipts(&ctx.db, 32)
                .await
                .map_err(|_| Error::string("图片审核收件清理未确认"))?;
            crate::log_info!(
                LogDomain::TASK_SWEEP_MEDIA_REVIEWS,
                app,
                claimed,
                expired_receipts_removed = removed,
                "media_reviews_swept"
            );
            Ok(())
        })
        .await
    }
}
