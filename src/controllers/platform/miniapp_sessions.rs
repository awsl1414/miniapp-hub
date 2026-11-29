use axum::{
    Json,
    extract::{FromRequest, Request, rejection::PathRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::IntoResponse,
};
use loco_rs::prelude::{
    AppContext, Path, Response, Routes, State, debug_handler, delete, get, post,
};
use serde_json::value::RawValue;

use crate::{
    dtos::{
        common::ApiError,
        miniapp_sessions::{CurrentUser, LoginRequest, LoginResponse, SessionUser, TokenType},
    },
    integrations::wechat::ExchangeError,
    platform::auth::{AuthError, Sessions},
};

pub(crate) const LOGIN_PATH: &str = "/api/v1/apps/{app}/sessions";
pub(crate) const ME_PATH: &str = "/api/v1/apps/{app}/me";
pub(crate) const REVOKE_PATH: &str = "/api/v1/apps/{app}/sessions/current";

pub fn routes() -> Routes {
    Routes::new()
        .add(LOGIN_PATH, post(create))
        .add(ME_PATH, get(me))
        .add(REVOKE_PATH, delete(revoke))
}

#[utoipa::path(post, path = "/api/v1/apps/{app}/sessions", tag = "platform", request_body = LoginRequest,
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)),
    responses((status = 201, description = "新会话已签发", body = LoginResponse)))]
#[debug_handler]
async fn create(
    path: Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    request: Request,
) -> Response {
    let (Ok(Path(key)), Some(sessions)) = (path, Sessions::get(&ctx)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(app) = sessions.resolve(&key) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let login = match parse_login(request, &ctx).await {
        Ok(login) => login,
        Err(status) => return status.into_response(),
    };
    match sessions.login(&ctx.db, app, &login.code).await {
        Ok((token, issued)) => (
            StatusCode::CREATED,
            Json(LoginResponse {
                token,
                token_type: TokenType::Bearer,
                expires_at: issued.expires_at.to_utc().to_rfc3339(),
                user: SessionUser {
                    id: issued.user_id.to_string(),
                },
            }),
        )
            .into_response(),
        Err(error) => error_response(error),
    }
}

#[utoipa::path(get, path = "/api/v1/apps/{app}/me", tag = "platform",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)),
    security(("sessionBearer" = [])),
    responses((status = 200, description = "当前会话的用户", body = CurrentUser)))]
#[debug_handler]
async fn me(
    path: Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    headers: HeaderMap,
) -> Response {
    let (Ok(Path(key)), Some(sessions)) = (path, Sessions::get(&ctx)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(app) = sessions.resolve(&key) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(token) = bearer(&headers) else {
        return error_response(AuthError::Unauthorized);
    };
    match app.find(&ctx.db, token).await {
        Ok(id) => Json(CurrentUser {
            user: SessionUser { id: id.to_string() },
        })
        .into_response(),
        Err(error) => error_response(error),
    }
}

#[utoipa::path(delete, path = "/api/v1/apps/{app}/sessions/current", tag = "platform",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)),
    security(("sessionBearer" = [])),
    responses((status = 204, description = "当前会话已撤销")))]
#[debug_handler]
async fn revoke(
    path: Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    headers: HeaderMap,
) -> Response {
    let (Ok(Path(key)), Some(sessions)) = (path, Sessions::get(&ctx)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(app) = sessions.resolve(&key) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(token) = bearer(&headers) else {
        return error_response(AuthError::Unauthorized);
    };
    match app.revoke(&ctx.db, token).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => error_response(error),
    }
}

async fn parse_login(request: Request, ctx: &AppContext) -> Result<LoginRequest, StatusCode> {
    let mut content_types = request.headers().get_all(header::CONTENT_TYPE).iter();
    let media = content_types
        .next()
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(str::trim);
    if content_types.next().is_some()
        || !media.is_some_and(|media| media.eq_ignore_ascii_case("application/json"))
    {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    // 先完成语法检查，避免未知字段掩盖其后的语法错误，同时保留重复键供类型校验。
    let Json(raw) = Json::<Box<RawValue>>::from_request(request, ctx)
        .await
        .map_err(|error| error.status())?;
    if raw.get().starts_with('{')
        && let Ok(login) = serde_json::from_str::<LoginRequest>(raw.get())
        && login.valid()
    {
        Ok(login)
    } else {
        Err(StatusCode::UNPROCESSABLE_ENTITY)
    }
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let (scheme, token) = values.next()?.to_str().ok()?.split_once(' ')?;
    let token = token.trim_start_matches(' ');
    if values.next().is_some()
        || !scheme.eq_ignore_ascii_case("Bearer")
        || token.len() != 43
        || !token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return None;
    }
    Some(token)
}

fn error_response(error: AuthError) -> Response {
    match error {
        AuthError::Unauthorized => (
            [(header::WWW_AUTHENTICATE, "Bearer")],
            StatusCode::UNAUTHORIZED,
        )
            .into_response(),
        AuthError::RateLimited(seconds) => (
            [(header::RETRY_AFTER, HeaderValue::from(seconds))],
            StatusCode::TOO_MANY_REQUESTS,
        )
            .into_response(),
        AuthError::Exchange(ExchangeError::InvalidCode) => public_error(
            StatusCode::BAD_REQUEST,
            "invalid_login_code",
            "登录码无效，请重新获取",
        ),
        AuthError::Exchange(ExchangeError::Blocked) => {
            public_error(StatusCode::FORBIDDEN, "login_blocked", "暂时无法登录")
        }
        AuthError::Exchange(ExchangeError::Throttled) => (
            [(header::RETRY_AFTER, "60")],
            StatusCode::SERVICE_UNAVAILABLE,
        )
            .into_response(),
        AuthError::Exchange(ExchangeError::Busy) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        AuthError::Exchange(ExchangeError::Timeout) => StatusCode::GATEWAY_TIMEOUT.into_response(),
        AuthError::Exchange(
            ExchangeError::Transport | ExchangeError::Malformed | ExchangeError::UnexpectedUpstream,
        ) => StatusCode::BAD_GATEWAY.into_response(),
        AuthError::Internal => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn public_error(status: StatusCode, code: &str, message: &str) -> Response {
    ApiError {
        code: code.into(),
        message: message.into(),
        details: None,
    }
    .respond(status)
}
