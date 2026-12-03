use axum::{
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, FromRequest, Request, rejection::PathRejection},
    http::{HeaderMap, Method, StatusCode, header},
    response::IntoResponse,
};
use loco_rs::prelude::*;

use crate::{
    integrations::wechat::callback::{
        CallbackError, CallbackOutcome, Callbacks, DispatchOutcome, Envelope, MAX_BODY_BYTES,
        MAX_QUERY_BYTES, now_seconds,
    },
    platform::auth::Sessions,
    telemetry::LogDomain,
};

pub const PATH: &str = "/webhooks/wechat/apps/{app}";

#[utoipa::path(
    get, path = "/webhooks/wechat/apps/{app}", tag = "wechat-callback", security(()),
    params(
        ("app" = String, Path, description = "已登记的小程序键"),
        ("signature" = String, Query, description = "40 位十六进制微信挑战签名"),
        ("timestamp" = String, Query, description = "Unix 秒，签名使用字段原值"),
        ("nonce" = String, Query, description = "微信随机串"),
        ("echostr" = String, Query, description = "微信挑战，原样回显解码后的字节"),
    ),
    responses(
        (status = 200, description = "签名通过，逐字节回显解码后的 echostr，不持久化", body = String, content_type = "text/plain"),
        (status = 400, description = "查询格式无效"),
        (status = 403, description = "签名校验失败"),
        (status = 404, description = "应用未登记或未启用回调"),
        (status = 408, description = "请求超时"),
        (status = 413, description = "超过查询或字段解析上限"),
        (status = 503, description = "服务暂不可用"),
    ),
)]
#[debug_handler]
pub async fn challenge(
    State(ctx): State<AppContext>,
    path: Result<Path<String>, PathRejection>,
    method: Method,
    request: Request,
) -> Response {
    if method != Method::GET {
        return (
            [(header::ALLOW, "GET, POST")],
            StatusCode::METHOD_NOT_ALLOWED,
        )
            .into_response();
    }
    let Some((callbacks, app)) = resolve(&ctx, path) else {
        return empty(StatusCode::NOT_FOUND);
    };
    let Some(app) = callbacks.resolve(app) else {
        return empty(StatusCode::NOT_FOUND);
    };
    let Ok(now) = now_seconds() else {
        return empty(StatusCode::SERVICE_UNAVAILABLE);
    };
    match app
        .verifier
        .verify_get(request.uri().query().unwrap_or_default(), now)
    {
        Ok(challenge) => text(challenge.into_bytes()),
        Err(error) => invalid(error),
    }
}

