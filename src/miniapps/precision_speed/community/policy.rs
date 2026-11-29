use sea_orm::prelude::Uuid;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::platform::applications::AppId;

pub(crate) const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

pub(crate) type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Invalid(Issue),
    CursorInvalid,
    NotFound,
    Unauthorized,
    Forbidden,
    Conflict,
    Expired,
    Review(ReviewFailure),
    RateLimited(u64),
    Storage,
    RetryTransaction,
}

impl From<sea_orm::DbErr> for Error {
    fn from(err: sea_orm::DbErr) -> Self {
        use sea_orm::{DbErr, RuntimeErr};
        let sqlstate = match &err {
            DbErr::Exec(RuntimeErr::SqlxError(error))
            | DbErr::Query(RuntimeErr::SqlxError(error)) => {
                error.as_database_error().and_then(|error| error.code())
            }
            _ => None,
        };
        match sqlstate.as_deref() {
            Some("40001" | "40P01") => Self::RetryTransaction,
            _ => Self::Storage,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Input,
    DraftId,
    Category,
    Title,
    Body,
    ImageIds,
    Topics,
    ScoreReport,
    ScoreEvidence,
    ReuseConfirmedAttachment,
    RetryUnchanged,
    ExpectedRevision,
    ExpectedTargetRevision,
    UnpublishedOnly,
    Limit,
    IdempotencyKey,
    MutationStartedAtMs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    Invalid,
    Unsupported,
    Length,
    Rejected,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Issue {
    pub field: Field,
    pub reason: Reason,
}

impl Issue {
    pub(crate) const fn invalid(field: Field) -> Error {
        Error::Invalid(Self {
            field,
            reason: Reason::Invalid,
        })
    }

    pub(crate) const fn unsupported(field: Field) -> Error {
        Error::Invalid(Self {
            field,
            reason: Reason::Unsupported,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReviewFailure {
    Rejected(Vec<Field>),
    Unavailable(Vec<Field>),
}

impl ReviewFailure {
    pub(crate) fn issues(&self) -> Vec<Issue> {
        let (fields, reason) = match self {
            Self::Rejected(fields) => (fields, Reason::Rejected),
            Self::Unavailable(fields) => (fields, Reason::Unavailable),
        };
        fields
            .iter()
            .map(|&field| Issue { field, reason })
            .collect()
    }
}

#[derive(Clone, Copy)]
pub struct Author {
    pub app: AppId,
    pub user: Uuid,
}

#[derive(Clone, Copy)]
pub(crate) struct Viewer {
    pub app: AppId,
    pub user: Option<Uuid>,
}

impl From<Author> for Viewer {
    fn from(author: Author) -> Self {
        Self {
            app: author.app,
            user: Some(author.user),
        }
    }
}

pub(crate) fn decimal(raw: &str, min: i64, max: i64, field: Field) -> Result<i64> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Issue::invalid(field));
    }
    range(
        raw.parse().map_err(|_| Issue::invalid(field))?,
        min,
        max,
        field,
    )
}

pub(crate) fn range(value: i64, min: i64, max: i64, field: Field) -> Result<i64> {
    (min..=max)
        .contains(&value)
        .then_some(value)
        .ok_or_else(|| Issue::invalid(field))
}
