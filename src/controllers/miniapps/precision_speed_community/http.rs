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
            Author, Error, Field, Issue, LocatedIssue, MAX_SAFE_INTEGER, Reason, Result,
            ReviewFailure, Viewer, decimal,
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
    Action::new(single_header(
        headers,
        "idempotency-key",
        Field::IdempotencyKey,
    )?)
}

/// `DELETE` 无正文，版本前置条件走请求头。
pub(super) fn expected_revision(headers: &HeaderMap) -> Result<i64> {
    decimal(
        single_header(headers, "x-expected-revision", Field::ExpectedRevision)?,
        1,
        MAX_SAFE_INTEGER,
        Field::ExpectedRevision,
    )
}

pub(super) fn reject_action(headers: &HeaderMap) -> Result<()> {
    if headers.contains_key("idempotency-key") {
        return Err(Issue::invalid(Field::IdempotencyKey));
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
            // 能力尚未交付必须如实说未实现；`issues` 经 `SafeDetails` 穿过中间件，否则客户端无法定位未交付字段。
            Self::Unsupported(issues) => {
                let details = SafeDetails(json!({"issues": issues}));
                let mut response =
                    status_response(StatusCode::NOT_IMPLEMENTED, Some(details.0.clone()));
                response.extensions_mut().insert(details);
                response
            }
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
            "invalid_input",
            "分页游标无效，请从首屏读取",
            Some(json!({"kind": "cursor_invalid"})),
        ),
        Error::Expired => (
            StatusCode::CONFLICT,
            "conflict",
            "请求已超出动作确认窗口",
            Some(json!({"kind": "request_expired"})),
        ),
        // 槽位或上传窗已过：不是「稍后重试」，而是必须重新预留。
        Error::UploadExpired => (
            StatusCode::CONFLICT,
            "conflict",
            "上传已过期，请重新预留",
            Some(json!({"kind": "upload_expired"})),
        ),
        Error::NotReplayable => (
            StatusCode::CONFLICT,
            "conflict",
            "请求与当前资源状态冲突",
            Some(json!({"kind": "reservation_not_replayable"})),
        ),
        Error::Conflict => (
            StatusCode::CONFLICT,
            "conflict",
            "请求与当前资源状态冲突",
            // 通用状态冲突：资源行（帖子、回执、槽位）已变，客户端应重读后重试。
            Some(json!({"kind": "revision_conflict"})),
        ),
        Error::MediaInvalid => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_input",
            "图片未通过校验",
            Some(json!({"kind": "media_invalid"})),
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
        StatusCode::NOT_IMPLEMENTED => ("not_implemented", "该能力尚未实现"),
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

#[cfg(test)]
mod tests {
    use super::{HttpError, error_response};
    use crate::miniapps::precision_speed::community::policy::{
        Error, Field, Issue, LocatedIssue, Reason, ReviewFailure,
    };
    use axum::{
        body::to_bytes,
        http::StatusCode,
        response::{IntoResponse, Response},
    };
    use serde_json::Value;

    /// 契约 1.4 的 409 `details.kind` 闭集。
    const CONFLICT_KINDS: [&str; 8] = [
        "idempotency_conflict",
        "revision_conflict",
        "claim_conflict",
        "submission_superseded",
        "action_unattributed",
        "reservation_not_replayable",
        "request_expired",
        "upload_expired",
    ];
    /// 契约 1.4 的 422 `details.kind` 闭集。
    const INVALID_KINDS: [&str; 3] = ["result_ineligible", "cursor_invalid", "media_invalid"];

    /// 穷尽 match：新增 `Error` 变体而不登记到 [`every_error`] 时，这里编译失败。
    fn tag(error: &Error) -> usize {
        match error {
            Error::Invalid(_) => 0,
            Error::CursorInvalid => 1,
            Error::NotFound => 2,
            Error::Unauthorized => 3,
            Error::Forbidden => 4,
            Error::Conflict => 5,
            Error::SubmissionSuperseded => 6,
            Error::ActionUnattributed => 7,
            Error::Expired => 8,
            Error::UploadExpired => 9,
            Error::NotReplayable => 10,
            Error::MediaInvalid => 11,
            Error::Issues(_) => 12,
            Error::Review(ReviewFailure::Rejected(_)) => 13,
            Error::Review(ReviewFailure::Unavailable(_)) => 14,
            Error::RateLimited(_) => 15,
            Error::Storage => 16,
            Error::RetryTransaction => 17,
        }
    }

    fn every_error() -> [Error; 18] {
        [
            Error::Invalid(Issue {
                field: Field::Input,
                reason: Reason::Invalid,
            }),
            Error::CursorInvalid,
            Error::NotFound,
            Error::Unauthorized,
            Error::Forbidden,
            Error::Conflict,
            Error::SubmissionSuperseded,
            Error::ActionUnattributed,
            Error::Expired,
            Error::UploadExpired,
            Error::NotReplayable,
            Error::MediaInvalid,
            Error::Issues(vec![LocatedIssue::at(Field::ImageIds, 1, Reason::Length)]),
            Error::Review(ReviewFailure::Rejected(vec![Field::Title])),
            Error::Review(ReviewFailure::Unavailable(vec![Field::Title])),
            Error::RateLimited(30),
            Error::Storage,
            Error::RetryTransaction,
        ]
    }

    async fn body(response: Response) -> Value {
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    /// 逐变体校契约 1.4：状态、顶层 `code`，以及 409/422 的 `details` 不得为裸 null。
    #[tokio::test]
    async fn every_domain_error_variant_matches_the_contract_envelope() {
        for (index, error) in every_error().into_iter().enumerate() {
            assert_eq!(tag(&error), index, "每个 Error 变体恰好登记一次");
            let response = error_response(error);
            let status = response.status();
            let body = body(response).await;
            let code = body["code"].as_str().unwrap();
            let details = &body["details"];
            match status {
                StatusCode::CONFLICT => {
                    assert_eq!(code, "conflict");
                    // 409 必须带 kind 且在闭集内：漏一个 kind 就失败。
                    let kind = details["kind"]
                        .as_str()
                        .unwrap_or_else(|| panic!("409 必须带 details.kind，实际 {details}"));
                    assert!(CONFLICT_KINDS.contains(&kind), "闭集外的 409 kind: {kind}");
                }
                StatusCode::UNPROCESSABLE_ENTITY => {
                    assert!(!details.is_null(), "422 的 details 不得为裸 null");
                    assert!(
                        code == "invalid_input" || code == "content_rejected",
                        "422 只允许 invalid_input 或 content_rejected，实际 {code}"
                    );
                    match details["kind"].as_str() {
                        Some(kind) => {
                            assert!(INVALID_KINDS.contains(&kind), "闭集外的 422 kind: {kind}")
                        }
                        None => assert!(
                            details["issues"]
                                .as_array()
                                .is_some_and(|issues| !issues.is_empty()),
                            "422 没有 kind 时必须回显 issues，实际 {details}"
                        ),
                    }
                }
                StatusCode::SERVICE_UNAVAILABLE => {
                    assert_eq!(code, "service_unavailable");
                    // 审核不可用是 503 唯一的 kind；依赖不可用不带 kind。
                    if let Some(kind) = details["kind"].as_str() {
                        assert_eq!(kind, "review_unavailable");
                    }
                }
                StatusCode::UNAUTHORIZED => assert_eq!(code, "unauthorized"),
                StatusCode::FORBIDDEN => assert_eq!(code, "forbidden"),
                StatusCode::NOT_FOUND => assert_eq!(code, "not_found"),
                StatusCode::TOO_MANY_REQUESTS => assert_eq!(code, "too_many_requests"),
                other => panic!("未登记的状态码: {other}"),
            }
        }
    }

    /// 能力未交付是 501 而不是 422：`issues[]` 必须穿过中间件回给客户端。
    #[tokio::test]
    async fn unsupported_capability_is_not_implemented_with_issues() {
        let response = HttpError::Unsupported(vec![Issue {
            field: Field::ScoreReport,
            reason: Reason::Unsupported,
        }])
        .into_response();
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
        let body = body(response).await;
        assert_eq!(body["code"], "not_implemented");
        assert_eq!(
            body["details"],
            serde_json::json!({"issues": [{"field": "scoreReport", "reason": "unsupported"}]})
        );
    }

    #[tokio::test]
    async fn cursor_failure_is_invalid_input_with_kind() {
        let response = HttpError::Domain(Error::CursorInvalid).into_response();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body = body(response).await;
        assert_eq!(body["code"], "invalid_input");
        assert_eq!(
            body["details"],
            serde_json::json!({"kind": "cursor_invalid"})
        );
    }
}
