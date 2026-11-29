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
use tracing::Instrument;

use super::api_errors;
use crate::controllers::platform::miniapp_sessions::{LOGIN_PATH, ME_PATH, REVOKE_PATH};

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
    let no_store = matches!(
        (request.method(), route),
        (&Method::POST, LOGIN_PATH)
            | (&Method::GET | &Method::HEAD, ME_PATH)
            | (&Method::DELETE, REVOKE_PATH)
    );
    let request_id = request
        .extensions()
        .get::<LocoRequestId>()
        .map(LocoRequestId::get);
    let span = tracing::info_span!("http_request", method = %request.method(), route, request_id);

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
        tracing::info!(
            status = response.status().as_u16(),
            duration_ms = started.elapsed().as_secs_f64() * 1000.0,
            "http_request_completed"
        );
        response
    }
    .instrument(span)
    .await
}
