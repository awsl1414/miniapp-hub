use axum::{
    Json,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};

use crate::dtos::common::{ApiError, PublicApiError, SafeDetails};

pub(super) fn normalize(response: Response) -> Response {
    let status = response.status();
    if !status.is_server_error()
        && (!status.is_client_error() || response.extensions().get::<PublicApiError>().is_some())
    {
        return response;
    }

    let (code, message) = match status {
        StatusCode::BAD_REQUEST => ("bad_request", "请求格式错误"),
        StatusCode::UNAUTHORIZED => ("unauthorized", "请先登录"),
        StatusCode::FORBIDDEN => ("forbidden", "无权执行此操作"),
        StatusCode::NOT_FOUND => ("not_found", "接口或资源不存在"),
        StatusCode::METHOD_NOT_ALLOWED => ("method_not_allowed", "接口不支持此请求方法"),
        StatusCode::REQUEST_TIMEOUT => ("request_timeout", "请求处理超时"),
        StatusCode::CONFLICT => ("conflict", "请求与当前资源状态冲突"),
        StatusCode::PAYLOAD_TOO_LARGE => ("payload_too_large", "请求体过大"),
        StatusCode::UNSUPPORTED_MEDIA_TYPE => ("unsupported_media_type", "不支持此请求格式"),
        StatusCode::UNPROCESSABLE_ENTITY => ("invalid_input", "请求数据无效"),
        StatusCode::TOO_MANY_REQUESTS => ("too_many_requests", "请求过于频繁"),
        // 未接线的能力必须如实说未实现，不能落到「服务处理失败」这种笼统表述。
        StatusCode::NOT_IMPLEMENTED => ("not_implemented", "该能力尚未实现"),
        StatusCode::BAD_GATEWAY => ("bad_gateway", "依赖服务响应异常"),
        StatusCode::SERVICE_UNAVAILABLE => ("service_unavailable", "服务暂不可用"),
        StatusCode::GATEWAY_TIMEOUT => ("gateway_timeout", "依赖服务响应超时"),
        _ if status.is_server_error() => ("internal_error", "服务处理失败"),
        _ => ("request_failed", "请求未完成"),
    };

    let (mut parts, _) = response.into_parts();
    // 领域错误只通过平台标记携带可公开详情，通用层不认识具体产品的错误类型。
    // 501 也要转发：能力未交付时必须回显 `issues[]`，否则客户端不知道哪个字段没交付。
    let details = if matches!(
        status,
        StatusCode::SERVICE_UNAVAILABLE | StatusCode::NOT_IMPLEMENTED
    ) {
        parts
            .extensions
            .remove::<SafeDetails>()
            .map(|details| details.0)
    } else {
        None
    };
    let (json, body) = Json(ApiError {
        code: code.into(),
        message: message.into(),
        details,
    })
    .into_response()
    .into_parts();

    // 替换正文后，保留 Allow、Retry-After 等协议头，清除旧正文的描述信息。
    for name in [
        header::CONTENT_LENGTH,
        header::CONTENT_ENCODING,
        header::CONTENT_TYPE,
        header::ETAG,
    ] {
        parts.headers.remove(name);
    }
    parts.headers.extend(json.headers);
    Response::from_parts(parts, body)
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;

    use super::*;

    #[tokio::test]
    async fn server_error_hides_internal_details_and_preserves_retry_header() {
        let mut response = (StatusCode::SERVICE_UNAVAILABLE, "internal diagnostic").into_response();
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, "30".parse().unwrap());
        let response = normalize(response);

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()[header::RETRY_AFTER], "30");
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
        let error: ApiError = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(error.code, "service_unavailable");
        assert_eq!(error.details, None);
        assert!(!String::from_utf8_lossy(&bytes).contains("internal diagnostic"));
    }

    #[tokio::test]
    async fn safe_details_marker_is_forwarded_on_service_unavailable() {
        let mut response = (StatusCode::SERVICE_UNAVAILABLE, "internal diagnostic").into_response();
        response.extensions_mut().insert(SafeDetails(
            serde_json::json!({"kind": "domain_marker", "items": [1]}),
        ));
        let response = normalize(response);

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
        let error: ApiError = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(error.code, "service_unavailable");
        assert_eq!(
            error.details,
            Some(serde_json::json!({"kind": "domain_marker", "items": [1]}))
        );
        assert!(!String::from_utf8_lossy(&bytes).contains("internal diagnostic"));
    }

    #[tokio::test]
    async fn safe_details_marker_is_forwarded_on_not_implemented() {
        let mut response = (StatusCode::NOT_IMPLEMENTED, "internal diagnostic").into_response();
        response
            .extensions_mut()
            .insert(SafeDetails(serde_json::json!(
                {"issues": [{"field": "scoreReport", "reason": "unsupported"}]}
            )));
        let response = normalize(response);

        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
        let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
        let error: ApiError = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(error.code, "not_implemented");
        assert_eq!(
            error.details,
            Some(serde_json::json!(
                {"issues": [{"field": "scoreReport", "reason": "unsupported"}]}
            ))
        );
        assert!(!String::from_utf8_lossy(&bytes).contains("internal diagnostic"));
    }

    #[tokio::test]
    async fn explicit_business_error_keeps_its_public_code() {
        let response = normalize(
            ApiError {
                code: "application_disabled".into(),
                message: "小程序未启用".into(),
                details: None,
            }
            .respond(StatusCode::FORBIDDEN),
        );
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
        let error: ApiError = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(error.code, "application_disabled");
    }
}
