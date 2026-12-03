use std::time::Duration;

use loco_rs::app::AppContext;
use tokio::time::{Instant, timeout_at};

use super::privacy::Privacy;
use crate::{
    models::{
        miniapp_privacy::{NICKNAME, PrivacyError, Result, Subject},
        miniapp_profile::{Profile, normalize_nickname},
    },
    platform::{
        auth::{Authenticated, EnabledApp},
        content_safety::text::{TextReviewers, TextScene, TextVerdict},
    },
    telemetry::LogDomain,
};

/// 修改昵称时，从前置检查起计时到审核返回的可写回窗口。
///
/// 审核这一步是「取回稳定凭证 + 一次判定」，凭证单次上限 2 秒；窗口取 3.5 秒，
/// 覆盖「凭证刷新逼近 2 秒上限 + 一次判定」的极端组合，而不只是实测暖路径。
/// 仍在请求超时（5 秒）之内。
const REVIEW_WINDOW: Duration = Duration::from_millis(3_500);

pub(crate) async fn read(ctx: &AppContext, actor: &Authenticated) -> Result<Profile> {
    let subject = Subject::for_read(&ctx.db, actor).await?;
    let mut profile = Profile::read(&subject).await?;
    super::avatar::project(ctx, actor.app_id(), &subject, &mut profile, false).await?;
    subject.commit().await?;
    Ok(profile)
}

pub(crate) async fn patch(
    ctx: &AppContext,
    app: &EnabledApp,
    actor: &Authenticated,
    privacy: &Privacy,
    expected: i64,
    nickname: Option<&str>,
) -> Result<Profile> {
    let canonical = nickname.map(normalize_nickname).transpose()?;
    let Some(canonical) = canonical else {
        let subject = Subject::for_write(&ctx.db, actor).await?;
        Profile::check(&subject, expected, None).await?;
        let mut profile = Profile::write(&subject, expected, None).await?;
        super::avatar::project(ctx, actor.app_id(), &subject, &mut profile, false).await?;
        subject.commit().await?;
        return Ok(profile);
    };
    let subject = Subject::for_read(&ctx.db, actor).await?;
    let notice = privacy.notice(&subject.db, actor.app_id()).await?;
    if !notice.allows(NICKNAME) {
        return Err(PrivacyError::NotFound);
    }
    // 从前置检查起计时；任何等待锁或上游返回都不能扩展可写回窗口。
    let deadline = Instant::now() + REVIEW_WINDOW;
    let guard = Profile::check(&subject, expected, Some(&notice.version)).await?;
    subject.commit().await?;

    let reviewer = TextReviewers::get(ctx).ok_or(PrivacyError::Unavailable)?;
    if Instant::now() >= deadline {
        return Err(PrivacyError::Unavailable);
    }
    match timeout_at(
        deadline,
        reviewer.check(
            &ctx.db,
            app,
            actor,
            TextScene::Profile,
            &canonical,
            deadline,
        ),
    )
    .await
    {
        Ok(TextVerdict::Pass) => (),
        Ok(TextVerdict::Rejected) => {
            crate::log_info!(
                LogDomain::PLATFORM,
                scene = "profile",
                verdict = "rejected",
                "text_review_decided"
            );
            return Err(PrivacyError::Rejected);
        }
        // 审不可用即拒绝写入：昵称会公开展示，宁可让用户重试也不能放过未审内容。
        Ok(TextVerdict::Unavailable) | Err(_) => {
            crate::log_warn!(
                LogDomain::PLATFORM,
                scene = "profile",
                verdict = "unavailable",
                "text_review_failed_closed"
            );
            return Err(PrivacyError::Unavailable);
        }
    }

    let subject = Subject::for_write(&ctx.db, actor).await?;
    let current = match privacy.notice(&subject.db, actor.app_id()).await {
        Err(PrivacyError::NotFound) => return Err(PrivacyError::Conflict),
        result => result?,
    };
    if current.version != notice.version
        || Profile::check(&subject, expected, Some(&current.version)).await? != guard
    {
        return Err(PrivacyError::Conflict);
    }
    if Instant::now() >= deadline {
        return Err(PrivacyError::Conflict);
    }
    let mut profile = Profile::write(&subject, expected, Some(canonical)).await?;
    super::avatar::project(ctx, actor.app_id(), &subject, &mut profile, false).await?;
    subject.commit().await?;
    Ok(profile)
}
