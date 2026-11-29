use sea_orm::{ConnectionTrait, prelude::Uuid};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

use super::miniapp_privacy::{NICKNAME, PrivacyError, Result, Subject, WriteSubject};

pub(crate) const MAX_REVISION: i64 = 9_007_199_254_740_991;

#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Profile {
    #[schema(minimum = 0, maximum = 9007199254740991_i64)]
    pub revision: i64,
    #[schema(required = true)]
    pub nickname: Option<String>,
    #[schema(schema_with = no_avatar_schema)]
    pub has_avatar: bool,
    pub avatar_status: AvatarStatus,
}

fn no_avatar_schema() -> utoipa::openapi::schema::Object {
    use utoipa::openapi::schema::{ObjectBuilder, Type};
    ObjectBuilder::new()
        .schema_type(Type::Boolean)
        .enum_values(Some([false]))
        .build()
}

#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum AvatarStatus {
    None,
}

#[derive(PartialEq, Eq)]
pub(crate) struct RevisionGuard {
    fence: Option<Uuid>,
    grant: Option<i64>,
}

pub(crate) fn normalize_nickname(text: &str) -> Result<String> {
    let canonical: String = text.trim().nfc().collect();
    if canonical.len() > 1024
        || canonical.contains('\0')
        || !(1..=40).contains(&canonical.graphemes(true).take(41).count())
    {
        return Err(PrivacyError::InvalidInput);
    }
    Ok(canonical)
}

impl Profile {
    pub async fn read(subject: &Subject) -> Result<Self> {
        let row = subject.db.query_one_raw(subject.statement(
            "SELECT revision, nickname FROM miniapp_profiles WHERE app_id = $1 AND user_id = $2", [],
        )).await?;
        let (revision, nickname) = match row {
            Some(row) => (row.try_get("", "revision")?, row.try_get("", "nickname")?),
            None => (0, None),
        };
        Ok(Self {
            revision,
            nickname,
            has_avatar: false,
            avatar_status: AvatarStatus::None,
        })
    }

    pub async fn check(
        subject: &Subject,
        expected: i64,
        notice_version: Option<&str>,
    ) -> Result<RevisionGuard> {
        if !(0..MAX_REVISION).contains(&expected) {
            return Err(PrivacyError::InvalidInput);
        }
        if Self::read(subject).await?.revision != expected {
            return Err(PrivacyError::Conflict);
        }
        let grant = match notice_version {
            Some(version) => Some(
                subject
                    .grant_event(version, NICKNAME)
                    .await?
                    .ok_or(PrivacyError::Conflict)?,
            ),
            None => None,
        };
        Ok(RevisionGuard {
            fence: subject.erase_fence().await?,
            grant,
        })
    }

    pub async fn write(
        subject: &WriteSubject,
        expected: i64,
        nickname: Option<String>,
    ) -> Result<Self> {
        let revision = expected + 1;
        subject.db.execute_raw(subject.statement(
            "INSERT INTO miniapp_profiles (app_id, user_id, revision, nickname) VALUES ($1, $2, $3, $4)
             ON CONFLICT (app_id, user_id) DO UPDATE SET revision = EXCLUDED.revision, nickname = EXCLUDED.nickname",
            [revision.into(), nickname.clone().into()],
        )).await?;
        Ok(Self {
            revision,
            nickname,
            has_avatar: false,
            avatar_status: AvatarStatus::None,
        })
    }
}
