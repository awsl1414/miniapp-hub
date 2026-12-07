//! Precision Speed 成绩与榜单的 HTTP 入口。
//!
//! 路由只在应用显式绑定 `product: precision-speed` 时挂载。成绩写读接受两种凭据：
//! 平台会话 `Authorization: Bearer`，或本域游客凭证 `Authorization: PrecisionGuest`；
//! 公开写入与认领只接受账号会话。这里只解析和转发，业务判断在 `results::production`。

use std::collections::HashSet;

use axum::{
    Json,
    extract::{Path, RawQuery, Request, rejection::PathRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};

use axum::extract::FromRequest;
use loco_rs::prelude::{AppContext, Routes, State, get, post, put};
use sea_orm::{ConnectionTrait, DbBackend, Statement, prelude::Uuid};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::value::RawValue;

use crate::{
    controllers::miniapps::precision_speed::limited,
    dtos::common::{ApiError, RoutePolicy},
    miniapps::precision_speed::results::{
        production::{
            ClaimAppliedView, ClaimPreviewView, ComparisonView, Credential as ResultCredential,
            Deleted, Failure, Guest, GuestCredentialView, LeaderboardPage, OwnResultsPage,
            PrivateResult, PublicationChange, PublicationPreviewView, Receipt, Results, SaveIntent,
            decode_leaderboard_cursor, decode_own_cursor, encode_leaderboard_cursor,
            encode_own_cursor,
        },
        scope::{Scope, Subject},
        summary::Summary,
    },
    platform::{
        applications::{AppId, Product},
        auth::{AuthError, Authenticated, Sessions, bearer},
        runtime::PlatformRuntime,
    },
};

const TAG: &str = "precision-speed-results";
const PREFIX: &str = "/api/v1/apps/{app}/precision-speed";

pub(crate) const RESULTS_PATH: &str = "/api/v1/apps/{app}/precision-speed/me/results";
pub(crate) const GUEST_CREDENTIALS_PATH: &str =
    "/api/v1/apps/{app}/precision-speed/guest-credentials";
pub(crate) const RESULT_PATH: &str = "/api/v1/apps/{app}/precision-speed/me/results/{resultId}";
pub(crate) const PUBLICATION_PREVIEW_PATH: &str =
    "/api/v1/apps/{app}/precision-speed/me/results/{resultId}/publication-preview";
pub(crate) const PUBLICATION_PATH: &str =
    "/api/v1/apps/{app}/precision-speed/me/results/{resultId}/publication";
pub(crate) const CLAIM_PREVIEW_PATH: &str =
    "/api/v1/apps/{app}/precision-speed/me/results/{resultId}/claim-preview";
pub(crate) const CLAIM_PATH: &str =
    "/api/v1/apps/{app}/precision-speed/me/results/{resultId}/claim";
pub(crate) const RECEIPT_PATH: &str =
    "/api/v1/apps/{app}/precision-speed/me/results/receipts/{action}/{key}";
pub(crate) const LEADERBOARD_PATH: &str = "/api/v1/apps/{app}/precision-speed/leaderboard";
/// 比较不创建榜单子资源，因此不挂在 `/leaderboard` 之下。
pub(crate) const COMPARISON_PATH: &str = "/api/v1/apps/{app}/precision-speed/comparisons";

/// 成绩路由统一不缓存，错误归一为公共信封；超时按依赖不可用返回。
const POLICY: RoutePolicy = RoutePolicy {
    no_store: true,
    force_request_id: true,
    timeout_as_unavailable: true,
    normalize_errors: true,
    public_egress: false,
};

pub(crate) const fn results_policy() -> RoutePolicy {
    POLICY
}

pub fn routes() -> Routes {
    Routes::new()
        .prefix(PREFIX)
        .add("/guest-credentials", post(guest_credential))
        .add("/me/results", get(list))
        .add("/me/results/receipts/{action}/{key}", get(receipt))
        .add("/me/results/{resultId}", get(show).delete(remove).put(save))
        .add(
            "/me/results/{resultId}/publication-preview",
            get(publication_preview),
        )
        .add(
            "/me/results/{resultId}/publication",
            put(publish).delete(withdraw),
        )
        .add("/me/results/{resultId}/claim-preview", post(claim_preview))
        .add("/me/results/{resultId}/claim", put(claim))
        .add("/leaderboard", get(leaderboard))
        .add("/comparisons", post(comparison))
}

/// 成绩路由的认证要求；决定是否解析 `Authorization`，以及 401 声明的挑战。
#[derive(Clone, Copy)]
enum Requirement {
    /// 列表、读取、保存、删除、回执：A 或 G 任选其一。
    AccountOrGuest,
    /// 公开预览、发布、撤回、认领：只接受 A。
    Account,
}

impl Requirement {
    fn challenge(self) -> Challenge {
        match self {
            Self::AccountOrGuest => Challenge::Either,
            Self::Account => Challenge::Bearer,
        }
    }
}

/// 401 的挑战头：契约 1.3 要求 A/G 路由同时声明两种方案。
#[derive(Clone, Copy)]
pub(crate) enum Challenge {
    Bearer,
    Either,
}

impl Challenge {
    fn values(self) -> &'static [&'static str] {
        match self {
            Self::Bearer => &["Bearer"],
            Self::Either => &["Bearer", "PrecisionGuest"],
        }
    }
}

/// 已解析的调用方身份；匿名入口不解出任何主体。
enum Principal {
    Anonymous,
    Session(Authenticated),
    Guest(Guest),
}

/// `Authorization` 的两种方案：`Bearer` 是平台会话，`PrecisionGuest` 是本域游客凭证。
enum Presented<'a> {
    Session(&'a str),
    Guest(&'a str),
}

/// 单值 `Authorization` 按 scheme 分支；重复头、逗号折叠和未知 scheme 一律不猜。
fn presented(headers: &HeaderMap) -> Option<Presented<'_>> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let (scheme, token) = values.next()?.to_str().ok()?.split_once(' ')?;
    if values.next().is_some() {
        return None;
    }
    let token = token.trim_start_matches(' ');
    // 两种方案共用同一不透明秘密形状：32 字节 base64url，43 个字符。
    if token.len() != 43
        || !token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return None;
    }
    if scheme.eq_ignore_ascii_case("Bearer") {
        Some(Presented::Session(token))
    } else if scheme.eq_ignore_ascii_case("PrecisionGuest") {
        Some(Presented::Guest(token))
    } else {
        None
    }
}

/// 解析应用绑定与当前凭据；`Requirement` 决定解析哪种方案。
struct Access {
    results: std::sync::Arc<Results>,
    app: AppId,
    principal: Principal,
    challenge: Challenge,
}

