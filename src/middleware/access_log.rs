use std::time::Instant;

use axum::{
    Router,
    body::Body,
    extract::{MatchedPath, Request},
    http::{Method, StatusCode, header},
    middleware::{Next, from_fn},
    response::Response,
};
use loco_rs::{
    Result,
    app::AppContext,
    controller::middleware::{
        MiddlewareLayer,
        request_id::{LocoRequestId, request_id_middleware},
    },
};
use opentelemetry::trace::TraceContextExt;
use tracing::{Instrument, Span, field};
use tracing_opentelemetry::OpenTelemetrySpanExt;

use super::api_errors;
use crate::{
    controllers::platform::{
        miniapp_sessions::{LOGIN_PATH, ME_PATH, REVOKE_PATH},
        profile_privacy::{
            CONSENTS_PATH, DATA_PATH, NOTICE_PATH, PHONE_PATH, PROFILE_PATH, PURPOSE_PATH,
            VERIFY_PHONE_PATH,
            avatar_http::{AVATAR_PATH, COMPLETE_PATH, RESERVE_PATH},
        },
    },
    controllers::webhooks::wechat_media_read::{PATH as MEDIA_PATH, is_media_path},
    dtos::common::{RoutePolicies, route_policy},
    telemetry::SPAN_TARGET,
};

pub(crate) struct AccessLog {
    /// 产品路由声明的策略；平台自己的路径仍在本文件判定。
    pub(crate) policies: RoutePolicies,
}

impl MiddlewareLayer for AccessLog {
    fn name(&self) -> &'static str {
        "access_log"
    }

    fn config(&self) -> serde_json::Result<serde_json::Value> {
        Ok(serde_json::json!({}))
    }

    fn apply(&self, app: Router<AppContext>) -> Result<Router<AppContext>> {
        let policies = self.policies;
        Ok(app.layer(from_fn(move |request: Request, next: Next| {
            log_request(policies, request, next)
        })))
    }
}

pub(crate) struct PublicEntryRequestId {
    pub(crate) framework_enabled: bool,
    pub(crate) policies: RoutePolicies,
}

impl MiddlewareLayer for PublicEntryRequestId {
    fn name(&self) -> &'static str {
        "public_entry_request_id"
    }

    fn config(&self) -> serde_json::Result<serde_json::Value> {
        Ok(serde_json::json!({}))
    }

    fn apply(&self, app: Router<AppContext>) -> Result<Router<AppContext>> {
        let framework_enabled = self.framework_enabled;
        let policies = self.policies;
        Ok(app.layer(from_fn(
            move |mut request: Request, next: Next| async move {
                let forced = request
                    .extensions()
                    .get::<MatchedPath>()
                    .map(MatchedPath::as_str)
                    .is_some_and(|route| {
                        route_policy(policies, route).is_some_and(|policy| policy.force_request_id)
                            || matches!(
                                route,
                                VERIFY_PHONE_PATH
                                    | PHONE_PATH
                                    | AVATAR_PATH
                                    | COMPLETE_PATH
                                    | RESERVE_PATH
                            )
                    })
                    || is_media_path(request.uri().path());
                if forced {
                    request.headers_mut().remove("x-request-id");
                    if !framework_enabled {
                        return request_id_middleware(request, next).await;
                    }
                }
                next.run(request).await
            },
        )))
    }
}

async fn log_request(policies: RoutePolicies, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let head = request.method() == Method::HEAD;
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or("unmatched", MatchedPath::as_str);
    let media = is_media_path(path);
    let route = if media { MEDIA_PATH } else { route };
    let declared = route_policy(policies, route).unwrap_or_default();
    let phone = matches!(route, PHONE_PATH | VERIFY_PHONE_PATH);
    let normalize_error =
        declared.normalize_errors || ((path == "/api" || path.starts_with("/api/")) && !head);
    let avatar = matches!(route, AVATAR_PATH | COMPLETE_PATH | RESERVE_PATH);
    let avatar_image = route == AVATAR_PATH;
    let no_store = declared.no_store
        || phone
        || avatar
        || super::private_file_limits::is_upload(&request)
        || matches!(
            (request.method(), route),
            (&Method::POST, LOGIN_PATH)
                | (&Method::GET | &Method::HEAD, ME_PATH)
                | (&Method::DELETE, REVOKE_PATH)
        )
        || matches!(
            route,
            CONSENTS_PATH | DATA_PATH | NOTICE_PATH | PROFILE_PATH | PURPOSE_PATH
        );
    let request_id = request
        .extensions()
        .get::<LocoRequestId>()
        .map(LocoRequestId::get);
    // 公开入口既不继承调用方报头，也不继承进程内当前的 span。
    let span = tracing::info_span!(
        target: SPAN_TARGET, parent: None, "http_request",
        otel.kind = "server", otel.status_code = field::Empty,
        method = %if media && request.method() != Method::GET { "other" } else { request.method().as_str() }, route, request_id,
        http.response.status_code = field::Empty,
    );

    async move {
        let started = Instant::now();
        let mut response = next.run(request).await;
        if (declared.timeout_as_unavailable || phone)
            && response.status() == StatusCode::REQUEST_TIMEOUT
        {
            *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
        }
        if normalize_error {
            response = api_errors::normalize(response);
        }
        if media {
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static("private, no-store"),
            );
            if !response.status().is_success() {
                let previous = std::mem::take(response.headers_mut());
                for name in ["allow", "x-request-id", "cache-control"] {
                    if let Some(value) = previous.get(name) {
                        response.headers_mut().insert(name, value.clone());
                    }
                }
                *response.body_mut() = Body::empty();
            }
        } else if no_store && !(avatar_image && response.status() == StatusCode::OK) {
            response.headers_mut().insert(
                axum::http::header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static("no-store"),
            );
        }
        if normalize_error && head {
            // Axum 已丢弃原正文；归一化会重新写入，这里一并清掉长度和正文。
            response.headers_mut().remove(header::CONTENT_LENGTH);
            *response.body_mut() = Body::empty();
        }
        let span = Span::current();
        span.record("http.response.status_code", response.status().as_u16());
        if response.status().is_server_error() {
            span.record("otel.status_code", "ERROR");
        }
        let context = span.context();
        let otel_span = context.span();
        let ids = otel_span.span_context();
        tracing::info!(
            trace_id = ids.is_valid().then(|| field::display(ids.trace_id())),
            span_id = ids.is_valid().then(|| field::display(ids.span_id())),
            status = response.status().as_u16(),
            duration_ms = started.elapsed().as_secs_f64() * 1000.0,
            "http_request_completed"
        );
        response
    }
    .instrument(span)
    .await
}
