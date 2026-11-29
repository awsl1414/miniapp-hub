use utoipa::openapi::{
    Content, Ref, Response, ResponseBuilder,
    header::HeaderBuilder,
    path::Operation,
    schema::{ObjectBuilder, SchemaType, Type},
    security::{Http, HttpAuthScheme, SecurityScheme},
};
use utoipa::{Modify, OpenApi};

use crate::{controllers::platform::miniapp_sessions, dtos::common::ApiError};

#[derive(OpenApi)]
#[openapi(
    version = "3.1.0",
    info(title = "Miniapp Hub API", description = "多微信小程序后端的 HTTP 接口契约。"),
    paths(miniapp_sessions::create, miniapp_sessions::me, miniapp_sessions::revoke),
    components(schemas(ApiError), responses(ApiError)),
    modifiers(&SessionContract),
    tags(
        (name = "platform", description = "平台公共接口"),
        (name = "precision-speed", description = "Precision Speed 接口")
    )
)]
pub struct ApiDoc;

struct SessionContract;

impl Modify for SessionContract {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
        api.components.get_or_insert_default().add_security_scheme(
            "sessionBearer",
            SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)),
        );
        for (path, operation) in &mut api.paths.paths {
            if path == miniapp_sessions::LOGIN_PATH
                && let Some(login) = &mut operation.post
            {
                session_operation(
                    login,
                    &[
                        ("400", "bad_request / invalid_login_code"),
                        ("403", "login_blocked"),
                        ("413", "payload_too_large"),
                        ("415", "unsupported_media_type"),
                        ("422", "invalid_input"),
                        ("429", "too_many_requests"),
                        ("502", "bad_gateway"),
                        ("503", "service_unavailable"),
                        ("504", "gateway_timeout"),
                    ],
                );
            } else if path == miniapp_sessions::ME_PATH
                && let Some(me) = &mut operation.get
            {
                session_operation(me, &[("401", "unauthorized")]);
            } else if path == miniapp_sessions::REVOKE_PATH
                && let Some(revoke) = &mut operation.delete
            {
                session_operation(revoke, &[("401", "unauthorized")]);
            }
        }
    }
}

fn session_operation(operation: &mut Operation, errors: &[(&str, &str)]) {
    for (status, codes) in errors.iter().copied().chain([
        ("404", "not_found"),
        ("408", "request_timeout"),
        ("500", "internal_error"),
    ]) {
        let mut builder = ResponseBuilder::new().description(codes).content(
            "application/json",
            Content::new(Some(Ref::from_schema_name("ApiError"))),
        );
        if status == "401" {
            builder = builder.header("WWW-Authenticate", header("Bearer", Some("Bearer")));
        }
        if status == "429" || status == "503" {
            builder = builder.header("Retry-After", retry_after(status));
        }
        operation
            .responses
            .responses
            .insert(status.into(), builder.build().into());
    }
    for response in operation.responses.responses.values_mut() {
        if let utoipa::openapi::RefOr::T(Response { headers, .. }) = response {
            headers.insert(
                "Cache-Control".into(),
                header("不缓存响应", Some("no-store")).into(),
            );
            headers.insert(
                "x-request-id".into(),
                header("用于关联请求日志的标识", None).into(),
            );
        }
    }
}

fn retry_after(status: &str) -> utoipa::openapi::Header {
    let schema = ObjectBuilder::new().schema_type(SchemaType::Type(Type::Integer));
    let (description, schema) = if status == "429" {
        ("重试前等待秒数，至少 1 秒", schema.minimum(Some(1)))
    } else {
        ("仅微信明确限流时返回 60 秒", schema.enum_values(Some([60])))
    };
    HeaderBuilder::new()
        .description(Some(description))
        .schema(Some(schema))
        .build()
}

fn header(description: &str, value: Option<&str>) -> utoipa::openapi::Header {
    let mut schema = ObjectBuilder::new().schema_type(SchemaType::Type(Type::String));
    if let Some(value) = value {
        schema = schema.enum_values(Some([value]));
    }
    HeaderBuilder::new()
        .description(Some(description))
        .schema(Some(schema))
        .build()
}