/// 应用绑定与成绩网关：两处入口共用的「产品已绑定本应用」判定。
fn binding(ctx: &AppContext, key: &str) -> Result<(std::sync::Arc<Results>, AppId), Failure> {
    let runtime = PlatformRuntime::get(ctx).ok_or(Failure::Unavailable)?;
    let app = runtime
        .products
        .resolve(key, Product::PrecisionSpeed)
        .ok_or(Failure::NotFound)?;
    let results = Results::in_context(ctx).ok_or(Failure::Unavailable)?;
    Ok((results, app))
}

impl Access {
    /// 匿名入口：不读 `Authorization`，带任何认证头都不改变结果，也不回 `401`。
    async fn resolve_anonymous(ctx: &AppContext, key: &str) -> Result<Self, HttpError> {
        let (results, app) = binding(ctx, key).map_err(HttpError::Failure)?;
        Ok(Self {
            results,
            app,
            principal: Principal::Anonymous,
            challenge: Challenge::Bearer,
        })
    }

    async fn resolve(
        ctx: &AppContext,
        key: &str,
        headers: &HeaderMap,
        requirement: Requirement,
    ) -> Result<Self, HttpError> {
        let runtime = PlatformRuntime::get(ctx).ok_or(HttpError::Failure(Failure::Unavailable))?;
        let app = runtime
            .products
            .resolve(key, Product::PrecisionSpeed)
            .ok_or(HttpError::Failure(Failure::NotFound))?;
        let sessions = Sessions::get(ctx).ok_or(HttpError::Failure(Failure::Unavailable))?;
        let enabled = sessions
            .resolve(key)
            .filter(|enabled| enabled.id() == app)
            .ok_or(HttpError::Failure(Failure::Unavailable))?;
        let results = Results::in_context(ctx).ok_or(HttpError::Failure(Failure::Unavailable))?;
        let challenge = requirement.challenge();
        let unauthenticated = || HttpError::Unauthenticated(challenge);
        let principal = match requirement {
            Requirement::Account => {
                let token = bearer(headers).ok_or_else(unauthenticated)?;
                let session = enabled
                    .authenticate(&ctx.db, token)
                    .await
                    .map_err(|error| failure_response(auth_failure(error), challenge))?;
                Principal::Session(session)
            }
            Requirement::AccountOrGuest => match presented(headers).ok_or_else(unauthenticated)? {
                Presented::Session(token) => {
                    let session = enabled
                        .authenticate(&ctx.db, token)
                        .await
                        .map_err(|error| failure_response(auth_failure(error), challenge))?;
                    Principal::Session(session)
                }
                Presented::Guest(token) => {
                    let guest = results
                        .resolve_guest(&ctx.db, app, token)
                        .await
                        .map_err(|failure| failure_response(failure, challenge))?;
                    Principal::Guest(guest)
                }
            },
        };
        Ok(Self {
            results,
            app,
            principal,
            challenge,
        })
    }

    async fn credential(&self, ctx: &AppContext) -> Result<ResultCredential, HttpError> {
        let scope = |subject| Scope {
            deployment: self.results.deployment().id(),
            app: self.app,
            subject,
        };
        let inner = match &self.principal {
            Principal::Session(session) => {
                // 精确会话行来自原 Bearer 摘要的引用；后续公开写入必须绑定同一行。
                let reference = session
                    .session_reference(&ctx.db)
                    .await
                    .map_err(|error| self.error(auth_failure(error)))?;
                let row_id = reference.row_id();
                let expires_at_ms = active_session_expiry_ms(&ctx.db, self.app, row_id)
                    .await
                    .ok_or(HttpError::Unauthenticated(self.challenge))?;
                ResultCredential::new(
                    scope(Subject::Account(session.user_id())),
                    expires_at_ms,
                    false,
                )
                .with_session(row_id)
            }
            // 游客凭证没有会话行：公开写入本就不接受 G，不补签也不借用别的会话。
            Principal::Guest(guest) => ResultCredential::new(
                scope(Subject::Guest(guest.subject)),
                guest.expires_at_ms,
                false,
            ),
            Principal::Anonymous => return Err(HttpError::Unauthenticated(self.challenge)),
        };
        Ok(inner)
    }

    /// 账号凭据；认领类接口的挑战头固定为 `Bearer`，与契约 1.3 的 AG 行一致。
    fn account(&self, challenge: Challenge) -> Result<&Authenticated, HttpError> {
        match &self.principal {
            Principal::Session(session) => Ok(session),
            _ => Err(HttpError::Unauthenticated(challenge)),
        }
    }

    /// 领域失败按本路由的认证要求转成 HTTP 错误：挑战头不能由失败本身推断。
    fn error(&self, failure: Failure) -> HttpError {
        failure_response(failure, self.challenge)
    }
}

fn failure_response(failure: Failure, challenge: Challenge) -> HttpError {
    match failure {
        Failure::Unauthenticated => HttpError::Unauthenticated(challenge),
        other => HttpError::Failure(other),
    }
}

/// 读取精确会话行的到期时刻；行已撤销或过期时返回 `None`。
async fn active_session_expiry_ms(
    db: &impl ConnectionTrait,
    app: AppId,
    session_row: i64,
) -> Option<u64> {
    let row = db
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT floor(extract(epoch FROM expires_at)*1000)::bigint AS expires_ms
             FROM miniapp_sessions
             WHERE id=$1 AND app_id=$2 AND revoked_at IS NULL AND expires_at > clock_timestamp()",
            [session_row.into(), app.as_uuid().into()],
        ))
        .await
        .ok()??;
    let value = row.try_get::<Option<i64>>("", "expires_ms").ok()??;
    u64::try_from(value).ok()
}

fn auth_failure(error: AuthError) -> Failure {
    match error {
        AuthError::Unauthorized => Failure::Unauthenticated,
        _ => Failure::Unavailable,
    }
}

// ---- 请求解析 ----

