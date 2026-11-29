use utoipa::OpenApi;

use crate::dtos::common::ApiError;

#[derive(OpenApi)]
#[openapi(
    version = "3.1.0",
    info(title = "Miniapp Hub API", description = "多微信小程序后端的 HTTP 接口契约。"),
    components(schemas(ApiError), responses(ApiError)),
    tags(
        (name = "platform", description = "平台公共接口"),
        (name = "precision-speed", description = "Precision Speed 接口")
    )
)]
pub struct ApiDoc;
