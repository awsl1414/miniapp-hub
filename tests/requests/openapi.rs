use std::collections::BTreeSet;

use axum::http::{Method, StatusCode, header};
use loco_rs::{TestServer, app::Hooks};
use miniapp_hub::{
    app::App, controllers::webhooks::wechat_callback,
    miniapps::precision_speed::community::Community, openapi::ApiDoc,
    platform::applications::AppId,
};
use sea_orm::prelude::Uuid;
use std::{sync::Arc, time::Duration};

#[path = "../fixtures/precision_speed/community/text/review.rs"]
mod review;
use serde_json::{Value, json};
use serial_test::serial;
use utoipa::OpenApi;

#[tokio::test]
#[serial]
async fn openapi_matches_registered_api_and_callback_routes() {
    let boot = crate::common::boot(sea_orm::DatabaseConnection::default())
        .await
        .unwrap();
    assert!(
        App::routes(&boot.app_context)
            .collect()
            .iter()
            .all(|route| !route.uri.contains("/community/"))
    );
    let app = AppId::new(Uuid::from_u128(1)).unwrap();
    boot.app_context
        .shared_store
        .insert(Arc::new(Community::controlled(
            [app],
            Arc::new(|| 0),
            [1; 32],
            Arc::new(review::Reviewer::default()),
            Duration::from_millis(100),
        )));
    use miniapp_hub::controllers::webhooks::wechat_media_read;
    let routes = App::routes(&boot.app_context).collect();
    assert_eq!(
        routes
            .iter()
            .filter(|r| r.uri == wechat_media_read::PATH)
            .count(),
        1
    );
    let registered: BTreeSet<_> = routes
        .into_iter()
        .filter(|route| {
            route.uri == "/api"
                || route.uri.starts_with("/api/")
                || route.uri == wechat_callback::PATH
        })
        .flat_map(|route| {
            route
                .actions
                .into_iter()
                .map(move |method| (method.to_string(), route.uri.clone()))
        })
        .collect();

    let document = ApiDoc::openapi();
    assert!(
        !document
            .paths
            .paths
            .keys()
            .any(|path| path.starts_with("/internal/"))
    );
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

    let exported = serde_json::to_value(&document).unwrap();
    let operations = exported["paths"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|path| path.as_object().unwrap().values())
        .filter_map(|op| op["tags"].as_array());
    let used: BTreeSet<_> = operations
        .flatten()
        .map(|tag| tag.as_str().unwrap())
        .collect();
    let tags: BTreeSet<_> = exported["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tag| tag["name"].as_str().unwrap())
        .collect();
    assert_eq!(tags, used, "所有展示分组都须包含实际操作");
    let missing: Vec<_> = registered.difference(&documented).collect();
    let stale: Vec<_> = documented.difference(&registered).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "OpenAPI 缺少的路由：{missing:?}，已失效的文档路由：{stale:?}"
    );
}

#[test]
fn documents_candidates_as_anonymous_with_conditional_retry_headers() {
    use miniapp_hub::controllers::miniapps::precision_speed::CANDIDATES_PATH;
    let value = serde_json::to_value(ApiDoc::openapi()).unwrap();
    let path = &value["paths"][CANDIDATES_PATH];
    let get = &path["get"];
    assert!(path.get("head").is_none());
    assert_eq!(get["security"], json!([{}]));
    assert_eq!(get["tags"], json!(["precision-speed"]));
    for status in ["200", "404", "422", "429", "503"] {
        let headers = &get["responses"][status]["headers"];
        assert!(headers.get("Cache-Control").is_some());
        assert!(headers.get("x-request-id").is_some());
        assert_eq!(headers.get("Retry-After").is_some(), status == "429");
    }
}

#[test]
fn documents_upload_as_write_only_multipart() {
    let doc = serde_json::to_value(ApiDoc::openapi()).unwrap();
    let path = miniapp_hub::controllers::platform::private_files::UPLOAD_PATH;
    let item = &doc["paths"][path];
    assert!(item.get("get").is_none());
    let op = &item["post"];
    assert!(op.get("security").is_none());
    assert_eq!(
        op["requestBody"]["content"]["multipart/form-data"]["schema"]["$ref"],
        "#/components/schemas/UploadMultipart"
    );
    let schema = &doc["components"]["schemas"]["UploadMultipart"];
    assert_eq!(schema["required"], json!(["uploadGrant", "file"]));
    assert_eq!(schema["properties"]["file"]["format"], "binary");
    assert_eq!(schema["properties"]["uploadGrant"]["maxLength"], 6144);
    assert!(op["responses"]["204"].get("content").is_none());
    for code in ["404", "409", "413", "422", "503"] {
        assert!(op["responses"][code]["content"]["application/json"].is_object());
    }
}

