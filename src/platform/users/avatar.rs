use axum::{
    http::{HeaderMap, header},
    response::Response,
};
use loco_rs::app::AppContext;
use sea_orm::{ConnectionTrait, prelude::Uuid};

use crate::{
    dtos::profile_privacy::{AvatarCompletion, ReserveAvatar},
    integrations::wechat::media_safety::MediaScene,
    models::{
        miniapp_media_reviews::{AvatarDecision, avatar_decision},
        miniapp_privacy::{PrivacyError, Result, Subject},
        miniapp_private_files::CLOCK_MS,
        miniapp_profile::{MAX_REVISION, Profile},
        miniapp_profile_avatars::{self as store, Avatar, AvatarRow, Candidate},
    },
    platform::{
        applications::AppId,
        auth::{AuthError, Authenticated, SessionReference, Sessions},
        content_safety::media::{MediaReviews, confirm_publish_in},
        storage::{FileError, FileReference, PrivateFiles, SealedFile, UploadForm},
    },
    telemetry::LogDomain,
};

use super::privacy::Privacy;

async fn access(ctx: &AppContext, subject: &Subject, app: AppId) -> Result<store::Grant> {
    let privacy = Privacy::get(ctx, app)?;
    privacy.notice(&subject.db, app).await?;
    if !privacy.permits_avatar(app) {
        return Err(PrivacyError::NotFound);
    }
    if !store::enabled(&subject.db, app).await?
        || PrivateFiles::get(ctx).is_none()
        || MediaReviews::get(ctx).is_none()
    {
        return Err(PrivacyError::NotFound);
    }
    store::grant(subject, app)
        .await?
        .ok_or(PrivacyError::Conflict)
}

pub(crate) async fn project(
    ctx: &AppContext,
    app: AppId,
    subject: &Subject,
    profile: &mut Profile,
    copy: bool,
) -> Result<()> {
    let privacy = Privacy::get(ctx, app)?;
    if !privacy.permits_avatar(app)
        || !store::enabled(&subject.db, app).await?
        || PrivateFiles::get(ctx).is_none()
    {
        return Ok(());
    }
    match privacy.notice(&subject.db, app).await {
        Err(PrivacyError::NotFound) => return Ok(()),
        result => {
            result?;
        }
    }
    let sessions = Sessions::get(ctx).ok_or(PrivacyError::NotFound)?;
    let app_key = sessions.key_for_id(app).ok_or(PrivacyError::NotFound)?;
    profile.avatar = projection(app_key, subject, app, copy).await?;
    Ok(())
}

async fn projection(
    key: &str,
    subject: &Subject,
    app: AppId,
    copy: bool,
) -> Result<Option<Avatar>> {
    let mut active = false;
    let mut candidate = None;
    let grant = store::grant(subject, app).await?;
    for row in store::rows(subject)
        .await?
        .iter()
        .filter(|r| r.authorized(grant.as_ref()))
    {
        if row.state == "active" {
            active = true;
        } else if !copy && row.session_live {
            candidate = row.review().map(|review| Candidate { review });
        }
    }
    Ok(if active {
        Some(Avatar::Active {
            // 与 `platform-avatar` 分组的读取路径同源：平台能力都在 `/platform` 下。
            read_path: format!("/api/v1/apps/{key}/platform/avatar"),
            candidate,
        })
    } else if let Some(candidate) = candidate {
        Some(Avatar::Pending { candidate })
    } else if copy {
        None
    } else {
        Some(Avatar::None)
    })
}

pub(crate) async fn reserve(
    ctx: &AppContext,
    key: &str,
    actor: &Authenticated,
    input: ReserveAvatar,
) -> Result<UploadForm> {
    let files = PrivateFiles::get(ctx).ok_or(PrivacyError::NotFound)?;
    let subject = Subject::for_write(&ctx.db, actor).await?;
    let app = actor.app_id();
    let grant = access(ctx, &subject, app).await?;
    if !(0..=MAX_REVISION).contains(&input.expected_revision) || input.size_bytes < 1 {
        return Err(PrivacyError::InvalidInput);
    }
    if input.expected_revision != Profile::read(&subject).await?.revision {
        return Err(PrivacyError::Conflict);
    }
    let id = Uuid::new_v4();
    let session = actor.session_reference(&subject.db).await?.row_id();
    for row in store::rows(&subject)
        .await?
        .iter()
        .filter(|r| r.state != "active")
    {
        row.remove(&subject, app).await?;
    }
    store::reserve(&subject, id, session, grant, input.mime).await?;
    let slot = store::slot(app, actor.user_id(), id);
    let form = files
        .issue_in(&subject.db, key, slot, session, input.size_bytes)
        .await?;
    subject.commit().await?;
    Ok(form)
}

