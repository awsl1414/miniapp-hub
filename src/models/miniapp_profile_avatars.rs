use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, FromQueryResult, prelude::Uuid,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::miniapp_privacy::{AVATAR, PrivacyError, PrivacyNotice, Result, Subject, sql};
use crate::platform::{
    applications::AppId,
    content_safety::media::{ImageBinding, revoke_in},
    storage::{
        FileError, FileReference, PrivateFiles, Purpose, SealedFile, Slot, images::InputFormat,
    },
};

#[derive(Deserialize, Serialize, ToSchema)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Avatar {
    None,
    Pending {
        candidate: Candidate,
    },
    Active {
        #[serde(rename = "readPath")]
        read_path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schema(value_type = Candidate)]
        candidate: Option<Candidate>,
    },
}

#[derive(Deserialize, Serialize, ToSchema)]
pub(crate) struct Candidate {
    pub review: Review,
}

#[derive(Clone, Copy, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Review {
    Pending,
    Unknown,
    Rejected,
    Unavailable,
}

#[derive(FromQueryResult)]
pub(crate) struct AvatarRow {
    pub id: Uuid,
    pub notice_version: String,
    pub grant_event: i64,
    capability_epoch: i64,
    pub session_live: bool,
    pub due: bool,
    pub session_id: i64,
    input_format: i16,
    generation: Option<Uuid>,
    digest: Option<Vec<u8>>,
    pub receipt: Option<serde_json::Value>,
    pub state: String,
}

impl From<FileError> for PrivacyError {
    fn from(error: FileError) -> Self {
        match error {
            FileError::Missing => Self::NotFound,
            FileError::Conflict => Self::Conflict,
            FileError::Image(_) => Self::InvalidInput,
            _ => Self::Unavailable,
        }
    }
}

pub(crate) async fn enable_in(tx: &DatabaseTransaction, app: AppId, enabled: bool) -> Result<()> {
    tx.execute_raw(sql("UPDATE miniapp_applications SET profile_avatar_enabled=$2, profile_avatar_epoch=profile_avatar_epoch+1 WHERE id=$1 AND profile_avatar_enabled<>$2", [app.as_uuid().into(),enabled.into()])).await?;
    Ok(())
}

pub(crate) async fn enabled(db: &impl ConnectionTrait, app: AppId) -> Result<bool> {
    let row = db
        .query_one_raw(sql(
            "SELECT profile_avatar_enabled FROM miniapp_applications WHERE id=$1",
            [app.as_uuid().into()],
        ))
        .await?
        .ok_or(PrivacyError::NotFound)?;
    Ok(row.try_get("", "profile_avatar_enabled")?)
}

pub(crate) async fn grant(subject: &Subject, app: AppId) -> Result<Option<Grant>> {
    if !enabled(&subject.db, app).await? {
        return Ok(None);
    }
    let Some(notice) = PrivacyNotice::current(&subject.db, app)
        .await?
        .filter(|n| n.allows(AVATAR))
    else {
        return Ok(None);
    };
    let (app_id, _) = subject.binding_ids();
    let Some(event) = subject.grant_event(&notice.version, AVATAR).await? else {
        return Ok(None);
    };
    let row = subject
        .db
        .query_one_raw(sql(
            "SELECT profile_avatar_epoch FROM miniapp_applications WHERE id=$1",
            [app_id.into()],
        ))
        .await?
        .ok_or(PrivacyError::Storage)?;
    Ok(Some(Grant {
        version: notice.version,
        event,
        epoch: row.try_get("", "profile_avatar_epoch")?,
    }))
}

pub(crate) struct Grant {
    version: String,
    event: i64,
    epoch: i64,
}

pub(crate) fn slot(app: AppId, user: Uuid, id: Uuid) -> Slot {
    Slot {
        app,
        subject: user,
        id,
        purpose: Purpose::Avatar,
    }
}