#[test]
fn documents_wechat_callback_wire_contract() {
    let doc = serde_json::to_value(ApiDoc::openapi()).unwrap();
    let callback = &doc["paths"][wechat_callback::PATH];
    for method in ["get", "post"] {
        let op = &callback[method];
        assert_eq!(op["security"], json!([{}]));
        let responses = &op["responses"];
        assert_eq!(
            responses["200"]["content"]["text/plain"]["schema"]["type"],
            "string"
        );
        for status in ["400", "403", "404", "408", "413", "503"] {
            assert!(responses[status].is_object());
            assert!(responses[status].get("content").is_none());
        }
    }
    assert_eq!(
        callback["post"]["responses"]["200"]["content"]["text/plain"]["example"],
        "success"
    );
    assert!(callback["post"]["requestBody"]["content"]["application/json"].is_object());
}

#[test]
fn documents_community_scope_mutations_and_private_confirmation() {
    let spec = serde_json::to_value(ApiDoc::openapi()).unwrap();
    let path = |suffix: &str| format!("/api/v1/apps/{{app}}/community{suffix}");
    let paths = &spec["paths"];
    let feed = &paths[path("/posts")]["get"];
    assert_eq!(feed["security"], json!([{}, {"sessionBearer": []}]));
    assert!(feed["responses"].get("401").is_none());
    let submit = &paths[path("/posts")]["post"];
    let revoke = &paths[path("/posts/{postId}")]["delete"];
    let context = &paths[path("/me/context")]["get"];
    let report = &paths[path("/reports")]["post"];
    let queue = &paths[path("/moderation/reports")]["get"];
    let detail = &paths[path("/moderation/reports/{reportId}")]["get"];
    let resolve = &paths[path("/moderation/reports/{reportId}/resolution")]["post"];
    for operation in [report, queue, detail, resolve] {
        assert_eq!(
            operation["responses"]["403"]["headers"]["Cache-Control"]["schema"]["enum"],
            json!(["no-store"])
        );
    }
    for operation in [submit, revoke, context, report, queue, detail, resolve] {
        assert_eq!(operation["security"], json!([{"sessionBearer": []}]));
        let auth = &operation["responses"]["401"];
        assert_eq!(
            auth["headers"]["WWW-Authenticate"]["schema"]["enum"],
            json!(["Bearer"])
        );
    }
    for operation in [submit, revoke, report, resolve] {
        let parameters = operation["parameters"].as_array().unwrap();
        for name in ["Idempotency-Key", "X-Mutation-Started-At-Ms"] {
            assert!(
                parameters
                    .iter()
                    .any(|p| p["name"] == name && p["in"] == "header" && p["required"] == true)
            );
        }
    }
    assert!(revoke.get("requestBody").is_none());
    for status in ["200", "201", "202", "409", "422", "503"] {
        let response = &submit["responses"][status];
        assert_eq!(
            response["headers"]["Cache-Control"]["schema"]["enum"],
            json!(["no-store"])
        );
    }
    assert!(
        submit["responses"]["503"]["description"]
            .as_str()
            .unwrap()
            .contains("review_unavailable")
    );
    let schemas = &spec["components"]["schemas"];
    assert_eq!(schemas["CreatePost"]["additionalProperties"], false);
    assert_eq!(
        schemas["CreatePost"]["properties"]["imageIds"]["maxItems"],
        0
    );
    assert_eq!(
        schemas["Context"]["properties"]["nickname"]["type"],
        json!(["string", "null"])
    );
    assert!(schemas["PostSummary"]["properties"].get("userId").is_none());
}