async fn completion_row(
    ctx: &AppContext,
    actor: &Authenticated,
    subject: &Subject,
    id: Uuid,
) -> Result<AvatarRow> {
    let row = store::rows(subject)
        .await?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or(PrivacyError::NotFound)?;
    if actor.session_reference(&subject.db).await?.row_id() != row.session_id {
        return Err(PrivacyError::NotFound);
    }
    let grant = access(ctx, subject, actor.app_id()).await?;
    if !row.authorized(Some(&grant)) {
        return Err(PrivacyError::Conflict);
    }
    Ok(row)
}

pub(crate) async fn complete(
    ctx: &AppContext,
    actor: &Authenticated,
    id: Uuid,
) -> Result<AvatarCompletion> {
    let files = PrivateFiles::get(ctx).ok_or(PrivacyError::NotFound)?;
    let media = MediaReviews::get(ctx).ok_or(PrivacyError::NotFound)?;
    let app = actor.app_id();
    let subject = Subject::for_write(&ctx.db, actor).await?;
    let row = completion_row(ctx, actor, &subject, id).await?;
    subject.commit().await?;
    if let Some(receipt) = row.receipt {
        return serde_json::from_value(receipt).map_err(|_| PrivacyError::Storage);
    }

    let slot = store::slot(app, actor.user_id(), id);
    let generation = files
        .complete_as(ctx, actor, slot, Some(row.format()?))
        .await?;
    let subject = Subject::for_write(&ctx.db, actor).await?;
    let row = completion_row(ctx, actor, &subject, id).await?;
    if let Some(receipt) = row.receipt {
        subject.commit().await?;
        return serde_json::from_value(receipt).map_err(|_| PrivacyError::Storage);
    }
    let file = SealedFile { slot, generation };
    let binding = media
        .stage_in(&subject.db, actor, file, id, id, MediaScene::Profile)
        .await
        .map_err(|error| match error {
            crate::platform::content_safety::media::StateError::InvalidBinding => {
                PrivacyError::Conflict
            }
            _ => PrivacyError::Unavailable,
        })?
        .ok_or(PrivacyError::Conflict)?;
    let mut profile = Profile::read(&subject).await?;
    project(ctx, app, &subject, &mut profile, false).await?;
    let candidate = Candidate {
        review: store::Review::Pending,
    };
    let avatar = match profile.avatar {
        Some(Avatar::Active { read_path, .. }) => Avatar::Active {
            read_path,
            candidate: Some(candidate),
        },
        _ => Avatar::Pending { candidate },
    };
    let receipt = AvatarCompletion {
        revision: profile.revision,
        avatar,
    };
    let json = serde_json::to_value(&receipt).map_err(|_| PrivacyError::Storage)?;
    row.staged(&subject, binding, json).await?;
    actor.session_reference(&subject.db).await?;
    subject.commit().await?;
    Ok(receipt)
}

pub(crate) async fn clear_in(subject: &Subject) -> Result<()> {
    let (app, _) = subject.binding_ids();
    let app = AppId::new(app).map_err(|_| PrivacyError::Storage)?;
    for row in store::rows(subject).await? {
        row.remove(subject, app).await?;
    }
    Ok(())
}

pub(crate) async fn delete(ctx: &AppContext, actor: &Authenticated) -> Result<()> {
    let subject = Subject::for_write(&ctx.db, actor).await?;
    if !Privacy::get(ctx, actor.app_id())?.permits_avatar(actor.app_id())
        || !store::enabled(&subject.db, actor.app_id()).await?
    {
        return Err(PrivacyError::NotFound);
    }
    clear_in(&subject).await?;
    subject.commit().await?;
    // 删头像是用户可见的状态转换：随后审核回执到达也不能让它复活。
    crate::log_info!(LogDomain::PLATFORM, "profile_avatar_cleared");
    Ok(())
}

async fn current(ctx: &AppContext, actor: &Authenticated) -> Result<FileReference> {
    let subject = Subject::for_read(&ctx.db, actor).await?;
    let grant = match access(ctx, &subject, actor.app_id()).await {
        Err(PrivacyError::Conflict) => return Err(PrivacyError::NotFound),
        answer => answer?,
    };
    let reference = store::rows(&subject)
        .await?
        .into_iter()
        .find(|r| r.state == "active" && r.authorized(Some(&grant)))
        .ok_or(PrivacyError::NotFound)?
        .reference(actor.app_id(), actor.user_id())?;
    actor.revalidate(&subject.db).await?;
    subject.commit().await?;
    Ok(reference)
}

