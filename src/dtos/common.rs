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

#[derive(Clone)]
pub(crate) struct PublicApiError;

impl ApiError {
    /// 业务错误可向客户端提供稳定的错误码和经过筛选的详情。
    #[must_use]
    pub fn respond(self, status: StatusCode) -> Response {
        let mut response = (status, Json(self)).into_response();
        response.extensions_mut().insert(PublicApiError);
        response
    }
}