pub(crate) async fn reserve(
    subject: &Subject,
    id: Uuid,
    session: i64,
    grant: Grant,
    format: InputFormat,
) -> Result<()> {
    subject.db.execute_raw(subject.statement("INSERT INTO miniapp_profile_avatars(id,app_id,user_id,session_id,notice_version,grant_event,input_format,capability_epoch)
        VALUES($3,$1,$2,$4,$5,$6,$7,$8)", [id.into(), session.into(), grant.version.into(), grant.event.into(), (format as i16).into(), grant.epoch.into()])).await?;
    Ok(())
}

pub(crate) async fn rows(subject: &Subject) -> Result<Vec<AvatarRow>> {
    subject.db.query_all_raw(subject.statement("SELECT a.*, a.next_check_at<=clock_timestamp() AS due, EXISTS (SELECT 1 FROM miniapp_sessions s WHERE s.id=a.session_id AND (s.app_id,s.user_id)=(a.app_id,a.user_id) AND s.revoked_at IS NULL AND s.expires_at>clock_timestamp()) AS session_live
        FROM miniapp_profile_avatars a WHERE a.app_id=$1 AND a.user_id=$2 ORDER BY a.state='active'", [])).await?.iter()
        .map(|row| AvatarRow::from_query_result(row, "").map_err(Into::into)).collect()
}

impl AvatarRow {
    pub fn authorized(&self, grant: Option<&Grant>) -> bool {
        grant.is_some_and(|g| {
            self.notice_version == g.version
                && self.grant_event == g.event
                && self.capability_epoch == g.epoch
        })
    }

    pub fn format(&self) -> Result<InputFormat> {
        match self.input_format {
            1 => Ok(InputFormat::Jpeg),
            2 => Ok(InputFormat::Png),
            3 => Ok(InputFormat::Webp),
            _ => Err(PrivacyError::Storage),
        }
    }

    pub fn review(&self) -> Option<Review> {
        match self.state.as_str() {
            "pending" => Some(Review::Pending),
            "rejected" => Some(Review::Rejected),
            "unavailable" => Some(Review::Unavailable),
            "unknown" => Some(Review::Unknown),
            _ => None,
        }
    }

    pub fn reference(&self, app: AppId, user: Uuid) -> Result<FileReference> {
        Ok(FileReference {
            id: self.id,
            file: SealedFile {
                slot: slot(app, user, self.id),
                generation: self.generation.ok_or(PrivacyError::Storage)?,
            },
        })
    }

    pub fn binding(&self, app: AppId, user: Uuid) -> Result<ImageBinding> {
        Ok(ImageBinding {
            app,
            subject: user,
            attempt: self.id,
            version: self.id,
            slot: self.id,
            generation: self.generation.ok_or(PrivacyError::Storage)?,
            purpose: Purpose::Avatar,
            digest: self
                .digest
                .as_deref()
                .and_then(|v| v.try_into().ok())
                .ok_or(PrivacyError::Storage)?,
        })
    }

    pub async fn staged(
        &self,
        subject: &Subject,
        binding: ImageBinding,
        receipt: serde_json::Value,
    ) -> Result<()> {
        subject.db.execute_raw(subject.statement("UPDATE miniapp_profile_avatars SET state='pending',generation=$4,digest=$5,receipt=$6,next_check_at=clock_timestamp()
            WHERE app_id=$1 AND user_id=$2 AND id=$3", [self.id.into(),binding.generation.into(),binding.digest.to_vec().into(),receipt.into()])).await?;
        Ok(())
    }

    pub async fn set_state(
        &self,
        subject: &Subject,
        state: &str,
        after_seconds: i32,
    ) -> Result<()> {
        subject.db.execute_raw(subject.statement("UPDATE miniapp_profile_avatars SET state=$4,next_check_at=clock_timestamp()+make_interval(secs => $5::int)
            WHERE app_id=$1 AND user_id=$2 AND id=$3", [self.id.into(),state.into(),after_seconds.into()])).await?;
        Ok(())
    }

    pub async fn remove(&self, subject: &Subject, app: AppId) -> Result<()> {
        let (_, user) = subject.binding_ids();
        if self.state == "active" {
            PrivateFiles::release_reference_in(&subject.db, self.reference(app, user)?).await?;
        } else {
            self.release_candidate(subject, app).await?;
        }
        subject
            .db
            .execute_raw(subject.statement(
                "DELETE FROM miniapp_profile_avatars WHERE app_id=$1 AND user_id=$2 AND id=$3",
                [self.id.into()],
            ))
            .await?;
        Ok(())
    }

    pub async fn release_candidate(&self, subject: &Subject, app: AppId) -> Result<()> {
        let (_, user) = subject.binding_ids();
        if self.state == "pending" {
            revoke_in(&subject.db, self.binding(app, user)?)
                .await
                .map_err(|_| PrivacyError::Unavailable)?;
        }
        PrivateFiles::cancel_unbound_in(&subject.db, slot(app, user, self.id)).await?;
        Ok(())
    }
}

#[derive(FromQueryResult)]
pub(crate) struct Due {
    pub app_id: Uuid,
    pub user_id: Uuid,
    pub id: Uuid,
}

pub(crate) async fn due(db: &DatabaseConnection) -> Result<Vec<Due>> {
    Ok(Due::find_by_statement(sql("SELECT app_id,user_id,id FROM miniapp_profile_avatars WHERE next_check_at<=clock_timestamp() ORDER BY next_check_at,id LIMIT 32", [])).all(db).await?)
}

pub(crate) async fn lock_due(db: &DatabaseConnection, app: AppId, user: Uuid) -> Result<Subject> {
    Subject::lock_ids(db, app, user, true).await
}