pub(crate) async fn read(
    ctx: &AppContext,
    actor: &Authenticated,
    headers: &HeaderMap,
) -> std::result::Result<Response, ReadError> {
    let reference = current(ctx, actor).await?;
    let files = PrivateFiles::get(ctx).ok_or(PrivacyError::NotFound)?;
    let _permit = files
        .admit_request(actor.app_id())
        .map_err(PrivacyError::from)?;
    let range = headers.contains_key(header::RANGE);
    let result = files
        .authorized_image(reference, false, headers, |_| async { Ok(()) })
        .await;
    if current(ctx, actor).await?.id != reference.id {
        return Err(PrivacyError::NotFound.into());
    }
    match result {
        Err(FileError::Range) if range => Err(ReadError::Range),
        answer => answer.map_err(|err| PrivacyError::from(err).into()),
    }
}

pub(crate) enum ReadError {
    Range,
    Privacy(PrivacyError),
}
impl From<PrivacyError> for ReadError {
    fn from(value: PrivacyError) -> Self {
        Self::Privacy(value)
    }
}

pub(crate) async fn reconcile(ctx: &AppContext) -> Result<usize> {
    let mut count = 0;
    for key in store::due(&ctx.db).await? {
        let app = AppId::new(key.app_id).map_err(|_| PrivacyError::Storage)?;
        let subject = store::lock_due(&ctx.db, app, key.user_id).await?;
        let rows = store::rows(&subject).await?;
        if let Some(row) = rows.iter().find(|row| row.id == key.id && row.due) {
            let current = rows.iter().find(|row| row.state == "active");
            reconcile_one(ctx, &subject, app, key.user_id, row, current).await?;
            count += 1;
        }
        subject.commit().await?;
    }
    Ok(count)
}

async fn reconcile_one(
    ctx: &AppContext,
    subject: &Subject,
    app: AppId,
    user: Uuid,
    row: &AvatarRow,
    current: Option<&AvatarRow>,
) -> Result<()> {
    if !row.authorized(store::grant(subject, app).await?.as_ref()) {
        return row.remove(subject, app).await;
    }
    if row.state == "active" {
        return row.set_state(subject, "active", 60).await;
    }
    match SessionReference::from_file_binding(row.session_id)
        .lock_for_write(&subject.db, app, user)
        .await
    {
        Err(AuthError::Unauthorized) => return row.remove(subject, app).await,
        result => result?,
    }
    if row.state != "pending" {
        if row.state != "reserved" {
            return row.remove(subject, app).await;
        }
        let live = subject.db.query_one_raw(subject.statement(&format!("SELECT 1 FROM miniapp_private_files WHERE app_id=$1 AND user_id=$2 AND id=$3 AND NOT released AND expires_at>{CLOCK_MS}"), [row.id.into()])).await?.is_some();
        return if live {
            row.set_state(subject, &row.state, 30).await
        } else {
            row.remove(subject, app).await
        };
    }

    let binding = row.binding(app, user)?;
    let reference = row.reference(app, user)?;
    let evidence = PrivateFiles::full_evidence_in(&subject.db, reference.file).await;
    let decision = match evidence {
        Ok((record, _)) if record.sha256() == binding.digest => {
            avatar_decision(&subject.db, binding)
                .await
                .map_err(|_| PrivacyError::Unavailable)?
        }
        Ok(_) | Err(FileError::Missing) => AvatarDecision::Unavailable,
        Err(error) => return Err(error.into()),
    };
    let state = match decision {
        AvatarDecision::Pending => return row.set_state(subject, "pending", 5).await,
        AvatarDecision::Pass => {
            let Ok(privacy) = Privacy::get(ctx, app) else {
                return row.set_state(subject, "pending", 5).await;
            };
            if !privacy.permits_avatar(app) {
                return row.set_state(subject, "pending", 5).await;
            }
            match privacy.notice(&subject.db, app).await {
                Err(PrivacyError::NotFound) => return row.set_state(subject, "pending", 5).await,
                result => {
                    result?;
                }
            }
            let Some(files) = PrivateFiles::get(ctx) else {
                return row.set_state(subject, "pending", 5).await;
            };
            match files.bind_in(&subject.db, reference).await {
                Ok(()) => {
                    SessionReference::from_file_binding(row.session_id)
                        .lock_for_write(&subject.db, app, user)
                        .await?;
                    if !confirm_publish_in(&subject.db, binding)
                        .await
                        .map_err(|_| PrivacyError::Unavailable)?
                    {
                        return Err(PrivacyError::Conflict);
                    }
                    if let Some(previous) = current {
                        previous.remove(subject, app).await?;
                    }
                    return row.set_state(subject, "active", 60).await;
                }
                Err(FileError::Missing) => "unavailable",
                Err(error) => return Err(error.into()),
            }
        }
        AvatarDecision::Unavailable => "unavailable",
        AvatarDecision::Unknown => "unknown",
        AvatarDecision::Rejected => "rejected",
    };
    row.release_candidate(subject, app).await?;
    row.set_state(subject, state, 3600).await
}
