use std::sync::Arc;

use axum::Json;
use axum::{
    extract::{FromRequest, Request},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::IntoResponse,
};
use loco_rs::prelude::{AppContext, Response};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{json, value::RawValue};

use crate::{
    dtos::common::{ApiError, SafeDetails},
    miniapps::precision_speed::community::{
        Community,
        moderation::text::PostReviewFailure,
        policy::{
            Author, Error, Field, Issue, LocatedIssue, Reason, Result, ReviewFailure, Viewer,
        },
        posts::topic_reads::PublicReadError,
        receipts::Action,
        topics::reads::ReadError,
        workflow::reservation::FileEnv,
        workflow::{Writes, topics::TopicError},
    },
    platform::{
        applications::AppId,
        auth::{AuthError, Authenticated, EnabledApp, Sessions, bearer},
        query::{self, KeyIssue, QueryError, QueryParams},
        storage::PrivateFiles,
    },
};

pub(super) struct Access {
    pub(super) community: Arc<Community>,
    pub(super) viewer: Viewer,
    sessions: Arc<Sessions>,
    key: String,
    session: Option<Authenticated>,
}

impl Access {
    pub(super) async fn resolve(
        ctx: &AppContext,
        app_id: AppId,
        key: &str,
        headers: &HeaderMap,
        required: bool,
    ) -> Result<Self> {
        let sessions = Sessions::get(ctx).ok_or(Error::Storage)?;
        let app = session_app(&sessions, key, app_id)?;
        let community = Community::get(ctx).ok_or(Error::Storage)?;
        let token = if required || headers.contains_key(header::AUTHORIZATION) {
            Some(bearer(headers).ok_or(Error::Unauthorized)?)
        } else {
            None
        };
        let session = if let Some(token) = token {
            Some(
                app.authenticate(&ctx.db, token)
                    .await
                    .map_err(|error| match error {
                        AuthError::Unauthorized => Error::Unauthorized,
                        _ => Error::Storage,
                    })?,
            )
        } else {
            None
        };
        let viewer = Viewer {
            app: app_id,
            user: session.as_ref().map(Authenticated::user_id),
        };
        community.admit(viewer)?;
        Ok(Self {
            community,
            viewer,
            sessions,
            key: key.to_owned(),
            session,
        })
    }

    pub(super) fn author(&self) -> Result<Author> {
        Ok(Author {
            app: self.viewer.app,
            user: self.viewer.user.ok_or(Error::Unauthorized)?,
        })
    }

    /// 图票要按票记下原会话行；`view:"public"` 不把读者会话写进依据。
    pub(super) fn session(&self) -> Option<&Authenticated> {
        self.session.as_ref()
    }

    pub(super) fn writes<'a>(&'a self, ctx: &'a AppContext) -> Result<Writes<'a>> {
        Ok(Writes {
            db: &ctx.db,
            community: &self.community,
            app: session_app(&self.sessions, &self.key, self.viewer.app)?,
            session: self.session.ok_or(Error::Unauthorized)?,
        })
    }

    /// 私有文件端口的借用：调用方须自己持有 `PrivateFiles` 的 `Arc`，使引用在整个写事务内有效。
    pub(super) fn file_env<'a>(
        &'a self,
        ctx: &'a AppContext,
        files: &'a PrivateFiles,
    ) -> FileEnv<'a> {
        FileEnv {
            ctx,
            files,
            sessions: &self.sessions,
            key: &self.key,
        }
    }
}

fn session_app<'a>(sessions: &'a Sessions, key: &str, id: AppId) -> Result<&'a EnabledApp> {
    sessions
        .resolve(key)
        .filter(|app| app.id() == id)
        .ok_or(Error::Storage)
}

pub(super) fn action(headers: &HeaderMap) -> Result<Action> {
    Action::new(
        single_header(headers, "idempotency-key", Field::IdempotencyKey)?,
        single_header(
            headers,
            "x-mutation-started-at-ms",
            Field::MutationStartedAtMs,
        )?,
    )
}

pub(super) fn reject_action(headers: &HeaderMap) -> Result<()> {
    for (name, field) in [
        ("idempotency-key", Field::IdempotencyKey),
        ("x-mutation-started-at-ms", Field::MutationStartedAtMs),
    ] {
        if headers.contains_key(name) {
            return Err(Issue::invalid(field));
        }
    }
    Ok(())
}

fn single_header<'a>(headers: &'a HeaderMap, name: &str, field: Field) -> Result<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values
        .next()
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| Issue::invalid(field))?;
    if values.next().is_some() {
        return Err(Issue::invalid(field));
    }
    Ok(value)
}

/// 严格解析查询参数：未知键与非法值都变成可回显的键问题。
pub(super) fn query<T: QueryParams>(
    parts: &axum::http::request::Parts,
) -> std::result::Result<T, HttpError> {
    T::parse(parts.uri.query().unwrap_or_default()).map_err(HttpError::from)
}