#[utoipa::path(
    post, path = "/webhooks/wechat/apps/{app}", tag = "wechat-callback", security(()),
    params(
        ("app" = String, Path, description = "已登记的小程序键"),
        ("msg_signature" = String, Query, description = "40 位十六进制微信密文签名"),
        ("timestamp" = String, Query, description = "Unix 秒，签名使用字段原值"),
        ("nonce" = String, Query, description = "微信随机串"),
        ("encrypt_type" = Option<String>, Query, description = "出现时必须为 aes"),
        ("signature" = Option<String>, Query, description = "辅助签名，不参与验证"),
        ("openid" = Option<String>, Query, description = "辅助字段，不参与归属校验"),
    ),
    request_body(content = Envelope, content_type = "application/json", description = "仅支持无压缩的安全模式 JSON 密文"),
    responses(
        (status = 200, description = "提交、持久判重或明确忽略后精确确认", body = String, content_type = "text/plain", example = "success"),
        (status = 400, description = "查询、消息模式、媒体类型、编码或报文格式无效"),
        (status = 403, description = "签名或应用归属校验失败"),
        (status = 404, description = "应用未登记或未启用回调"),
        (status = 408, description = "请求超时"),
        (status = 413, description = "超过正文、查询或解析上限"),
        (status = 503, description = "未能确认持久化或事件没有处理器；未确认收件"),
    ),
)]
#[debug_handler]
pub async fn receive(
    State(ctx): State<AppContext>,
    path: Result<Path<String>, PathRejection>,
    mut request: Request,
) -> Response {
    let Some((callbacks, app)) = resolve(&ctx, path) else {
        return empty(StatusCode::NOT_FOUND);
    };
    let Some(app) = callbacks.resolve(app) else {
        return empty(StatusCode::NOT_FOUND);
    };
    if let Err(status) = check_headers(request.headers()) {
        return empty(status);
    }
    let query = request.uri().query().unwrap_or_default();
    if query.len() > MAX_QUERY_BYTES {
        return empty(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let query = query.to_owned();
    DefaultBodyLimit::max(MAX_BODY_BYTES).apply(&mut request);
    let body = match Bytes::from_request(request, &ctx).await {
        Ok(body) => body,
        Err(error) if error.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            return empty(error.status());
        }
        Err(_) => return empty(StatusCode::BAD_REQUEST),
    };
    let Ok(now) = now_seconds() else {
        return empty(StatusCode::SERVICE_UNAVAILABLE);
    };
    let event = match app.verifier.verify_post(&query, &body, now) {
        Ok(event) => event,
        Err(error) => return invalid(error),
    };
    let outcome = app.dispatch(event).await;
    // 回调只以状态码答复微信，看清「哪类回调、落到哪个分支」只能靠这条事件。
    // 不记录解密后的报文内容。
    let reason = match &outcome {
        DispatchOutcome::Handled(CallbackOutcome::Committed) => "committed",
        DispatchOutcome::Handled(CallbackOutcome::Duplicate) => "duplicate",
        DispatchOutcome::Ignored => "ignored",
        DispatchOutcome::Handled(CallbackOutcome::Malformed) => "malformed",
        DispatchOutcome::Handled(CallbackOutcome::Unavailable) => "unavailable",
        DispatchOutcome::Unknown => "unknown",
        DispatchOutcome::WrongApp => "wrong_app",
    };
    if matches!(
        outcome,
        DispatchOutcome::Handled(CallbackOutcome::Committed | CallbackOutcome::Duplicate)
            | DispatchOutcome::Ignored
    ) {
        crate::log_info!(
            LogDomain::INTEGRATION_WECHAT,
            outcome = reason,
            "wechat_callback_handled"
        );
    } else {
        crate::log_warn!(
            LogDomain::INTEGRATION_WECHAT,
            outcome = reason,
            "wechat_callback_rejected"
        );
    }
    match outcome {
        DispatchOutcome::Handled(CallbackOutcome::Committed | CallbackOutcome::Duplicate)
        | DispatchOutcome::Ignored => text(Body::from("success")),
        DispatchOutcome::Handled(CallbackOutcome::Malformed) => empty(StatusCode::BAD_REQUEST),
        DispatchOutcome::Unknown | DispatchOutcome::Handled(CallbackOutcome::Unavailable) => {
            empty(StatusCode::SERVICE_UNAVAILABLE)
        }
        DispatchOutcome::WrongApp => empty(StatusCode::FORBIDDEN),
    }
}

fn resolve(
    ctx: &AppContext,
    path: Result<Path<String>, PathRejection>,
) -> Option<(
    std::sync::Arc<Callbacks>,
    crate::platform::applications::AppId,
)> {
    let Path(key) = path.ok()?;
    let id = Sessions::get(ctx)?.resolve(&key)?.id();
    Some((Callbacks::get(ctx)?, id))
}

fn check_headers(headers: &HeaderMap) -> Result<(), StatusCode> {
    let mut length = headers.get_all(header::CONTENT_LENGTH).iter();
    if let Some(value) = length.next() {
        let length_value = value
            .to_str()
            .ok()
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .ok_or(StatusCode::BAD_REQUEST)?;
        if length.next().is_some() {
            return Err(StatusCode::BAD_REQUEST);
        }
        if length_value
            .parse::<u64>()
            .map_or(true, |len| len > MAX_BODY_BYTES as u64)
        {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
    }
    let mut types = headers.get_all(header::CONTENT_TYPE).iter();
    let content_type = types.next().and_then(|value| value.to_str().ok());
    let mut encodings = headers.get_all(header::CONTENT_ENCODING).iter();
    let unsupported_encoding = encodings
        .next()
        .is_some_and(|value| !value.as_bytes().eq_ignore_ascii_case(b"identity"))
        || encodings.next().is_some();
    if types.next().is_some() || unsupported_encoding || !content_type.is_some_and(is_json) {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(())
}

fn is_json(value: &str) -> bool {
    let mut parts = value.split(';').map(str::trim);
    parts
        .next()
        .is_some_and(|media| media.eq_ignore_ascii_case("application/json"))
        && parts.next().is_none_or(|charset| {
            charset.split_once('=').is_some_and(|(key, value)| {
                key.trim().eq_ignore_ascii_case("charset")
                    && ["utf-8", "\"utf-8\""]
                        .iter()
                        .any(|utf| value.trim().eq_ignore_ascii_case(utf))
            })
        })
        && parts.next().is_none()
}

fn empty(status: StatusCode) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")]).into_response()
}

fn text(body: impl Into<Body>) -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/plain"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body.into(),
    )
        .into_response()
}

fn invalid(error: CallbackError) -> Response {
    let (reason, status) = match error {
        CallbackError::Malformed => ("malformed", StatusCode::BAD_REQUEST),
        CallbackError::Forbidden => ("signature_rejected", StatusCode::FORBIDDEN),
        CallbackError::LimitExceeded => ("limit_exceeded", StatusCode::PAYLOAD_TOO_LARGE),
    };
    // 签名、时间戳与报文解析失败都可能导致微信反复重试，必须能看到原因分类。
    crate::log_warn!(
        LogDomain::INTEGRATION_WECHAT,
        reason,
        "wechat_callback_verification_failed"
    );
    empty(status)
}

pub fn routes() -> Routes {
    Routes::new().add(PATH, get(challenge).post(receive))
}