pub(crate) enum HttpError {
    Failure(Failure),
    /// `401` 的挑战头由路由决定，不能从失败本身推断。
    Unauthenticated(Challenge),
    Status(StatusCode),
    InvalidQuery(Vec<crate::platform::query::KeyIssue>),
    /// 请求体里能定位到具体字段的取值问题；`field` 是契约声明的 camelCase 字段名。
    InvalidBody {
        field: &'static str,
    },
    /// 游标无法解码或不属于本列表：与字段错误分开，靠 `details.kind` 告诉客户端从首屏重读。
    CursorInvalid,
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        match self {
            Self::Status(status) => error_response(Failure::Unavailable, status),
            Self::InvalidQuery(issues) => ApiError {
                code: "invalid_input".into(),
                message: "请求数据无效".into(),
                details: Some(crate::platform::query::details(&issues)),
            }
            .respond(StatusCode::UNPROCESSABLE_ENTITY),
            Self::InvalidBody { field } => ApiError {
                code: "invalid_input".into(),
                message: "请求数据无效".into(),
                details: Some(serde_json::json!({
                    "issues": [{"field": field, "reason": "invalid"}]
                })),
            }
            .respond(StatusCode::UNPROCESSABLE_ENTITY),
            Self::CursorInvalid => ApiError {
                code: "invalid_input".into(),
                message: "分页游标无效，请从首屏读取".into(),
                details: Some(serde_json::json!({"kind": "cursor_invalid"})),
            }
            .respond(StatusCode::UNPROCESSABLE_ENTITY),
            Self::Unauthenticated(challenge) => challenge_response(challenge),
            Self::Failure(failure) => error_response(failure, status_of(failure)),
        }
    }
}

fn status_of(failure: Failure) -> StatusCode {
    match failure {
        Failure::Unauthenticated => StatusCode::UNAUTHORIZED,
        Failure::IdempotencyConflict => StatusCode::CONFLICT,
        Failure::RevisionConflict | Failure::ClaimConflict => StatusCode::CONFLICT,
        Failure::NotFound => StatusCode::NOT_FOUND,
        Failure::Ineligible | Failure::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        Failure::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(failure: Failure, status: StatusCode) -> Response {
    let (code, message, details) = match failure {
        Failure::Unauthenticated => ("unauthorized", "请先登录", None),
        Failure::NotFound => ("not_found", "接口或资源不存在", None),
        Failure::Ineligible => (
            "invalid_input",
            "本轮成绩不具备当前操作资格",
            Some(serde_json::json!({"kind": "result_ineligible"})),
        ),
        Failure::IdempotencyConflict => (
            "conflict",
            "同一动作键对应不同请求",
            Some(serde_json::json!({"kind": "idempotency_conflict"})),
        ),
        Failure::RevisionConflict => (
            "conflict",
            "资源版本已变化，请重新读取",
            Some(serde_json::json!({"kind": "revision_conflict"})),
        ),
        Failure::ClaimConflict => (
            "conflict",
            "该成绩已不属于原游客或被其他账号认领",
            Some(serde_json::json!({"kind": "claim_conflict"})),
        ),
        Failure::InvalidInput => (
            "invalid_input",
            "请求数据无效",
            // 422 的 `details` 不得为裸 null：没有具体字段时回一个整体输入问题。
            Some(serde_json::json!({"issues": [{"field": "input", "reason": "invalid"}]})),
        ),
        Failure::Unavailable => ("service_unavailable", "服务暂不可用", None),
    };
    let mut response = ApiError {
        code: code.into(),
        message: message.into(),
        details,
    }
    .respond(status);
    // 领域已给出精确错误码：标记为公开错误，避免平台中间件把它归一成通用错误。
    response
        .extensions_mut()
        .insert(crate::dtos::common::PublicApiError);
    if status == StatusCode::UNAUTHORIZED {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    response
}

/// `401` 的挑战头按路由声明：A/G 路由同时声明两种方案，只 A 的路由只声明 `Bearer`。
fn challenge_response(challenge: Challenge) -> Response {
    let mut response = error_response(Failure::Unauthenticated, StatusCode::UNAUTHORIZED);
    let headers = response.headers_mut();
    let mut values = challenge.values().iter();
    if let Some(first) = values.next() {
        headers.insert(header::WWW_AUTHENTICATE, HeaderValue::from_static(first));
    }
    for value in values {
        headers.append(header::WWW_AUTHENTICATE, HeaderValue::from_static(value));
    }
    response
}

/// 只接受声明的两个查询键，各至多一次；返回值域外的项交给领域层反驳。
fn list_query(raw: Option<&str>) -> std::result::Result<(usize, Option<String>), HttpError> {
    use crate::platform::query::{Parser, QueryError};
    let mut parser = Parser::new(raw.unwrap_or_default());
    let (mut limit, mut cursor) = (20_usize, None::<String>);
    while let Some(field) = parser.next().map_err(query_failure)? {
        match field.key.as_str() {
            "limit" => {
                if limit != 20 {
                    parser.invalid("limit");
                    continue;
                }
                limit = match field.value.parse::<usize>() {
                    Ok(value @ 1..=50) if field.value == value.to_string() => value,
                    _ => {
                        parser.invalid("limit");
                        continue;
                    }
                };
            }
            "cursor" => {
                if cursor.is_some() {
                    parser.invalid("cursor");
                    continue;
                }
                cursor = Some(field.value);
            }
            other => parser.unknown(other),
        }
    }
    parser.finish((limit, cursor)).map_err(|error| match error {
        QueryError::Malformed => HttpError::Status(StatusCode::BAD_REQUEST),
        QueryError::Issues(issues) => HttpError::InvalidQuery(issues),
    })
}

fn query_failure(error: crate::platform::query::QueryError) -> HttpError {
    match error {
        crate::platform::query::QueryError::Malformed => HttpError::Status(StatusCode::BAD_REQUEST),
        crate::platform::query::QueryError::Issues(issues) => HttpError::InvalidQuery(issues),
    }
}

/// 严格 DTO：语法错误 400，字段问题 422，重复成员拒绝。
async fn json_body<T: DeserializeOwned>(
    ctx: &AppContext,
    request: Request,
) -> Result<T, HttpError> {
    let value = json_value(ctx, request).await?;
    serde_json::from_value(value).map_err(|_| HttpError::Failure(Failure::InvalidInput))
}

/// 只做传输与结构校核，保留原始 `Value` 供调用方自己定位字段。
async fn json_value(ctx: &AppContext, request: Request) -> Result<serde_json::Value, HttpError> {
    let mut content_types = request.headers().get_all(header::CONTENT_TYPE).iter();
    let media = content_types
        .next()
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(str::trim);
    if content_types.next().is_some()
        || !media.is_some_and(|value| value.eq_ignore_ascii_case("application/json"))
    {
        return Err(HttpError::Status(StatusCode::UNSUPPORTED_MEDIA_TYPE));
    }
    let Json(raw) = <Json<Box<RawValue>> as FromRequest<_>>::from_request(request, ctx)
        .await
        .map_err(|error| HttpError::Status(error.status()))?;
    let text = raw.get();
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        // 语法无效：400，而不是把坏报文当成字段问题。
        return Err(HttpError::Status(StatusCode::BAD_REQUEST));
    };
    if duplicate_keys(text) {
        return Err(HttpError::Failure(Failure::InvalidInput));
    }
    Ok(value)
}

/// 保存请求体。契约要求未知 `intent` 回 `details.issues[].field = "intent"`，
/// 而 serde 的枚举错误不说明是哪个成员，所以只在整包解析失败时回查该成员。
async fn save_body(ctx: &AppContext, request: Request) -> Result<SaveBody, HttpError> {
    let value = json_value(ctx, request).await?;
    match serde_json::from_value::<SaveBody>(value.clone()) {
        Ok(body) => Ok(body),
        Err(_) => {
            if value
                .get("intent")
                .is_some_and(|raw| serde_json::from_value::<SaveIntent>(raw.clone()).is_err())
            {
                return Err(HttpError::InvalidBody { field: "intent" });
            }
            Err(HttpError::Failure(Failure::InvalidInput))
        }
    }
}

/// 检测任意层级对象内的重复键；语法已核，只需跟踪对象键集合。
fn duplicate_keys(text: &str) -> bool {
    let scanner = JsonScanner::new(text);
    scanner.duplicates()
}

struct JsonScanner<'a> {
    text: &'a str,
}

impl<'a> JsonScanner<'a> {
    fn new(text: &'a str) -> Self {
        Self { text }
    }

    fn duplicates(&self) -> bool {
        let bytes = self.text.as_bytes();
        let mut index = 0;
        let mut stack: Vec<HashSet<String>> = Vec::new();
        while index < bytes.len() {
            match bytes[index] {
                b'"' => {
                    let Some((value, end)) = self.string(index) else {
                        return false;
                    };
                    index = end;
                    // 只有紧跟 ':' 的字符串才是键。
                    let mut lookahead = index;
                    while lookahead < bytes.len() && bytes[lookahead].is_ascii_whitespace() {
                        lookahead += 1;
                    }
                    if lookahead < bytes.len()
                        && bytes[lookahead] == b':'
                        && let Some(keys) = stack.last_mut()
                        && !keys.insert(value)
                    {
                        return true;
                    }
                }
                b'{' => {
                    stack.push(HashSet::new());
                    index += 1;
                }
                b'}' => {
                    stack.pop();
                    index += 1;
                }
                _ => index += 1,
            }
        }
        false
    }

    /// 解析一个字符串字面量，返回解码后的值与结束位置。
    fn string(&self, start: usize) -> Option<(String, usize)> {
        let bytes = self.text.as_bytes();
        let mut index = start + 1;
        let mut literal_start = index;
        let mut out = String::new();
        while index < bytes.len() {
            match bytes[index] {
                b'"' => {
                    out.push_str(&self.text[literal_start..index]);
                    return Some((out, index + 1));
                }
                b'\\' => {
                    out.push_str(&self.text[literal_start..index]);
                    let escaped = *bytes.get(index + 1)?;
                    match escaped {
                        b'"' | b'\\' | b'/' => out.push(escaped as char),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let end = index.checked_add(6)?;
                            let code = u16::from_str_radix(&self.text[index + 2..end], 16).ok()?;
                            let len;
                            let units = if (0xD800..0xDC00).contains(&code) {
                                let next = end.checked_add(6)?;
                                if self.text.as_bytes().get(end) != Some(&b'\\')
                                    || self.text.as_bytes().get(end + 1) != Some(&b'u')
                                {
                                    return None;
                                }
                                let low =
                                    u16::from_str_radix(&self.text[end + 2..next], 16).ok()?;
                                len = 2;
                                [code, low]
                            } else {
                                len = 1;
                                [code, 0]
                            };
                            out.push_str(
                                &char::decode_utf16(units.into_iter().take(len))
                                    .collect::<std::result::Result<String, _>>()
                                    .ok()?,
                            );
                            index = end + if len == 2 { 6 } else { 0 };
                            literal_start = index;
                            continue;
                        }
                        _ => return None,
                    }
                    index += 2;
                    literal_start = index;
                }
                _ => index += 1,
            }
        }
        None
    }
}

