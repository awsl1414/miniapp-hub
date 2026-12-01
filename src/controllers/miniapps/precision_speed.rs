use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, Extension, RawQuery, rejection::PathRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use loco_rs::prelude::*;

use crate::{
    dtos::common::{ApiError, RoutePolicies, RoutePolicy},
    miniapps::precision_speed::{candidates::CandidateError, catalog::CandidateSnapshot},
    platform::runtime::PlatformRuntime,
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
    Routes::new().add(CANDIDATES_PATH, get(candidates))
}

#[utoipa::path(
    get, path = CANDIDATES_PATH, tag = TAG,
    summary = "读取当次测速候选（无需登录）",
    description = "只接受文档中的三个查询键，各键至多一次。Hub 不代理客户端测速流量。",
    security(()),
    params(
        ("app" = String, Path, description = "已启用候选能力的小程序键"),
        ("network_type" = Option<String>, Query, description = "网络类型，默认为 unknown"),
        ("has_system_proxy" = Option<bool>, Query, description = "已知系统代理时为 true；缺省表示未知"),
        ("use_ip_hint" = Option<bool>, Query, description = "获得用户同意时为 true；缺省为 false")
    ),
    responses(
        (status = 200, description = "同一批准健康快照中有序且去重的 1 至 3 个候选", body = CandidateSnapshot),
        (status = 404, description = "应用未知、停用或未开放此能力", body = ApiError),
        (status = 422, description = "查询键、值、编码或重复项无效", body = ApiError),
        (status = 429, description = "请求超出应用级配额", body = ApiError, headers(("Retry-After" = u64, description = "等待秒数，正整数"))),
        (status = 503, description = "无可用节点或目录读取不可用；无已知恢复时间", body = ApiError)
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
    let Ok(Path(app)) = app else {
        return error(CandidateError::NotFound);
    };
    let Some(runtime) = PlatformRuntime::get(&ctx) else {
        return error(CandidateError::NotFound);
    };
    match runtime
        .speed_test_candidates
        .read(
            &ctx.db,
            &app,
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
