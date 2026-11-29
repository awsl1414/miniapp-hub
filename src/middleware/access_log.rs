use std::time::Instant;

use axum::{
    Router,
    extract::{MatchedPath, Request},
    http::Method,
    middleware::{Next, from_fn},
    response::Response,
};
use loco_rs::{
    Result,
    app::AppContext,
    controller::middleware::{MiddlewareLayer, request_id::LocoRequestId},
};
use opentelemetry::trace::TraceContextExt;
use tracing::{Instrument, Span, field};
use tracing_opentelemetry::OpenTelemetrySpanExt;

use super::api_errors;
use crate::{
    controllers::platform::{
        miniapp_sessions::{LOGIN_PATH, ME_PATH, REVOKE_PATH},
        profile_privacy::{CONSENTS_PATH, DATA_PATH, NOTICE_PATH, PROFILE_PATH, PURPOSE_PATH},
    },
    telemetry::SPAN_TARGET,
};

pub(crate) struct AccessLog;

impl MiddlewareLayer for AccessLog {
    fn name(&self) -> &'static str {
        "access_log"
    }

    fn config(&self) -> serde_json::Result<serde_json::Value> {
        Ok(serde_json::json!({}))
    }

    fn apply(&self, app: Router<AppContext>) -> Result<Router<AppContext>> {
        Ok(app.layer(from_fn(log_request)))
    }
}

async fn log_request(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let normalize_error =
        (path == "/api" || path.starts_with("/api/")) && request.method() != Method::HEAD;
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or("unmatched", MatchedPath::as_str);
    let no_store = super::private_file_limits::is_upload(&request)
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
        method = %request.method(), route, request_id,
        http.response.status_code = field::Empty,
    );

    async move {
        let started = Instant::now();
        let mut response = next.run(request).await;
        if normalize_error {
            response = api_errors::normalize(response);
        }
        if no_store {
            response.headers_mut().insert(
                axum::http::header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static("no-store"),
            );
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