fn single_header<'a>(headers: &'a HeaderMap, name: &'static str) -> Result<&'a str, HttpError> {
    let mut values = headers.get_all(name).iter();
    let value = values
        .next()
        .and_then(|value| value.to_str().ok())
        .ok_or(HttpError::Failure(Failure::InvalidInput))?;
    if values.next().is_some() {
        return Err(HttpError::Failure(Failure::InvalidInput));
    }
    Ok(value)
}

/// AG 的游客半边：专用头单值出现且属于当前游客，否则按契约 1.3 一律 `401`。
///
/// 缺头、重复头与「头不属于该游客」都是认证失败，不是请求格式错误；不自动补签。
fn guest_header(headers: &HeaderMap, challenge: Challenge) -> Result<&str, HttpError> {
    single_header(headers, "x-precision-guest-token")
        .map_err(|_| HttpError::Unauthenticated(challenge))
}

fn idempotency_key(headers: &HeaderMap) -> Result<Uuid, HttpError> {
    canonical_uuid(single_header(headers, "idempotency-key")?)
}

fn canonical_uuid(value: &str) -> Result<Uuid, HttpError> {
    crate::miniapps::precision_speed::results::scope::canonical_v4(value)
        .ok_or(HttpError::Failure(Failure::InvalidInput))
}

fn expected_revision<'a>(headers: &'a HeaderMap, name: &'static str) -> Result<&'a str, HttpError> {
    let value = single_header(headers, name)?;
    if crate::miniapps::precision_speed::results::scope::Revision::parse(value).is_none() {
        return Err(HttpError::Failure(Failure::InvalidInput));
    }
    Ok(value)
}

fn path_app(path: std::result::Result<Path<String>, PathRejection>) -> Result<String, HttpError> {
    match path {
        Ok(Path(app)) => Ok(app),
        Err(_) => Err(HttpError::Failure(Failure::NotFound)),
    }
}

fn path_pair(
    path: std::result::Result<Path<(String, String)>, PathRejection>,
) -> Result<(String, String), HttpError> {
    match path {
        Ok(Path((app, id))) => Ok((app, id)),
        Err(_) => Err(HttpError::Failure(Failure::NotFound)),
    }
}

fn result_id(value: &str) -> Result<Uuid, HttpError> {
    canonical_uuid(value).map_err(|_| HttpError::Failure(Failure::NotFound))
}

