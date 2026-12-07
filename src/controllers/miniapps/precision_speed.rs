use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, Extension, RawQuery, rejection::PathRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use loco_rs::prelude::*;

use crate::{
    dtos::common::ApiError,
    miniapps::precision_speed::{
        candidates::{CandidateError, CandidateRuntime},
        catalog::publication_gate::CandidatePublication,
        public_egress::{PublicEgress, PublicEgressError},
    },
    platform::{
        applications::Product,
        query::{self, KeyIssue},
        runtime::PlatformRuntime,
    },
};

pub const CANDIDATES_PATH: &str = "/api/v1/apps/{app}/precision-speed/candidates";
pub const PUBLIC_EGRESS_PATH: &str = "/api/v1/apps/{app}/precision-speed/public-egress";
/// 候选与公网自查共用产品门 `product_precision_speed`：应用未显式绑定本产品时两条路径都不解析。
const TAG: &str = "precision-speed-candidates";

/// 本路由对平台中间件的声明：匿名公开入口，不继承调用方请求 ID，响应不缓存，超时按不可用返回，错误统一信封化。
/// 公网自查对外报告的是本次连接的出口地址，额外要求不留可重验证副本、不记录原始 URI 和 UA。
pub fn routes() -> Routes {
    Routes::new()
        .get(CANDIDATES_PATH, candidates)
        .get(PUBLIC_EGRESS_PATH, public_egress)
}

#[utoipa::path(
    get, path = CANDIDATES_PATH, tag = TAG, operation_id = "precisionSpeed.candidates.list",
    summary = "读取当次测速候选（无需登录）",
    description = "只接受文档中的两个查询键，各键至多一次；其他键一律 422，并在 `details.issues[].key` 回显客户端原始键名。不解析认证信息。隐式 HEAD 保留状态和响应头，无正文。Hub 不代理测速流量。",
    security(()),
    params(
        ("app" = String, Path, description = "显式绑定 Precision Speed 的启用应用键"),
        ("has_system_proxy" = Option<bool>, Query, description = "已知系统代理时为 true；缺省表示未知"),
        ("use_ip_hint" = Option<bool>, Query, description = "获得用户同意时为 true；缺省为 false")
    ),
    responses(
        (status = 200, description = "同一有效发布代中按目录成员顺序返回的合格候选，最多 6 条，并按实际 WSS 目的地去重。Hub 只过滤不排序，选站由客户端完成。仅下发已获准且受支持的适配器。", body = CandidatePublication),
        (status = 400, description = "bad_request：查询语法或编码损坏", body = ApiError),
        (status = 404, description = "not_found：应用未知、停用或未绑定本产品", body = ApiError),
        (status = 422, description = "invalid_input：未知键、非字面布尔值或重复项；`details.issues[].key` 指明键名，`reason` 区分 unknown 与 invalid", body = ApiError),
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

#[derive(serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PublicEgressResponse {
    ip_address: String,
}

#[utoipa::path(
    get, path = PUBLIC_EGRESS_PATH, tag = TAG, operation_id = "precisionSpeed.publicEgress.read",
    summary = "自查当次连接的公网出口（无需登录）",
    description = "不接受查询字段：带任何查询键都返回 422，并在 `details.issues[].key` 回显键名。不解析认证信息。隐式 HEAD 执行相同校验并消耗同一配额，无正文。地址只描述 Hub 此次观测的连接，不代表设备网卡地址或可达性。",
    security(()),
    params(("app" = String, Path, description = "显式绑定 Precision Speed 的启用应用键")),
    responses(
        (status = 200, description = "可信入站观测到的规范化公网单播地址", body = PublicEgressResponse),
        (status = 400, description = "bad_request：查询语法或编码损坏", body = ApiError),
        (status = 404, description = "not_found：应用未知、停用或未绑定本产品", body = ApiError),
        (status = 405, description = "method_not_allowed：仅支持 GET 和 HEAD", body = ApiError,
            headers(("Allow" = String, description = "GET, HEAD"))),
        (status = 422, description = "invalid_input：提供了不支持的查询字段；`details.issues[].key` 逐条指明键名", body = ApiError),
        (status = 429, description = "too_many_requests：请求超出自查的独立应用级配额", body = ApiError),
        (status = 503, description = "service_unavailable：服务暂不可用，可稍后重试；本部署未观测到可信公网出口来源时同样返回该状态", body = ApiError)
    )
)]
#[debug_handler]
pub(crate) async fn public_egress(
    State(ctx): State<AppContext>,
    app: std::result::Result<Path<String>, PathRejection>,
    RawQuery(query): RawQuery,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
) -> Response {
    let Ok(Path(key)) = app else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(app) = PlatformRuntime::get(&ctx)
        .and_then(|runtime| runtime.products.resolve(&key, Product::PrecisionSpeed))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(runtime) = ctx.shared_store.get::<std::sync::Arc<PublicEgress>>() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    match runtime.read(
        app,
        query.as_deref(),
        peer.map(|Extension(ConnectInfo(peer))| peer),
        &headers,
    ) {
        Ok(ip) => Json(PublicEgressResponse {
            ip_address: ip.to_string(),
        })
        .into_response(),
        Err(PublicEgressError::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(PublicEgressError::BadRequest) => StatusCode::BAD_REQUEST.into_response(),
        Err(PublicEgressError::InvalidInput(issues)) => invalid_query(&issues),
        Err(PublicEgressError::Unavailable) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(PublicEgressError::Limited(seconds)) => limited(seconds),
    }
}

/// `429` + `Retry-After`。值只能是整秒数：客户端只认正整数秒，HTTP 日期形式会被当成没有提示。
pub(crate) fn limited(seconds: u64) -> Response {
    let mut response = StatusCode::TOO_MANY_REQUESTS.into_response();
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from(seconds));
    response
}

fn error(cause: CandidateError) -> Response {
    match cause {
        CandidateError::NotFound => StatusCode::NOT_FOUND.into_response(),
        CandidateError::BadRequest => StatusCode::BAD_REQUEST.into_response(),
        CandidateError::InvalidInput(issues) => invalid_query(&issues),
        CandidateError::Unavailable => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        CandidateError::Limited(seconds) => limited(seconds),
    }
}

/// 未知或取值不合法的查询键统一走 422，把键名交给客户端定位。
fn invalid_query(issues: &[KeyIssue]) -> Response {
    ApiError {
        code: "invalid_input".into(),
        message: "请求数据无效".into(),
        details: Some(query::details(issues)),
    }
    .respond(StatusCode::UNPROCESSABLE_ENTITY)
}