impl From<QueryError> for HttpError {
    fn from(error: QueryError) -> Self {
        match error {
            // 语法或百分号编码损坏不是键问题，仍按 400 区分。
            QueryError::Malformed => Self::Status(StatusCode::BAD_REQUEST),
            QueryError::Issues(issues) => Self::InvalidQuery(issues),
        }
    }
}

pub(super) async fn json_body<T: DeserializeOwned>(
    ctx: &AppContext,
    request: Request,
) -> std::result::Result<T, HttpError> {
    let media = single_header(request.headers(), "content-type", Field::Input)
        .ok()
        .and_then(|value| value.split(';').next())
        .map(str::trim);
    if !media.is_some_and(|value| value.eq_ignore_ascii_case("application/json")) {
        return Err(HttpError::Status(StatusCode::UNSUPPORTED_MEDIA_TYPE));
    }
    let Json(raw) = Json::<Box<RawValue>>::from_request(request, ctx)
        .await
        .map_err(|err| HttpError::Status(err.status()))?;
    if raw.get().starts_with('{')
        && let Ok(value) = serde_json::from_str(raw.get())
    {
        return Ok(value);
    }
    // 类型解析可在遇到坏字符串前因未知字段而停止；只用值解析复核语法，不能从会吞掉重复键的值构造 DTO。
    if let Err(error) = serde_json::from_str::<serde_json::Value>(raw.get()) {
        let exceeds_representation = error.to_string().starts_with("number out of range");
        if !exceeds_representation {
            return Err(HttpError::Status(StatusCode::BAD_REQUEST));
        }
    }
    Err(Issue::invalid(Field::Input).into())
}

pub(super) async fn empty_body(
    ctx: &AppContext,
    request: Request,
) -> std::result::Result<(), HttpError> {
    let bytes = axum::body::Bytes::from_request(request, ctx)
        .await
        .map_err(|err| HttpError::Status(err.status()))?;
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(Issue::invalid(Field::Input).into())
    }
}

pub(crate) enum HttpError {
    Status(StatusCode),
    /// 查询键被拒绝：未知键或已声明键的非法取值，逐条带回显项。
    InvalidQuery(Vec<KeyIssue>),
    /// 请求携带了尚未交付的能力字段（图片、测速附件），逐字段回显 `unsupported`。
    Unsupported(Vec<Issue>),
    Domain(Error),
    Topic(TopicError),
}

impl From<Error> for HttpError {
    fn from(value: Error) -> Self {
        Self::Domain(value)
    }
}

impl From<TopicError> for HttpError {
    fn from(value: TopicError) -> Self {
        Self::Topic(value)
    }
}

impl From<ReadError> for HttpError {
    fn from(value: ReadError) -> Self {
        let error = match value {
            ReadError::Query(_) => Issue::invalid(Field::Query),
            ReadError::Limit => Issue::invalid(Field::Limit),
            ReadError::Position => Error::CursorInvalid,
            ReadError::UnknownTopic => Error::NotFound,
            ReadError::SearchBudget | ReadError::Db(_) => Error::Storage,
        };
        error.into()
    }
}

impl From<PublicReadError> for HttpError {
    fn from(value: PublicReadError) -> Self {
        match value {
            PublicReadError::Post(error) => error.into(),
            PublicReadError::Topics(error) => error.into(),
        }
    }
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        match self {
            Self::Status(status) => status_response(status, None),
            // 422 只说明本次请求不能完成，`not_implemented` 把原因固定在「能力尚未交付」，
            // 不用 `invalid_input`，免得客户端把平台缺口当成用户填写错误。
            Self::Unsupported(issues) => ApiError {
                code: "not_implemented".into(),
                message: "该能力尚未实现".into(),
                details: Some(json!({"issues": issues})),
            }
            .respond(StatusCode::UNPROCESSABLE_ENTITY),
            Self::InvalidQuery(issues) => ApiError {
                code: "invalid_input".into(),
                message: "请求数据无效".into(),
                details: Some(query::details(&issues)),
            }
            .respond(StatusCode::UNPROCESSABLE_ENTITY),
            Self::Domain(error) | Self::Topic(TopicError::Domain(error)) => error_response(error),
            Self::Topic(TopicError::Selection(index)) if index < 5 => ApiError {
                code: "invalid_input".into(), message: "请求数据无效".into(),
                details: Some(json!({"issues":[LocatedIssue { field: Field::Topics, reason: Reason::Invalid, index: Some(index) }]})),
            }.respond(StatusCode::UNPROCESSABLE_ENTITY),
            Self::Topic(TopicError::Selection(_)) => error_response(Issue::invalid(Field::Topics)),
            Self::Topic(TopicError::Review(failure @ PostReviewFailure::Rejected(_))) => ApiError {
                code: "content_rejected".into(), message: "文字未通过审核".into(),
                details: Some(json!({"issues": failure.issues()})),
            }.respond(StatusCode::UNPROCESSABLE_ENTITY),
            Self::Topic(TopicError::Review(failure @ PostReviewFailure::Unavailable(_))) => review_unavailable(failure.issues()),
        }
    }
}