// ---- 请求体 DTO ----

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PublishBody {
    expected_publication_revision: String,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ClaimBody {
    claim_token: String,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SaveBody {
    summary: SummaryRequest,
    #[serde(default)]
    intent: SaveIntent,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ComparisonBody {
    summary: SummaryRequest,
    #[serde(default)]
    comparison_key: Option<String>,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SummaryRequest {
    node_id: String,
    method_id: String,
    completed_at_ms: u64,
    download_bps: u64,
    upload_bps: u64,
    latency_ms: u64,
}

impl SummaryRequest {
    fn into_summary(self) -> Result<Summary, HttpError> {
        serde_json::from_value(serde_json::json!({
            "nodeId": self.node_id,
            "methodId": self.method_id,
            "completedAtMs": self.completed_at_ms,
            "downloadBps": self.download_bps,
            "uploadBps": self.upload_bps,
            "latencyMs": self.latency_ms,
        }))
        .map_err(|_| HttpError::Failure(Failure::InvalidInput))
    }
}

// ---- 路由 ----

#[utoipa::path(post, path = GUEST_CREDENTIALS_PATH, tag = TAG, operation_id = "precisionSpeed.guestCredentials.create",
    summary = "签发游客身份凭证",
    description = "匿名，不需要任何认证头，也不需要 `Idempotency-Key`；携带动作头按 `422 invalid_input` 拒绝。凭证绑定本部署与本应用，有效期取部署配置；只证明身份，不承载上报权限，丢失后不可恢复原归属。",
    params(("app" = String, Path)),
    security(()),
    responses(
        (status = 201, description = "游客凭证", body = GuestCredentialView)))]
#[axum::debug_handler]
pub(crate) async fn guest_credential(
    State(ctx): State<AppContext>,
    path: std::result::Result<Path<String>, PathRejection>,
    headers: HeaderMap,
) -> Result<Response, HttpError> {
    // 签发不是安全动作：调用方带着动作键说明误解了幂等语义，明确拒绝而不是默默忽略。
    if headers.contains_key("idempotency-key") {
        return Err(HttpError::Failure(Failure::InvalidInput));
    }
    let key = path_app(path)?;
    let access = Access::resolve_anonymous(&ctx, &key).await?;
    // 签发不需要任何凭据，每次请求写一行库：先取应用级配额，再落到库。
    if let Err(seconds) = access.results.admit_issue(access.app) {
        return Ok(limited(seconds));
    }
    let issued = access
        .results
        .issue_guest(&ctx.db, access.app)
        .await
        .map_err(|failure| access.error(failure))?;
    Ok((StatusCode::CREATED, Json(issued)).into_response())
}

#[utoipa::path(get, path = RESULTS_PATH, tag = TAG, operation_id = "precisionSpeed.me.results.list",
    summary = "读取本人私存成绩",
    description = "只返回当前会话本人、未到期、未删除的记录，按完成时间倒序。`limit` 1–50，默认 20；`cursor` 为上一页返回的不透明游标。",
    params(("app" = String, Path), ("limit" = Option<u32>, Query), ("cursor" = Option<String>, Query)),
    security(("sessionBearer" = []), ("precisionGuest" = [])),
    responses((status = 200, description = "本人私存页", body = OwnResultsPage)))]
#[axum::debug_handler]
pub(crate) async fn list(
    State(ctx): State<AppContext>,
    path: std::result::Result<Path<String>, PathRejection>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, HttpError> {
    let key = path_app(path)?;
    let (limit, cursor) = list_query(query.as_deref())?;
    let access = Access::resolve(&ctx, &key, &headers, Requirement::AccountOrGuest).await?;
    let credential = access.credential(&ctx).await?;
    let cursor = cursor
        .map(|token| decode_own_cursor(&token))
        .transpose()
        .map_err(|_| HttpError::CursorInvalid)?;
    let page = access
        .results
        .list(&ctx.db, &credential, access.app, limit, cursor)
        .await
        .map_err(|failure| access.error(failure))?;
    let next = page
        .next_cursor
        .map(encode_own_cursor)
        .transpose()
        .map_err(|failure| access.error(failure))?;
    let mut body = serde_json::to_value(&OwnResultsPage {
        items: page.items,
        next_cursor: page.next_cursor,
        as_of_ms: page.as_of_ms,
    })
    .map_err(|_| HttpError::Failure(Failure::Unavailable))?;
    body["nextCursor"] = serde_json::json!(next);
    Ok(Json(body).into_response())
}

#[utoipa::path(put, path = RESULT_PATH, tag = TAG, operation_id = "precisionSpeed.me.results.save",
    summary = "上报一轮成绩为私有记录",
    description = "路径参数是轮次 UUID，即幂等键；不再要求同意代次。`intent` 缺省 `auto`，受部署上报开关约束；`intent:\"explicit\"` 是用户显式选择，绕过开关但仍受资格判定。开关关闭且 `intent` 为 `auto` 时返回 `200 {outcome:\"disabled\",action:\"save\",key:\"<resultId>\"}` 且不写入。",
    params(("app" = String, Path), ("resultId" = String, Path)),
    request_body = SaveBody,
    security(("sessionBearer" = []), ("precisionGuest" = [])),
    responses(
        (status = 200, description = "保存回执；`outcome:\"disabled\"` 表示本部署未写入"),
        (status = 422, description = "请求数据无效或本轮不合格")))]
#[axum::debug_handler]
pub(crate) async fn save(
    State(ctx): State<AppContext>,
    path: std::result::Result<Path<(String, String)>, PathRejection>,
    headers: HeaderMap,
    request: Request,
) -> Result<Response, HttpError> {
    let (key, round) = path_pair(path)?;
    let round = canonical_uuid(&round).map_err(|_| HttpError::Failure(Failure::NotFound))?;
    let access = Access::resolve(&ctx, &key, &headers, Requirement::AccountOrGuest).await?;
    let SaveBody { summary, intent } = save_body(&ctx, request).await?;
    let summary = summary.into_summary()?;
    let credential = access.credential(&ctx).await?;
    let outcome = access
        .results
        .save(&ctx.db, &credential, access.app, round, &summary, intent)
        .await
        .map_err(|failure| access.error(failure))?;
    // `applied`、`unresolved`、`disabled` 是同一个 `Receipt` 判别联合，序列化只在领域层一处定义。
    let receipt = match outcome {
        crate::miniapps::precision_speed::results::production::SaveOutcome::Applied(receipt)
        | crate::miniapps::precision_speed::results::production::SaveOutcome::Disabled(receipt) => {
            receipt
        }
    };
    Ok(Json(receipt).into_response())
}

