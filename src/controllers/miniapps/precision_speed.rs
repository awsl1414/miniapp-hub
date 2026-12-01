use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, Extension, RawQuery, rejection::PathRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use loco_rs::prelude::*;

use crate::{
    dtos::common::{ApiError, RoutePolicies, RoutePolicy},
    miniapps::precision_speed::{
        candidates::{CandidateError, CandidateRuntime},
        catalog::publication_gate::CandidatePublication,
    },
    platform::{applications::Product, runtime::PlatformRuntime},
};

pub const CANDIDATES_PATH: &str = "/api/v1/apps/{app}/precision-speed/speed-tests/candidates";
const TAG: &str = "precision-speed";

/// 本路由对平台中间件的声明：匿名公开入口，不继承调用方请求 ID，响应不缓存，超时按不可用返回，错误统一信封化。
pub(crate) const ROUTE_POLICIES: RoutePolicies = &[(
    CANDIDATES_PATH,
    RoutePolicy {
        no_store: true,
        force_request_id: true,
        timeout_as_unavailable: true,
        normalize_errors: true,
    },
)];

pub fn routes() -> Routes {
    Routes::new().get(CANDIDATES_PATH, candidates)
}

#[utoipa::path(
    get, path = CANDIDATES_PATH, tag = TAG, operation_id = "listPrecisionSpeedCandidates",
    summary = "读取当次测速候选（无需登录）",
    description = "只接受文档中的两个查询键，各键至多一次。不解析认证信息。隐式 HEAD 保留状态和响应头，无正文。Hub 不代理测速流量。",
    security(()),
    params(
        ("app" = String, Path, description = "显式绑定 Precision Speed 的启用应用键"),
        ("has_system_proxy" = Option<bool>, Query, description = "已知系统代理时为 true；缺省表示未知"),
        ("use_ip_hint" = Option<bool>, Query, description = "获得用户同意时为 true；缺省为 false")
    ),
    responses(
        (status = 200, description = "同一有效发布代中有序且去重的 1 至 3 个候选。仅下发已获准且受支持的适配器。", body = CandidatePublication),
        (status = 400, description = "bad_request：查询语法或编码损坏", body = ApiError),
        (status = 404, description = "not_found：应用未知、停用或未绑定本产品", body = ApiError),
        (status = 422, description = "invalid_input：未知键、非字面布尔值或重复项", body = ApiError),
        (status = 429, description = "too_many_requests：请求超出应用级配额", body = ApiError),
        (status = 503, description = "service_unavailable：无有效发布或合格节点；无已知恢复时间", body = ApiError)
    )
)]
#[debug_handler]
pub async fn candidates(
    State(ctx): State<AppContext>,
    app: std::result::Result<Path<String>, PathRejection>,
    RawQuery(query): RawQuery,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
) -> Response {
    let Ok(Path(key)) = app else {
        return error(CandidateError::NotFound);
    };
    let Some(app) = PlatformRuntime::get(&ctx)
        .and_then(|runtime| runtime.products.resolve(&key, Product::PrecisionSpeed))
    else {
        return error(CandidateError::NotFound);
    };
    let Some(runtime) = CandidateRuntime::get(&ctx) else {
        return error(CandidateError::Unavailable);
    };
    match runtime
        .read(
            app,
            query.as_deref(),
            peer.map(|Extension(ConnectInfo(peer))| peer),
            &headers,
        )
        .await
    {
        Ok(snapshot) => Json(snapshot).into_response(),
        Err(cause) => error(cause),
    }
}

fn error(cause: CandidateError) -> Response {
    match cause {
        CandidateError::NotFound => StatusCode::NOT_FOUND.into_response(),
        CandidateError::BadRequest => StatusCode::BAD_REQUEST.into_response(),
        CandidateError::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY.into_response(),
        CandidateError::Unavailable => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        CandidateError::Limited(seconds) => {
            let mut response = StatusCode::TOO_MANY_REQUESTS.into_response();
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(seconds));
            response
        }
    }
}
