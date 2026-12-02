use sea_orm::prelude::Uuid;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::platform::applications::AppId;

pub(crate) const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// 一版配图的槽位上限：有序清单与预留签发共用同一个数，避免两处各写工 9。
pub(crate) const MAX_IMAGES: usize = 9;

pub(crate) type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Invalid(Issue),
    CursorInvalid,
    NotFound,
    Unauthorized,
    Forbidden,
    /// 通用状态冲突：资源行（帖子、回执、槽位）已变或与当前状态不符。
    /// HTTP 层落成 `409 conflict` + `details.kind:"revision_conflict"`。
    Conflict,
    SubmissionSuperseded,
    ActionUnattributed,
    Expired,
    /// 槽位或上传窗已过；客户端须重新预留，不能用新键「刷新」原槽。
    UploadExpired,
    /// 同键重放时原槽已写入字节但未确认封存：客户端应改走「完成」，不能重发表单。
    NotReplayable,
    /// 图片自身不合格（格式/动画/坏文件/超限解码）；与字段填写错误的 422 分开。
    MediaInvalid,
    /// 字段级非法，逐条带零基序号；批量输入不能用单条 [`Error::Invalid`] 压成一个错。
    Issues(Vec<LocatedIssue>),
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
    ExpectedRevision,
    ExpectedTargetRevision,
    UnpublishedOnly,
    Limit,
    Query,
    Topics,
    /// 有序图片槽位；`CreatePost`/`RevisePost` 的请求体字段。
    ImageIds,
    /// 预留请求的 `images` 数组；预留与替换槽的问题按它回显。
    Images,
    /// 取授权的读者依据：`public`｜`mine`｜`report`。
    View,
    /// 取授权与取字节的变体：`thumb`｜`full`。
    Variant,
    /// 案件依据：其分支只能与 `view:"report"` 成套出现。
    ReportId,
    /// 测速记录附件；能力未交付前只用于回显拒绝。
    ScoreReport,
    /// 请求头 `Idempotency-Key`；字段名用头的字面名，客户端能直接定位到它。
    #[serde(rename = "Idempotency-Key")]
    IdempotencyKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    Invalid,
    /// 平台尚未实现该能力，与用户输入错误区分开，客户端据此不把缺口说成填写问题。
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
pub(crate) struct LocatedIssue {
    pub(crate) field: Field,
    pub(crate) reason: Reason,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, minimum = 0, maximum = 9)]
    pub(crate) index: Option<usize>,
}

impl From<Issue> for LocatedIssue {
    fn from(issue: Issue) -> Self {
        Self {
            field: issue.field,
            reason: issue.reason,
            index: None,
        }
    }
}

impl Issue {
    pub(crate) const fn invalid(field: Field) -> Error {
        Error::Invalid(Self {
            field,
            reason: Reason::Invalid,
        })
    }
}

impl LocatedIssue {
    /// 批量输入的可回显拒绝项：`index` 是该批的零基位置。
    pub(crate) const fn at(field: Field, index: usize, reason: Reason) -> Self {
        Self {
            field,
            reason,
            index: Some(index),
        }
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