#[tokio::test]
#[serial]
async fn profile_data_replaces_retired_path_in_standard_router() {
    let boot = crate::common::boot(sea_orm::DatabaseConnection::default())
        .await
        .unwrap();
    let current = "/api/v1/apps/{app}/me/profile-data";
    let retired = "/api/v1/apps/{app}/me/personal-data";
    let routes = App::routes(&boot.app_context).collect();
    assert!(routes.iter().all(|route| route.uri != retired));
    let server = TestServer::builder()
        .mock_transport()
        .build(boot.router.unwrap())
        .unwrap();
    for method in [Method::GET, Method::DELETE] {
        assert!(routes.iter().any(|route| {
            route.uri == current && route.actions.iter().any(|action| action == method.as_str())
        }));
        let retired = server
            .method(method.clone(), "/api/v1/apps/example/me/personal-data")
            .add_header("X-Confirm-Erase", "profile-privacy")
            .await;
        assert_eq!(retired.status_code(), StatusCode::NOT_FOUND);
        assert!(!retired.headers().contains_key(header::LOCATION));
        let disabled = server
            .method(method, "/api/v1/apps/example/me/profile-data")
            .await;
        assert_eq!(disabled.status_code(), StatusCode::NOT_FOUND);
        assert_eq!(disabled.headers()[header::CACHE_CONTROL], "no-store");
    }
}

#[test]
fn documents_profile_privacy_scope_and_erasure() {
    let doc = serde_json::to_value(ApiDoc::openapi()).unwrap();
    let path = |suffix: &str| format!("/api/v1/apps/{{app}}/{suffix}");
    let paths = &doc["paths"];
    let schemas = &doc["components"]["schemas"];
    assert_eq!(
        schemas["PatchProfile"]["required"],
        json!(["expectedRevision", "nickname"])
    );
    assert_eq!(schemas["PatchProfile"]["additionalProperties"], false);
    assert_eq!(schemas["GrantConsent"]["additionalProperties"], false);
    assert_eq!(
        schemas["PersonalData"]["properties"]["phone"]["$ref"],
        "#/components/schemas/PhoneCopy"
    );
    assert_eq!(
        schemas["PersonalData"]["required"],
        json!(["profile", "consents"])
    );
    let fields = schemas["Profile"]["properties"].as_object().unwrap();
    assert_eq!(fields.len(), 3);
    assert_eq!(fields["avatar"]["$ref"], "#/components/schemas/Avatar");
    assert_eq!(
        schemas["Profile"]["required"],
        json!(["revision", "nickname"])
    );
    let avatar = &paths[path("me/profile/avatar")];
    let read = &avatar["get"];
    assert_eq!(read["security"], json!([{"sessionBearer": []}]));
    assert!(
        read["responses"]["200"]["content"]
            .get("image/jpeg")
            .is_some()
    );
    assert!(
        read["responses"]["200"]["content"]
            .get("image/png")
            .is_some()
    );
    assert!(read["responses"].get("416").is_some());
    assert!(avatar["head"]["responses"]["405"].get("content").is_none());
    assert_eq!(schemas["VerifyPhone"]["additionalProperties"], false);
    assert_eq!(schemas["VerifyPhone"]["required"], json!(["code"]));
    assert_eq!(
        schemas["MaskedPhone"]["properties"]
            .as_object()
            .unwrap()
            .len(),
        2
    );
    let verify = &paths[path("me/phone-verifications")]["post"];
    let unlink = &paths[path("me/phone")]["delete"];
    assert!(
        verify["responses"]["503"]["headers"]
            .get("Retry-After")
            .is_none()
    );
    assert!(unlink["responses"]["204"].get("content").is_none());
    let notice = &paths[path("privacy-notice")]["get"];
    assert!(notice.get("security").is_none());
    assert!(notice["responses"].get("401").is_none());
    let profile = &paths[path("me/profile")];
    let consents = &paths[path("me/privacy-consents")];
    assert!(paths.get(path("me/personal-data")).is_none());
    let data = &paths[path("me/profile-data")];
    let purpose = &paths[path("me/privacy-consents/{purpose}")]["delete"];
    for op in [
        &profile["get"],
        &profile["patch"],
        &consents["get"],
        &consents["post"],
        purpose,
        &data["get"],
        &data["delete"],
        verify,
        unlink,
    ] {
        assert_eq!(op["security"], json!([{"sessionBearer": []}]));
        assert_eq!(
            op["responses"]["401"]["headers"]["WWW-Authenticate"]["schema"]["enum"],
            json!(["Bearer"])
        );
        for response in op["responses"].as_object().unwrap().values() {
            assert_eq!(
                response["headers"]["Cache-Control"]["schema"]["enum"],
                json!(["no-store"])
            );
        }
    }
    for op in [&consents["post"], purpose, &data["delete"]] {
        assert!(op["responses"]["204"].get("content").is_none());
    }
    assert!(data["delete"].get("requestBody").is_none());
    assert!(
        data["delete"]["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "X-Confirm-Erase"
                && p["required"] == true
                && p["schema"]["pattern"] == "^profile-privacy$")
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
