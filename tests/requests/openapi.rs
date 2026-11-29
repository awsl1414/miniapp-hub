use std::collections::BTreeSet;

use loco_rs::{app::Hooks, testing::prelude::boot_test};
use miniapp_hub::{app::App, openapi::ApiDoc};
use serde_json::{Value, json};
use serial_test::serial;
use utoipa::OpenApi;

#[tokio::test]
#[serial]
async fn openapi_matches_registered_api_routes() {
    let boot = boot_test::<App>().await.unwrap();
    let registered: BTreeSet<_> = App::routes(&boot.app_context)
        .collect()
        .into_iter()
        .filter(|route| route.uri == "/api" || route.uri.starts_with("/api/"))
        .flat_map(|route| {
            route
                .actions
                .into_iter()
                .map(move |method| (method.to_string(), route.uri.clone()))
        })
        .collect();

    let document = ApiDoc::openapi();
    let documented: BTreeSet<_> = document
        .paths
        .paths
        .iter()
        .flat_map(|(path, item)| {
            [
                ("GET", item.get.is_some()),
                ("PUT", item.put.is_some()),
                ("POST", item.post.is_some()),
                ("DELETE", item.delete.is_some()),
                ("OPTIONS", item.options.is_some()),
                ("HEAD", item.head.is_some()),
                ("PATCH", item.patch.is_some()),
                ("TRACE", item.trace.is_some()),
            ]
            .into_iter()
            .filter(|(_, present)| *present)
            .map(move |(method, _)| (method.to_owned(), path.clone()))
        })
        .collect();

    let missing: Vec<_> = registered.difference(&documented).collect();
    let stale: Vec<_> = documented.difference(&registered).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "OpenAPI 缺少的路由：{missing:?}，已失效的文档路由：{stale:?}"
    );
}

#[test]
fn documents_session_input_bearer_and_every_public_result() {
    let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
    let components = &spec["components"];
    let schema = &components["schemas"]["LoginRequest"];
    assert_eq!(schema["required"], json!(["code"]));
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(schema["properties"].as_object().unwrap().len(), 1);
    assert_eq!(schema["properties"]["code"]["type"], "string");
    assert_eq!(schema["properties"]["code"]["minLength"], 1);
    assert_eq!(schema["properties"]["code"]["maxLength"], 256);
    assert!(
        schema["properties"]["code"]["description"]
            .as_str()
            .unwrap()
            .contains("UTF-8 字节")
    );
    assert_eq!(
        components["securitySchemes"]["sessionBearer"],
        json!({"type":"http", "scheme":"bearer"})
    );
    assert_eq!(
        components["schemas"]["TokenType"]["enum"],
        json!(["Bearer"])
    );
    assert_eq!(
        components["schemas"]["SessionUser"]["properties"]["id"]["format"],
        "uuid"
    );
    assert_eq!(
        components["schemas"]["LoginResponse"]["properties"]["expires_at"]["format"],
        "date-time"
    );

    let login = &spec["paths"]["/api/v1/apps/{app}/sessions"]["post"];
    let me = &spec["paths"]["/api/v1/apps/{app}/me"]["get"];
    let revoke = &spec["paths"]["/api/v1/apps/{app}/sessions/current"]["delete"];
    assert!(login.get("security").is_none());
    assert_eq!(login["requestBody"]["required"], true);
    assert_eq!(
        login["requestBody"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/LoginRequest"
    );
    for authenticated in [me, revoke] {
        assert_eq!(authenticated["security"], json!([{"sessionBearer": []}]));
        assert!(authenticated.get("requestBody").is_none());
    }
    assert!(revoke["responses"]["204"].get("content").is_none());
    let login_errors = [
        ("400", "bad_request / invalid_login_code"),
        ("403", "login_blocked"),
        ("413", "payload_too_large"),
        ("415", "unsupported_media_type"),
        ("422", "invalid_input"),
        ("429", "too_many_requests"),
        ("502", "bad_gateway"),
        ("503", "service_unavailable"),
        ("504", "gateway_timeout"),
    ];
    for (operation, success, errors) in [
        (login, "201", login_errors.as_slice()),
        (me, "200", &[("401", "unauthorized")]),
        (revoke, "204", &[("401", "unauthorized")]),
    ] {
        let path_param = &operation["parameters"][0];
        assert_eq!(path_param["name"], "app");
        assert_eq!(path_param["required"], true);
        assert_eq!(path_param["schema"]["maxLength"], 63);
        assert_eq!(
            path_param["schema"]["pattern"],
            "^[a-z0-9]+(?:-[a-z0-9]+)*$"
        );
        let responses = operation["responses"].as_object().unwrap();
        assert_eq!(responses.len(), errors.len() + 4);
        assert!(responses.contains_key(success));
        for (status, code) in errors.iter().copied().chain([
            ("404", "not_found"),
            ("408", "request_timeout"),
            ("500", "internal_error"),
        ]) {
            let response = &responses[status];
            assert_eq!(response["description"], code);
            assert_eq!(
                response["content"]["application/json"]["schema"]["$ref"],
                "#/components/schemas/ApiError"
            );
        }
        for (status, response) in responses {
            let headers = &response["headers"];
            assert_eq!(
                headers["Cache-Control"]["schema"]["enum"],
                json!(["no-store"])
            );
            assert_eq!(headers["x-request-id"]["schema"]["type"], "string");
            assert_eq!(
                headers
                    .get("WWW-Authenticate")
                    .and_then(|h| h["schema"]["enum"][0].as_str()),
                (status == "401").then_some("Bearer")
            );
            assert_eq!(
                headers.get("Retry-After").is_some_and(Value::is_object),
                matches!(status.as_str(), "429" | "503")
            );
        }
    }
}