#[utoipa::path(get, path = RESULT_PATH, tag = TAG, operation_id = "precisionSpeed.me.results.read",
    summary = "读取单条本人私存成绩",
    params(("app" = String, Path), ("resultId" = String, Path)),
    security(("sessionBearer" = []), ("precisionGuest" = [])),
    responses((status = 200, description = "私存详情", body = PrivateResult)))]
#[axum::debug_handler]
pub(crate) async fn show(
    State(ctx): State<AppContext>,
    path: std::result::Result<Path<(String, String)>, PathRejection>,
    headers: HeaderMap,
) -> Result<Response, HttpError> {
    let (key, id) = path_pair(path)?;
    let id = result_id(&id)?;
    let access = Access::resolve(&ctx, &key, &headers, Requirement::AccountOrGuest).await?;
    let credential = access.credential(&ctx).await?;
    let result = access
        .results
        .get(&ctx.db, &credential, access.app, id)
        .await
        .map_err(|failure| access.error(failure))?;
    Ok(Json(result).into_response())
}

#[utoipa::path(delete, path = RESULT_PATH, tag = TAG, operation_id = "precisionSpeed.me.results.delete",
    summary = "删除单条本人私存成绩",
    description = "需要 `X-Expected-Result-Revision` 与 `Idempotency-Key`；同事务退出私读、榜单与对比。",
    params(
        ("app" = String, Path), ("resultId" = String, Path),
        ("X-Expected-Result-Revision" = String, Header), ("Idempotency-Key" = String, Header)
    ),
    security(("sessionBearer" = []), ("precisionGuest" = [])),
    responses((status = 200, description = "删除回执", body = Receipt<Deleted>)))]
#[axum::debug_handler]
pub(crate) async fn remove(
    State(ctx): State<AppContext>,
    path: std::result::Result<Path<(String, String)>, PathRejection>,
    headers: HeaderMap,
) -> Result<Response, HttpError> {
    let (key, id) = path_pair(path)?;
    let id = result_id(&id)?;
    let revision = expected_revision(&headers, "x-expected-result-revision")?.to_owned();
    let action_key = idempotency_key(&headers)?;
    let access = Access::resolve(&ctx, &key, &headers, Requirement::AccountOrGuest).await?;
    let credential = access.credential(&ctx).await?;
    let receipt = access
        .results
        .delete(&ctx.db, &credential, access.app, id, &revision, action_key)
        .await
        .map_err(|failure| access.error(failure))?;
    Ok(Json(receipt).into_response())
}

#[utoipa::path(get, path = PUBLICATION_PREVIEW_PATH, tag = TAG, operation_id = "precisionSpeed.me.results.publication.preview",
    summary = "预览本人成绩公开版本",
    description = "不发布。`eligible` 是这次能否公开，`publicItem` 是当前已公开项（未公开时为空）；仍可用独立版本识别可撤回的已公开版。",
    params(("app" = String, Path), ("resultId" = String, Path)),
    security(("sessionBearer" = [])),
    responses(
        (status = 200, description = "公开预览", body = PublicationPreviewView)))]
#[axum::debug_handler]
pub(crate) async fn publication_preview(
    State(ctx): State<AppContext>,
    path: std::result::Result<Path<(String, String)>, PathRejection>,
    headers: HeaderMap,
) -> Result<Response, HttpError> {
    let (key, id) = path_pair(path)?;
    let id = result_id(&id)?;
    let access = Access::resolve(&ctx, &key, &headers, Requirement::Account).await?;
    let credential = access.credential(&ctx).await?;
    let preview = access
        .results
        .publication_preview(&ctx.db, &credential, access.app, id)
        .await
        .map_err(|failure| access.error(failure))?;
    Ok(Json(preview).into_response())
}

#[utoipa::path(put, path = PUBLICATION_PATH, tag = TAG, operation_id = "precisionSpeed.me.results.publication.publish",
    summary = "确认公开一条本人成绩",
    description = "只接受预览返回的同一 `expectedPublicationRevision`，并带 `Idempotency-Key`。",
    params(
        ("app" = String, Path), ("resultId" = String, Path),
        ("Idempotency-Key" = String, Header)
    ),
    request_body = PublishBody,
    security(("sessionBearer" = [])),
    responses(
        (status = 200, description = "公开回执", body = Receipt<PublicationChange>)))]
#[axum::debug_handler]
pub(crate) async fn publish(
    State(ctx): State<AppContext>,
    path: std::result::Result<Path<(String, String)>, PathRejection>,
    headers: HeaderMap,
    request: Request,
) -> Result<Response, HttpError> {
    let (key, id) = path_pair(path)?;
    let id = result_id(&id)?;
    let action_key = idempotency_key(&headers)?;
    let access = Access::resolve(&ctx, &key, &headers, Requirement::Account).await?;
    let PublishBody {
        expected_publication_revision,
    } = json_body(&ctx, request).await?;
    if crate::miniapps::precision_speed::results::scope::Revision::parse(
        &expected_publication_revision,
    )
    .is_none()
    {
        return Err(HttpError::Failure(Failure::InvalidInput));
    }
    let credential = access.credential(&ctx).await?;
    let receipt = access
        .results
        .publish(
            &ctx.db,
            &credential,
            access.app,
            id,
            &expected_publication_revision,
            action_key,
        )
        .await
        .map_err(|failure| access.error(failure))?;
    Ok(Json(receipt).into_response())
}

#[utoipa::path(delete, path = PUBLICATION_PATH, tag = TAG, operation_id = "precisionSpeed.me.results.publication.withdraw",
    summary = "撤回本人成绩的公开",
    description = "需要 `X-Expected-Publication-Revision` 与 `Idempotency-Key`；已撤回按当前版幂等无副作用。本人始终能撤回自己的公开，不受任何部署配置影响。",
    params(
        ("app" = String, Path), ("resultId" = String, Path),
        ("X-Expected-Publication-Revision" = String, Header), ("Idempotency-Key" = String, Header)
    ),
    security(("sessionBearer" = [])),
    responses((status = 200, description = "撤回回执", body = Receipt<PublicationChange>)))]
#[axum::debug_handler]
pub(crate) async fn withdraw(
    State(ctx): State<AppContext>,
    path: std::result::Result<Path<(String, String)>, PathRejection>,
    headers: HeaderMap,
) -> Result<Response, HttpError> {
    let (key, id) = path_pair(path)?;
    let id = result_id(&id)?;
    let revision = expected_revision(&headers, "x-expected-publication-revision")?.to_owned();
    let action_key = idempotency_key(&headers)?;
    let access = Access::resolve(&ctx, &key, &headers, Requirement::Account).await?;
    let credential = access.credential(&ctx).await?;
    let receipt = access
        .results
        .withdraw(&ctx.db, &credential, access.app, id, &revision, action_key)
        .await
        .map_err(|failure| access.error(failure))?;
    Ok(Json(receipt).into_response())
}