pub(super) fn ok<T: Serialize>(value: T) -> Response {
    Json(value).into_response()
}

/// 审核依赖不可用时，问题清单一律经 `SafeDetails` 交给统一错误信封；
/// 直接写进 `details` 会被中间件当作不可公开内容整段丢弃。
fn review_unavailable(issues: Vec<LocatedIssue>) -> Response {
    let details = SafeDetails(json!({"kind": "review_unavailable", "issues": issues}));
    let mut response = status_response(StatusCode::SERVICE_UNAVAILABLE, Some(details.0.clone()));
    response.extensions_mut().insert(details);
    response
}

fn error_response(error: Error) -> Response {
    let (status, code, message, details) = match error {
        Error::Invalid(issue) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_input",
            "请求数据无效",
            Some(json!({"issues":[issue]})),
        ),
        Error::CursorInvalid => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "cursor_invalid",
            "分页游标无效，请从首屏读取",
            None,
        ),
        Error::Expired => (
            StatusCode::CONFLICT,
            "request_expired",
            "请求已超出动作确认窗口",
            None,
        ),
        // 槽位或上传窗已过：不是「稍后重试」，而是必须重新预留。
        Error::UploadExpired => (
            StatusCode::CONFLICT,
            "upload_expired",
            "上传已过期，请重新预留",
            None,
        ),
        Error::NotReplayable => (
            StatusCode::CONFLICT,
            "conflict",
            "请求与当前资源状态冲突",
            Some(json!({"kind": "reservation_not_replayable"})),
        ),
        Error::MediaInvalid => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "media_invalid",
            "图片未通过校验",
            None,
        ),
        Error::Issues(issues) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_input",
            "请求数据无效",
            Some(json!({"issues": issues})),
        ),
        Error::Review(failure @ ReviewFailure::Rejected(_)) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "content_rejected",
            "文字未通过审核",
            Some(json!({"issues": failure.issues()})),
        ),
        Error::Review(failure @ ReviewFailure::Unavailable(_)) => {
            let details =
                SafeDetails(json!({"kind": "review_unavailable", "issues": failure.issues()}));
            let mut response =
                status_response(StatusCode::SERVICE_UNAVAILABLE, Some(details.0.clone()));
            response.extensions_mut().insert(details);
            return response;
        }
        Error::Unauthorized => {
            return (
                [(header::WWW_AUTHENTICATE, "Bearer")],
                status_response(StatusCode::UNAUTHORIZED, None),
            )
                .into_response();
        }
        Error::NotFound => return status_response(StatusCode::NOT_FOUND, None),
        Error::Conflict => return status_response(StatusCode::CONFLICT, None),
        Error::SubmissionSuperseded => {
            return status_response(
                StatusCode::CONFLICT,
                Some(json!({"kind":"submission_superseded"})),
            );
        }
        Error::ActionUnattributed => {
            return status_response(
                StatusCode::CONFLICT,
                Some(json!({"kind":"action_unattributed"})),
            );
        }
        Error::Forbidden => return status_response(StatusCode::FORBIDDEN, None),
        Error::Storage | Error::RetryTransaction => {
            return status_response(StatusCode::SERVICE_UNAVAILABLE, None);
        }
        Error::RateLimited(seconds) => {
            return (
                [(header::RETRY_AFTER, HeaderValue::from(seconds))],
                status_response(StatusCode::TOO_MANY_REQUESTS, None),
            )
                .into_response();
        }
    };
    ApiError {
        code: code.into(),
        message: message.into(),
        details,
    }
    .respond(status)
}

fn status_response(status: StatusCode, details: Option<serde_json::Value>) -> Response {
    let (code, message) = match status {
        StatusCode::BAD_REQUEST => ("bad_request", "请求格式错误"),
        StatusCode::UNAUTHORIZED => ("unauthorized", "请先登录"),
        StatusCode::FORBIDDEN => ("forbidden", "无权执行此操作"),
        StatusCode::NOT_FOUND => ("not_found", "接口或资源不存在"),
        StatusCode::CONFLICT => ("conflict", "请求与当前资源状态冲突"),
        StatusCode::PAYLOAD_TOO_LARGE => ("payload_too_large", "请求体过大"),
        StatusCode::UNSUPPORTED_MEDIA_TYPE => ("unsupported_media_type", "不支持此请求格式"),
        StatusCode::TOO_MANY_REQUESTS => ("too_many_requests", "请求过于频繁"),
        StatusCode::SERVICE_UNAVAILABLE => ("service_unavailable", "服务暂不可用"),
        _ => ("request_failed", "请求未完成"),
    };
    ApiError {
        code: code.into(),
        message: message.into(),
        details,
    }
    .respond(status)
}
