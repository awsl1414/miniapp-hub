use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use loco_rs::model::query::PageResponse;
use ts_rs::TS;

/// 分页字段与 Loco 的 `PagerMeta` 一致，客户端即可共用一种分页协议。
#[derive(serde::Serialize, serde::Deserialize, TS, utoipa::ToSchema)]
pub struct Page<T: TS> {
    pub items: Vec<T>,
    #[ts(type = "number")]
    pub page: u64,
    #[ts(type = "number")]
    pub page_size: u64,
    #[ts(type = "number")]
    pub total_pages: u64,
    #[ts(type = "number")]
    pub total_items: u64,
}

impl<T: TS> Page<T> {
    /// 从查询结果映射 DTO，避免在接口中直接序列化数据库实体。
    pub fn from_query<M>(res: PageResponse<M>) -> Self
    where
        T: From<M>,
    {
        Self {
            items: res.page.into_iter().map(T::from).collect(),
            page: res.meta.page,
            page_size: res.meta.page_size,
            total_pages: res.meta.total_pages,
            total_items: res.meta.total_items,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, TS, utoipa::ToSchema, utoipa::ToResponse)]
#[response(
    description = "API 请求失败",
    headers(("x-request-id" = String, description = "用于关联请求日志的标识")),
    examples(("not_found" = (summary = "HTTP 404", value = json!({
        "code": "not_found",
        "message": "接口或资源不存在",
        "details": null
    }))))
)]
pub struct ApiError {
    pub code: String,
    pub message: String,
    #[ts(type = "unknown")]
    pub details: Option<serde_json::Value>,
}

/// 当前应用实际装配的能力与模块。
///
/// `capabilities` 是分组 `x-gate` 符号，`modules` 是 URL 第一段；两者都不含能力内容、
/// 密钥引用名或配置值，客户端只用它决定渲染哪些入口。
#[derive(serde::Serialize, TS, utoipa::ToSchema)]
pub struct Capabilities {
    pub app: String,
    pub product: Option<String>,
    pub capabilities: Vec<String>,
    pub modules: Vec<String>,
}

/// 私有文件的上传预留。
///
/// `uploadId` 是密码学随机的槽标识：它既是对象标识，也是 `PUT`/`GET` 的路径参数；
/// 读写仍受会话与应用归属校验，跨应用一律 `404`。
#[derive(serde::Serialize, TS, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileReservation {
    pub upload_id: String,
    pub upload_url: String,
    /// 上传表单凭据：随 `upload_url` 的 multipart 提交，与服务端记录的摘要比对。
    /// 它只证明「有权写入这个槽」，读取仍要有效的本人会话。
    pub upload_grant: String,
    #[ts(type = "number")]
    pub expires_at_ms: i64,
}

#[derive(Clone)]
pub(crate) struct PublicApiError;

/// 领域错误可以公开给客户端的详情。
///
/// 中间件只按此标记取值并写入 `ApiError::details`，不认识各领域自己的错误类型。
#[derive(Clone)]
pub(crate) struct SafeDetails(pub(crate) serde_json::Value);

/// 路由声明的 HTTP 策略。
///
/// 产品路由在自己的控制器里声明，平台中间件只按匹配到的路由读取，避免通用层反向依赖具体产品。
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RoutePolicy {
    /// 响应一律不缓存。
    pub(crate) no_store: bool,
    /// 公开入口不继承调用方的 `x-request-id`，缺失时由平台补发。
    pub(crate) force_request_id: bool,
    /// 处理超时按依赖不可用返回，不暴露内部等待。
    pub(crate) timeout_as_unavailable: bool,
    /// 错误响应归一为公共错误信封，HEAD 也不得重新带回正文。
    pub(crate) normalize_errors: bool,
    /// 公网自查入口：不得留下可重验证的缓存副本，通用框架日志也不得记录原始 URI 和 UA。
    pub(crate) public_egress: bool,
}

/// 路由策略声明表，每项为「匹配到的路由模板」和对应策略。
pub(crate) type RoutePolicies = &'static [(&'static str, RoutePolicy)];

/// 按匹配到的路由模板查声明；未声明即平台默认行为。
pub(crate) fn route_policy(policies: RoutePolicies, route: &str) -> Option<RoutePolicy> {
    policies
        .iter()
        .find(|(path, _)| *path == route)
        .map(|(_, policy)| *policy)
}

impl ApiError {
    /// 业务错误可向客户端提供稳定的错误码和经过筛选的详情。
    #[must_use]
    pub fn respond(self, status: StatusCode) -> Response {
        let mut response = (status, Json(self)).into_response();
        response.extensions_mut().insert(PublicApiError);
        response
    }
}