#[utoipa::path(post, path = CLAIM_PREVIEW_PATH, tag = TAG, operation_id = "precisionSpeed.me.results.claim.preview",
    summary = "预览游客成绩认领",
    description = "需要当前账号 Bearer 与原游客专用头 `X-Precision-Guest-Token`。短票绑定应用、游客主体、原结果版本与当前精确会话行，到期取这几项与成绩保留期的最早值；不批量、不自动确认。",
    params(
        ("app" = String, Path), ("resultId" = String, Path),
        ("X-Precision-Guest-Token" = String, Header)
    ),
    security(("sessionBearer" = [], "precisionGuestClaim" = [])),
    responses(
        (status = 201, description = "认领预览", body = ClaimPreviewView),
        (status = 409, description = "conflict；该成绩已不属于原游客或被其他账号认领", body = ApiError)))]
#[axum::debug_handler]
pub(crate) async fn claim_preview(
    State(ctx): State<AppContext>,
    path: std::result::Result<Path<(String, String)>, PathRejection>,
    headers: HeaderMap,
) -> Result<Response, HttpError> {
    let (key, id) = path_pair(path)?;
    let id = result_id(&id)?;
    let access = Access::resolve(&ctx, &key, &headers, Requirement::Account).await?;
    let account = access.account(Challenge::Bearer)?;
    let guest = guest_header(&headers, Challenge::Bearer)?;
    let preview = access
        .results
        .claim_preview(&ctx.db, account, access.app, guest, id)
        .await
        .map_err(|failure| access.error(failure))?;
    Ok((StatusCode::CREATED, Json(preview)).into_response())
}

#[utoipa::path(put, path = CLAIM_PATH, tag = TAG, operation_id = "precisionSpeed.me.results.claim.create",
    summary = "确认认领游客成绩",
    description = "需要当前账号 Bearer、原游客专用头 `X-Precision-Guest-Token`、短票与 `Idempotency-Key`。首个有效账号绑定永久不可改绑；已属他人返回 `409 conflict` 且 `details.kind` 为 `claim_conflict`。",
    params(
        ("app" = String, Path), ("resultId" = String, Path),
        ("X-Precision-Guest-Token" = String, Header), ("Idempotency-Key" = String, Header)
    ),
    request_body = ClaimBody,
    security(("sessionBearer" = [], "precisionGuestClaim" = [])),
    responses(
        (status = 200, description = "认领回执", body = Receipt<ClaimAppliedView>),
        (status = 409, description = "conflict；details.kind 区分 idempotency_conflict / claim_conflict", body = ApiError)))]
#[axum::debug_handler]
pub(crate) async fn claim(
    State(ctx): State<AppContext>,
    path: std::result::Result<Path<(String, String)>, PathRejection>,
    headers: HeaderMap,
    request: Request,
) -> Result<Response, HttpError> {
    let (key, id) = path_pair(path)?;
    let id = result_id(&id)?;
    let action_key = idempotency_key(&headers)?;
    let access = Access::resolve(&ctx, &key, &headers, Requirement::Account).await?;
    let account = access.account(Challenge::Bearer)?;
    let guest = guest_header(&headers, Challenge::Bearer)?.to_owned();
    let ClaimBody { claim_token } = json_body(&ctx, request).await?;
    let receipt = access
        .results
        .claim(
            &ctx.db,
            account,
            access.app,
            &guest,
            id,
            &claim_token,
            action_key,
        )
        .await
        .map_err(|failure| access.error(failure))?;
    Ok(Json(receipt).into_response())
}

#[utoipa::path(get, path = RECEIPT_PATH, tag = TAG, operation_id = "precisionSpeed.me.results.receipts.read",
    summary = "读取原动作回执",
    description = "`action` 为 `save|delete|claim|publish|unpublish`；`save` 的键为轮次 UUID，其余为原动作键。`unresolved` 不证明未提交，普通 404 也不推断确定失败。",
    params(
        ("app" = String, Path), ("action" = String, Path), ("key" = String, Path)
    ),
    security(("sessionBearer" = []), ("precisionGuest" = [])),
    responses((status = 200, description = "原动作回执")))]
#[axum::debug_handler]
pub(crate) async fn receipt(
    State(ctx): State<AppContext>,
    path: std::result::Result<Path<(String, String, String)>, PathRejection>,
    headers: HeaderMap,
) -> Result<Response, HttpError> {
    let Ok(Path((key, action, action_key))) = path else {
        return Err(HttpError::Failure(Failure::NotFound));
    };
    let action_key = canonical_uuid(&action_key)?;
    let access = Access::resolve(&ctx, &key, &headers, Requirement::AccountOrGuest).await?;
    let credential = access.credential(&ctx).await?;
    let value = match action.as_str() {
        "save" => {
            let round = action_key;
            let receipt = access
                .results
                .save_receipt(&ctx.db, &credential, access.app, round)
                .await
                .map_err(|failure| access.error(failure))?;
            serde_json::to_value(receipt).map_err(|_| HttpError::Failure(Failure::Unavailable))?
        }
        "delete" => {
            let receipt = access
                .results
                .delete_receipt(&ctx.db, &credential, access.app, action_key)
                .await
                .map_err(|failure| access.error(failure))?;
            serde_json::to_value(receipt).map_err(|_| HttpError::Failure(Failure::Unavailable))?
        }
        "publish" | "unpublish" => {
            let action = if action == "publish" {
                crate::miniapps::precision_speed::results::private_store::publication::Action::Publish
            } else {
                crate::miniapps::precision_speed::results::private_store::publication::Action::Withdraw
            };
            let receipt = access
                .results
                .publication_receipt(&ctx.db, &credential, access.app, action, action_key)
                .await
                .map_err(|failure| access.error(failure))?;
            serde_json::to_value(receipt).map_err(|_| HttpError::Failure(Failure::Unavailable))?
        }
        // 认领回执需要 AG：账号会话加原游客专用头，缺一个都按未认证处理。
        "claim" => {
            let account = access.account(Challenge::Bearer)?;
            let guest = guest_header(&headers, Challenge::Bearer)?;
            let receipt = access
                .results
                .claim_action_receipt(&ctx.db, account, access.app, guest, action_key)
                .await
                .map_err(|failure| access.error(failure))?;
            serde_json::to_value(receipt).map_err(|_| HttpError::Failure(Failure::Unavailable))?
        }
        _ => return Err(HttpError::Failure(Failure::InvalidInput)),
    };
    Ok(Json(value).into_response())
}

