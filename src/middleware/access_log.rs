use std::time::Instant;

use axum::{
    Router,
    body::Body,
    extract::{MatchedPath, Request},
    http::{Method, StatusCode, header},
    middleware::{Next, from_fn},
    response::{IntoResponse, Response},
};
use loco_rs::{
    Result,
    app::AppContext,
    controller::middleware::{
        MiddlewareLayer, logger,
        request_id::{LocoRequestId, request_id_middleware},
    },
};
use opentelemetry::trace::TraceContextExt;
use tower::{Layer, Service};
use tower_http::trace::TraceLayer;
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
    telemetry::{LogDomain, SPAN_TARGET},
};

pub(crate) struct ScopedFrameworkLog {
    config: logger::Config,
    environment: loco_rs::environment::Environment,
    /// 只挂声明的自查入口，避免通用层反向依赖具体产品的路径常量。
    policies: RoutePolicies,
}

impl ScopedFrameworkLog {
    pub(crate) fn new(ctx: &AppContext, policies: RoutePolicies) -> Self {
        Self {
            config: ctx
                .config
                .server
                .middlewares
                .logger
                .clone()
                .unwrap_or(logger::Config { enable: true }),
            environment: ctx.environment.clone(),
            policies,
        }
    }
}

impl MiddlewareLayer for ScopedFrameworkLog {
    fn name(&self) -> &'static str {
        "logger"
    }

    fn is_enabled(&self) -> bool {
        self.config.enable
    }

    fn config(&self) -> serde_json::Result<serde_json::Value> {
        logger::new(&self.config, &self.environment).config()
    }

    fn apply(&self, app: Router<AppContext>) -> Result<Router<AppContext>> {
        let environment = self.environment.clone();
        let policies = self.policies;
        Ok(app.layer(from_fn(move |mut request: Request, next: Next| {
            let environment = environment.clone();
            async move {
                // 通用跟踪会读取原始 URI 和 UA；自查只允许外层记录模板和可信请求 ID。
                if request
                    .extensions()
                    .get::<MatchedPath>()
                    .is_some_and(|path| {
                        route_policy(policies, path.as_str())
                            .is_some_and(|policy| policy.public_egress)
                    })
                {
                    return next.run(request).await;
                }
                request.extensions_mut().insert(environment.clone());
                let trace = TraceLayer::new_for_http().make_span_with(|request: &Request| {
                    let request_id = request.extensions().get::<LocoRequestId>().map_or("req-id-none", LocoRequestId::get);
                    let user_agent = request.headers().get(header::USER_AGENT).and_then(|h| h.to_str().ok()).unwrap_or_default();
                    tracing::error_span!(target: "loco_rs::controller::middleware::logger", "http-request",
                        "http.method" = %request.method(), "http.uri" = %request.uri(),
                        "http.version" = ?request.version(), "http.user_agent" = user_agent,
                        environment = %environment, request_id)
                });
                match trace.layer(next).call(request).await {
                    Ok(response) => response,
                    Err(never) => match never {},
                }
                .into_response()
            }
        })))
    }
}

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

async fn log_request(policies: RoutePolicies, mut request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let head = request.method() == Method::HEAD;
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or("unmatched", MatchedPath::as_str);
    let media = is_media_path(path);
    let route = if media { MEDIA_PATH } else { route };
    let declared = route_policy(policies, route).unwrap_or_default();
    let egress = declared.public_egress;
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
        method = %if (media && request.method() != Method::GET)
            || (egress && !matches!(*request.method(), Method::GET | Method::HEAD)) {
            "other"
        } else {
            request.method().as_str()
        }, route, request_id,
        http.response.status_code = field::Empty,
    );

    async move {
        let started = Instant::now();
        if egress {
            // 框架的 ETag 层位于内层，不应把本次连接地址变成可重验证的副本。
            request.headers_mut().remove(header::IF_NONE_MATCH);
            request.headers_mut().remove(header::IF_MODIFIED_SINCE);
        }
        let mut response = next.run(request).await;
        if egress {
            response.headers_mut().remove(header::ETAG);
            response.headers_mut().remove(header::LAST_MODIFIED);
        }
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
        crate::log_info!(
            LogDomain::HTTP,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::miniapps::{ROUTE_POLICIES, precision_speed::PUBLIC_EGRESS_PATH};
    use crate::middleware::private_file_limits::PrivateFileTimeout;
    use axum::{body::to_bytes, routing::get};
    use loco_rs::controller::middleware::timeout::TimeOut;
    use tower::ServiceExt;

    #[tokio::test]
    async fn overriding_framework_logger_excludes_only_the_egress_template() {
        use loco_rs::environment::Environment;
        let logger = ScopedFrameworkLog {
            config: logger::Config { enable: true },
            environment: Environment::Test,
            policies: ROUTE_POLICIES,
        };
        let registered = || {
            get(|env: Option<axum::Extension<Environment>>| async move {
                if env.is_some() {
                    StatusCode::OK
                } else {
                    StatusCode::NO_CONTENT
                }
            })
        };
        let routes = Router::new()
            .route(PUBLIC_EGRESS_PATH, registered())
            .route("/ordinary", registered());
        let routes = logger.apply(routes).unwrap();
        use loco_rs::app::Hooks as _;
        let config = crate::app::App::load_config(&Environment::Test)
            .await
            .unwrap();
        let ctx = AppContext::builder(Environment::Test, Default::default(), config).build();
        let routes = routes.with_state::<()>(ctx);
        for (path, status) in [
            (
                PUBLIC_EGRESS_PATH.replace("{app}", "test-app"),
                StatusCode::NO_CONTENT,
            ),
            ("/ordinary".into(), StatusCode::OK),
        ] {
            let req = Request::builder().uri(path).body(Body::empty()).unwrap();
            assert_eq!(routes.clone().oneshot(req).await.unwrap().status(), status);
        }
    }

    #[tokio::test]
    async fn public_egress_timeout_is_uncacheable_and_head_remains_empty() {
        let routes = Router::new().route(PUBLIC_EGRESS_PATH, get(std::future::pending::<()>));
        let routes = PrivateFileTimeout(TimeOut {
            enable: true,
            timeout: 1,
        })
        .apply(routes)
        .unwrap();
        let routes = AccessLog {
            policies: ROUTE_POLICIES,
        }
        .apply(routes)
        .unwrap();
        let routes = PublicEntryRequestId {
            framework_enabled: false,
            policies: ROUTE_POLICIES,
        }
        .apply(routes)
        .unwrap();
        use loco_rs::app::Hooks as _;
        let config = crate::app::App::load_config(&loco_rs::environment::Environment::Test)
            .await
            .unwrap();
        let ctx = AppContext::builder(
            loco_rs::environment::Environment::Test,
            Default::default(),
            config,
        )
        .build();
        let routes = routes.with_state::<()>(ctx);
        for method in [Method::GET, Method::HEAD] {
            let request = Request::builder()
                .method(method.clone())
                .uri(PUBLIC_EGRESS_PATH.replace("{app}", "test-app"))
                .header("x-request-id", "client-supplied")
                .body(Body::empty())
                .unwrap();
            let response = routes.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
            assert!(
                sea_orm::prelude::Uuid::parse_str(
                    response.headers()["x-request-id"].to_str().unwrap()
                )
                .is_ok()
            );
            assert!(!response.headers().contains_key(header::RETRY_AFTER));
            let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
            if method == Method::HEAD {
                assert!(bytes.is_empty());
            } else {
                let error: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(error["code"], "service_unavailable");
                assert!(error["details"].is_null());
            }
        }
    }
}
