use std::time::Duration;

use axum::{
    Router,
    extract::{MatchedPath, Request},
    http::{Method, StatusCode},
    response::IntoResponse,
};
use loco_rs::{
    Result,
    app::AppContext,
    controller::middleware::{MiddlewareLayer, timeout::TimeOut},
};
use tower::{Layer, ServiceExt};
use tower_http::timeout::TimeoutLayer;

use crate::controllers::platform::private_files::FILE_PATH;

/// 字节上传是唯一吃 60 秒预算的请求：multer 表单带整张图，不能用普通读写的全局超时。
/// 小程序通道用 POST（`wx.uploadFile` 固定 multipart POST），与 PUT 共用同一个 handler，
/// 因此两者都必须拿到同一预算，否则小程序上传会落到全局超时。
pub(crate) fn is_upload(request: &Request) -> bool {
    matches!(*request.method(), Method::PUT | Method::POST)
        && request
            .extensions()
            .get::<MatchedPath>()
            .is_some_and(|path| path.as_str() == FILE_PATH)
}

pub(crate) struct PrivateFileTimeout(pub TimeOut);

impl MiddlewareLayer for PrivateFileTimeout {
    fn name(&self) -> &'static str {
        "timeout_request"
    }

    fn config(&self) -> serde_json::Result<serde_json::Value> {
        self.0.config()
    }

    fn apply(&self, app: Router<AppContext>) -> Result<Router<AppContext>> {
        let global = self.0.clone();
        Ok(app.layer(tower::layer::layer_fn(
            move |inner: axum::routing::Route| {
                let global = global.clone();
                tower::service_fn(move |req: Request| {
                    let inner = inner.clone();
                    let global = global.clone();
                    async move {
                        if is_upload(&req) {
                            return match tokio::time::timeout(
                                Duration::from_secs(60),
                                inner.oneshot(req),
                            )
                            .await
                            {
                                Ok(result) => result,
                                Err(_) => Ok(StatusCode::SERVICE_UNAVAILABLE.into_response()),
                            };
                        }
                        if crate::controllers::webhooks::wechat_media_read::is_media_path(
                            req.uri().path(),
                        ) {
                            return inner.oneshot(req).await;
                        }
                        if global.enable {
                            TimeoutLayer::with_status_code(
                                StatusCode::REQUEST_TIMEOUT,
                                Duration::from_millis(global.timeout),
                            )
                            .layer(inner)
                            .oneshot(req)
                            .await
                        } else {
                            inner.oneshot(req).await
                        }
                    }
                })
            },
        )))
    }
}
