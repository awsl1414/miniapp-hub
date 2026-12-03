//! 社区配图待审版的推进作业。
//!
//! 微信图片审核回调只落持久收件，不推进帖子状态。本作业遍历已启用精准测速的应用，
//! 按当版每条尝试的持久结果决定收敛公开或整版失败；没有待审版时不做任何写入，也不外呼。
//!
//! 调度条目默认 `run_on_start: false`：只有显式启动调度进程或手动触发时才运行。

use loco_rs::prelude::*;

use crate::{
    miniapps::precision_speed::community::workflow::driver::{self, Outcome},
    platform::{
        applications::Product, auth::Sessions, runtime::PlatformRuntime,
        settings::PlatformSettings, storage::PrivateFiles,
    },
    telemetry::LogDomain,
};

/// 单轮单应用最多推进的待审版数量：失败或等待的版不占配额，下一轮继续。
const BATCH: u32 = 32;

pub struct AdvanceCommunityMedia;

#[async_trait]
impl Task for AdvanceCommunityMedia {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "advance_community_media".to_owned(),
            detail: "按图片审核的持久结果收敛社区配图待审版，或整版失败".to_owned(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &task::Vars) -> Result<()> {
        crate::tasks::logged!(LogDomain::TASK_ADVANCE_COMMUNITY_MEDIA, async {
            if !vars.args().is_empty() {
                return Err(Error::string("此任务不接受参数"));
            }
            // 独立调度进程不经过 HTTP 启动钩子，自己完成平台登记。
            if PlatformRuntime::get(ctx).is_none() {
                PlatformRuntime::assemble(ctx).await?;
            }
            let runtime =
                PlatformRuntime::get(ctx).ok_or_else(|| Error::string("平台运行时不可用"))?;
            let files = PrivateFiles::get(ctx).ok_or_else(|| Error::string("私有文件未启用"))?;
            let sessions = Sessions::get(ctx).ok_or_else(|| Error::string("会话运行时不可用"))?;
            let bindings = PlatformSettings::parse(&ctx.config)?
                .bindings
                .into_iter()
                .filter(|binding| {
                    runtime.products.product_for(binding.id()) == Some(Product::PrecisionSpeed)
                })
                .collect::<Vec<_>>();
            let mut total = Outcome::default();
            for binding in &bindings {
                let Some(app) = sessions.resolve(binding.key()) else {
                    continue;
                };
                let outcome = driver::advance(&ctx.db, &files, app, BATCH)
                    .await
                    .map_err(|_| Error::string("配图待审推进未完成，下一轮从库中状态重试"))?;
                total.converged += outcome.converged;
                total.failed += outcome.failed;
                total.waiting += outcome.waiting;
                total.skipped += outcome.skipped;
            }
            crate::log_info!(
                LogDomain::TASK_ADVANCE_COMMUNITY_MEDIA,
                converged = total.converged,
                failed = total.failed,
                waiting = total.waiting,
                skipped = total.skipped,
                "community_media_advanced"
            );
            Ok(())
        })
        .await
    }
}