#[utoipa::path(get, path = LEADERBOARD_PATH, tag = TAG, operation_id = "precisionSpeed.leaderboard.list",
    summary = "读取匿名榜单",
    description = "只读当前公开投影，按下行速率、完成时间、发布时间、公开 ID 倒序；上行速率只展示，不参与排序。不含主体、设备或轮次字段。",
    params(("app" = String, Path), ("limit" = Option<u32>, Query), ("cursor" = Option<String>, Query)),
    security(()),
    responses((status = 200, description = "匿名榜单页", body = LeaderboardPage)))]
#[axum::debug_handler]
pub(crate) async fn leaderboard(
    State(ctx): State<AppContext>,
    path: std::result::Result<Path<String>, PathRejection>,
    RawQuery(query): RawQuery,
) -> Result<Response, HttpError> {
    let key = path_app(path)?;
    let (limit, cursor) = list_query(query.as_deref())?;
    let access = Access::resolve_anonymous(&ctx, &key).await?;
    let cursor = cursor
        .map(|token| decode_leaderboard_cursor(&token))
        .transpose()
        .map_err(|_| HttpError::CursorInvalid)?;
    let page = access
        .results
        .leaderboard(&ctx.db, access.app, limit, cursor)
        .await
        .map_err(|failure| access.error(failure))?;
    let next = page
        .next_cursor
        .map(encode_leaderboard_cursor)
        .transpose()
        .map_err(|failure| access.error(failure))?;
    let mut body = serde_json::to_value(&LeaderboardPage {
        items: page.items,
        next_cursor: page.next_cursor,
        as_of_ms: page.as_of_ms,
    })
    .map_err(|_| HttpError::Failure(Failure::Unavailable))?;
    body["nextCursor"] = serde_json::json!(next);
    Ok(Json(body).into_response())
}

#[utoipa::path(post, path = COMPARISON_PATH, tag = TAG, operation_id = "precisionSpeed.comparisons.create",
    summary = "匿名比较本轮读数",
    description = "无写入、不缓存；使用 POST 避免读数进入 URL。排除本轮键时只按其绑定的应用与摘要匹配。少于 20 条时返回样本数与两个 `null` 百分位。",
    params(("app" = String, Path)),
    request_body = ComparisonBody,
    security(()),
    responses(
        (status = 200, description = "匿名比较结果", body = ComparisonView)))]
#[axum::debug_handler]
pub(crate) async fn comparison(
    State(ctx): State<AppContext>,
    path: std::result::Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Response, HttpError> {
    let key = path_app(path)?;
    let access = Access::resolve_anonymous(&ctx, &key).await?;
    let ComparisonBody {
        summary,
        comparison_key,
    } = json_body(&ctx, request).await?;
    let summary = summary.into_summary()?;
    let value = access
        .results
        .comparison(&ctx.db, access.app, &summary, comparison_key.as_deref())
        .await
        .map_err(|failure| access.error(failure))?;
    Ok(Json(ComparisonView::of(&value)).into_response())
}

#[cfg(test)]
mod tests {
    use super::{Failure, HttpError, JsonScanner, error_response, status_of};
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

    /// 穷尽 match：新增 `Failure` 变体而不登记到 [`every_failure`] 时，这里编译失败。
    fn tag(failure: &Failure) -> usize {
        match failure {
            Failure::Unauthenticated => 0,
            Failure::NotFound => 1,
            Failure::Ineligible => 2,
            Failure::IdempotencyConflict => 3,
            Failure::RevisionConflict => 4,
            Failure::ClaimConflict => 5,
            Failure::InvalidInput => 6,
            Failure::Unavailable => 7,
        }
    }

    fn every_failure() -> [Failure; 8] {
        [
            Failure::Unauthenticated,
            Failure::NotFound,
            Failure::Ineligible,
            Failure::IdempotencyConflict,
            Failure::RevisionConflict,
            Failure::ClaimConflict,
            Failure::InvalidInput,
            Failure::Unavailable,
        ]
    }

    async fn body(response: Response) -> Value {
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    /// 逐变体校契约 1.4：状态、顶层 `code`，以及 409/422 的 `details` 不得为裸 null。
    #[tokio::test]
    async fn every_failure_variant_matches_the_contract_envelope() {
        for (index, failure) in every_failure().into_iter().enumerate() {
            assert_eq!(tag(&failure), index, "每个 Failure 变体恰好登记一次");
            let status = status_of(failure);
            let response = error_response(failure, status);
            assert_eq!(response.status(), status);
            let body = body(response).await;
            let code = body["code"].as_str().unwrap();
            let details = &body["details"];
            match status {
                StatusCode::CONFLICT => {
                    let kind = details["kind"]
                        .as_str()
                        .unwrap_or_else(|| panic!("409 必须带 details.kind，实际 {details}"));
                    assert!(CONFLICT_KINDS.contains(&kind), "闭集外的 409 kind: {kind}");
                    assert_eq!(code, "conflict");
                }
                StatusCode::UNPROCESSABLE_ENTITY => {
                    assert!(!details.is_null(), "422 的 details 不得为裸 null");
                    assert_eq!(code, "invalid_input");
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
                StatusCode::UNAUTHORIZED => assert_eq!(code, "unauthorized"),
                StatusCode::NOT_FOUND => assert_eq!(code, "not_found"),
                StatusCode::SERVICE_UNAVAILABLE => assert_eq!(code, "service_unavailable"),
                other => panic!("未登记的状态码: {other}"),
            }
        }
    }

    #[tokio::test]
    async fn cursor_failure_is_invalid_input_with_kind() {
        let response = HttpError::CursorInvalid.into_response();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body = body(response).await;
        assert_eq!(body["code"], "invalid_input");
        assert_eq!(
            body["details"],
            serde_json::json!({"kind": "cursor_invalid"})
        );
    }

    #[test]
    fn duplicate_keys_are_detected_at_any_depth() {
        assert!(!JsonScanner::new(r#"{"a":1,"b":{"c":2}}"#).duplicates());
        assert!(JsonScanner::new(r#"{"a":1,"a":2}"#).duplicates());
        assert!(JsonScanner::new(r#"{"a":{"b":1,"b":2}}"#).duplicates());
        // 键与值里出现的相同字符串不算重复键。
        assert!(!JsonScanner::new(r#"{"a":"a","b":"a"}"#).duplicates());
        assert!(!JsonScanner::new(r#"{"a":"b","c":{"d":"a"}}"#).duplicates());
    }
}
