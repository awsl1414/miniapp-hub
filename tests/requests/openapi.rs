use std::collections::BTreeSet;

use axum::http::{Method, StatusCode, header};
use loco_rs::{
    TestServer,
    app::{AppContext, Hooks},
    controller::AppRoutes,
};
use miniapp_hub::{
    app::App,
    controllers::webhooks::{wechat_callback, wechat_media_read},
    openapi::{ApiDoc, ServiceApiDoc},
};
use serde_json::{Value, json};
use serial_test::serial;
use utoipa::OpenApi;

type Operations = BTreeSet<(String, String)>;

fn routed(routes: AppRoutes) -> Operations {
    routes
        .collect()
        .into_iter()
        .flat_map(|route| {
            route
                .actions
                .into_iter()
                .map(move |method| (method.to_string(), route.uri.clone()))
        })
        .collect()
}

fn public_contract_routes(ctx: &AppContext) -> Operations {
    let routes = App::routes(ctx);
    assert_eq!(
        routes
            .collect()
            .iter()
            .filter(|route| route.uri == wechat_media_read::PATH)
            .count(),
        1
    );
    let framework = routed(AppRoutes::with_default_routes());
    routed(routes)
        .difference(&framework)
        .filter(|(_, path)| path != wechat_media_read::PATH)
        .cloned()
        .collect()
}

fn operations(doc: &Value) -> impl Iterator<Item = (&str, &str, &Value)> {
    doc["paths"]
        .as_object()
        .unwrap()
        .iter()
        .flat_map(|(path, item)| {
            item.as_object()
                .unwrap()
                .iter()
                .filter_map(move |(method, op)| {
                    matches!(
                        method.as_str(),
                        "get" | "put" | "post" | "delete" | "options" | "head" | "patch" | "trace"
                    )
                    .then_some((method.as_str(), path.as_str(), op))
                })
        })
}

fn documented(doc: &Value) -> Operations {
    operations(doc)
        .map(|(method, path, _)| (method.to_ascii_uppercase(), path.to_owned()))
        .collect()
}

#[tokio::test]
#[serial]
async fn each_openapi_matches_its_actual_route_scope() {
    let boot = crate::common::boot(sea_orm::DatabaseConnection::default())
        .await
        .unwrap();
    let ctx = boot.app_context;
    let standard = public_contract_routes(&ctx);
    let client = documented(&json!(ApiDoc::openapi()));
    let service = documented(&json!(ServiceApiDoc::openapi()));
    // 包含游客凭证签发在内的公开客户端操作总数；增删路径时同步修正。
    assert_eq!(client.len(), 67);
    assert!(
        client
            .iter()
            .all(|(_, path)| path.starts_with("/api/v1/apps/"))
    );
    assert_eq!(
        service,
        ["GET", "POST"]
            .into_iter()
            .map(|method| (method.into(), wechat_callback::PATH.into()))
            .collect()
    );
    assert!(client.is_disjoint(&service));
    assert_eq!(standard, client.union(&service).cloned().collect());

    let server = TestServer::builder()
        .mock_transport()
        .build(boot.router.unwrap())
        .unwrap();
    for path in [
        "/api/v1/apps/example/community/posts",
        "/api/v1/apps/example/test-community-cases/reports",
        "/api/v1/apps/example/test-community-cases/moderation/reports",
    ] {
        assert_eq!(
            server.method(Method::OPTIONS, path).await.status_code(),
            StatusCode::NOT_FOUND
        );
    }
    let routed = server
        .method(
            Method::OPTIONS,
            "/api/v1/apps/example/precision-speed/community/posts",
        )
        .await;
    assert_eq!(routed.status_code(), StatusCode::METHOD_NOT_ALLOWED);
    let allowed = routed.headers()[header::ALLOW].to_str().unwrap();
    assert!(allowed.split(',').any(|method| method.trim() == "GET"));
    assert!(allowed.split(',').any(|method| method.trim() == "POST"));
}

#[test]
fn operations_tags_and_components_are_consistent_in_all_documents() {
    let mut ids = BTreeSet::new();
    for doc in [json!(ApiDoc::openapi()), json!(ServiceApiDoc::openapi())] {
        let mut used_tags = BTreeSet::new();
        for (method, path, op) in operations(&doc) {
            let id = op["operationId"]
                .as_str()
                .filter(|id| !id.is_empty())
                .expect("操作必须有 ID");
            assert!(
                ids.insert(id.to_owned()),
                "重复操作 ID：{method} {path} ({id})"
            );
            used_tags.extend(
                op["tags"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|tag| tag.as_str().unwrap()),
            );
            assert!(!path.starts_with("/internal/"), "内部路径不得导出：{path}");
        }
        let mut declared_tags = BTreeSet::new();
        for tag in doc["tags"].as_array().unwrap() {
            assert!(
                declared_tags.insert(tag["name"].as_str().unwrap()),
                "重复分组：{tag}"
            );
        }
        assert_eq!(declared_tags, used_tags);
        assert_component_usage(&doc);
    }
}

#[test]
fn every_client_operation_uses_explicit_module_namespaced_naming() {
    let doc = serde_json::to_value(ApiDoc::openapi()).unwrap();
    let ids = operations(&doc)
        .map(|(method, path, op)| {
            (
                method.to_owned(),
                path.to_owned(),
                op["operationId"].as_str().unwrap().to_owned(),
            )
        })
        .collect::<Vec<_>>();
    // 数量由操作清单决定，新增接口不应让本断言失败；这里只保证非空。
    assert!(!ids.is_empty());
    for (method, path, id) in ids {
        // 平台操作已按设计改成点号命名空间（如 `platform.auth.readMe`）；未重排的产品
        // 操作仍是扁平驼峰。两段都必须以模块名开头、只用 ASCII 字母数字，不得用下划线。
        for segment in id.split('.') {
            assert!(
                !segment.is_empty(),
                "操作 ID 不得有空段：{method} {path} ({id})"
            );
            let mut chars = segment.chars();
            assert!(
                matches!(chars.next(), Some(first) if first.is_ascii_lowercase()),
                "操作 ID 每段必须以小写字母开头：{method} {path} ({id})"
            );
            assert!(
                chars.all(|character| character.is_ascii_alphanumeric()),
                "操作 ID 只允许 ASCII 字母和数字与点号分隔：{method} {path} ({id})"
            );
        }
        assert!(
            !id.contains('_'),
            "操作 ID 不得使用下划线：{method} {path} ({id})"
        );
    }
}

fn assert_component_usage(doc: &Value) {
    let mut reached = BTreeSet::new();
    visit_component_references(doc, &doc["paths"], &mut reached);
    visit_security_requirements(doc, &doc["security"], &mut reached);
    if let Some(components) = doc["components"].as_object() {
        for (section, entries) in components {
            for name in entries.as_object().unwrap().keys() {
                let reference = format!("/components/{section}/{name}");
                assert!(reached.contains(&reference), "未引用的组件：{reference}");
            }
        }
    }
}

fn visit_component_references(doc: &Value, value: &Value, reached: &mut BTreeSet<String>) {
    match value {
        Value::Array(items) => {
            for item in items {
                visit_component_references(doc, item, reached);
            }
        }
        Value::Object(entries) => {
            for (name, item) in entries {
                match name.as_str() {
                    "$ref" => visit_component(
                        doc,
                        item.as_str().unwrap().strip_prefix('#').unwrap(),
                        reached,
                    ),
                    "security" if item.is_array() => {
                        visit_security_requirements(doc, item, reached)
                    }
                    _ => visit_component_references(doc, item, reached),
                }
            }
        }
        _ => (),
    }
}

fn visit_security_requirements(doc: &Value, security: &Value, reached: &mut BTreeSet<String>) {
    for requirement in security.as_array().into_iter().flatten() {
        for scheme in requirement.as_object().unwrap().keys() {
            visit_component(
                doc,
                &format!("/components/securitySchemes/{scheme}"),
                reached,
            );
        }
    }
}

fn visit_component(doc: &Value, pointer: &str, reached: &mut BTreeSet<String>) {
    if reached.insert(pointer.to_owned()) {
        let target = doc
            .pointer(pointer)
            .unwrap_or_else(|| panic!("组件引用缺失：{pointer}"));
        visit_component_references(doc, target, reached);
    }
}

#[test]
fn documents_candidates_as_anonymous_with_conditional_retry_headers() {
    use miniapp_hub::controllers::miniapps::precision_speed::CANDIDATES_PATH;
    let value = serde_json::to_value(ApiDoc::openapi()).unwrap();
    let path = &value["paths"][CANDIDATES_PATH];
    let get = &path["get"];
    assert!(path.get("head").is_none());
    assert_eq!(get["security"], json!([{}]));
    assert_eq!(get["tags"], json!(["precision-speed-candidates"]));
    assert_eq!(get["operationId"], "precisionSpeed.candidates.list");
    // 旧路径已退役：设计里只有产品命名空间下的候选入口。
    for retired in [
        "/api/v1/apps/{app}/speed-test-candidates",
        "/api/v1/apps/{app}/precision-speed/speed-tests/candidates",
    ] {
        assert!(value["paths"].get(retired).is_none(), "{retired}");
    }
    let names: BTreeSet<_> = get["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        BTreeSet::from(["app", "hasSystemProxy", "useIpHint"])
    );
    for status in ["200", "400", "404", "422", "429", "503"] {
        let headers = &get["responses"][status]["headers"];
        assert!(headers.get("Cache-Control").is_some());
        assert!(headers.get("x-request-id").is_some());
        assert_eq!(headers.get("Retry-After").is_some(), status == "429");
    }
}

#[test]
fn documents_public_egress_as_anonymous_with_implicit_head() {
    use miniapp_hub::controllers::miniapps::precision_speed::PUBLIC_EGRESS_PATH;
    let doc = serde_json::to_value(ApiDoc::openapi()).unwrap();
    let path = &doc["paths"][PUBLIC_EGRESS_PATH];
    let op = &path["get"];
    assert!(path.get("head").is_none());
    assert_eq!(op["operationId"], "precisionSpeed.publicEgress.read");
    assert_eq!(op["security"], json!([{}]));
    assert_eq!(op["parameters"].as_array().unwrap().len(), 1);
    assert_eq!(op["parameters"][0]["name"], "app");
    assert_eq!(
        doc["components"]["schemas"]["PublicEgressResponse"]["properties"],
        json!({"ipAddress": {"type": "string"}})
    );
    for status in ["200", "400", "404", "405", "422", "429", "503"] {
        let headers = &op["responses"][status]["headers"];
        assert!(headers.get("Cache-Control").is_some());
        assert!(headers.get("x-request-id").is_some());
        assert_eq!(headers.get("Retry-After").is_some(), status == "429");
    }
}

#[test]
fn documents_upload_as_write_only_multipart() {
    use miniapp_hub::controllers::platform::private_files::{FILE_PATH, FILES_PATH};
    let doc = serde_json::to_value(ApiDoc::openapi()).unwrap();
    // 字节上传就在资源成员上：预留、上传、读取三个操作归同一个入口。
    assert!(
        doc["paths"]
            .get("/api/v1/apps/{app}/private-file-uploads/{upload}")
            .is_none()
    );
    let item = &doc["paths"][FILE_PATH];
    let put = &item["put"];
    assert_eq!(put["operationId"], "platform.files.upload");
    assert_eq!(put["security"], json!([{"sessionBearer": []}]));
    assert_eq!(
        put["requestBody"]["content"]["multipart/form-data"]["schema"]["$ref"],
        "#/components/schemas/UploadMultipart"
    );
    assert_eq!(item["get"]["operationId"], "platform.files.read");
    assert_eq!(
        doc["paths"][FILES_PATH]["post"]["operationId"],
        "platform.files.reserve"
    );
    let schema = &doc["components"]["schemas"]["UploadMultipart"];
    assert_eq!(schema["required"], json!(["uploadGrant", "file"]));
    assert_eq!(schema["properties"]["file"]["format"], "binary");
    assert_eq!(schema["properties"]["uploadGrant"]["maxLength"], 6144);
    assert!(put["responses"]["204"].get("content").is_none());
    for code in ["401", "404", "409", "413", "422", "503"] {
        assert!(put["responses"][code]["content"]["application/json"].is_object());
    }
}

#[test]
fn documents_wechat_callback_wire_contract() {
    let doc = serde_json::to_value(ServiceApiDoc::openapi()).unwrap();
    assert!(doc["components"]["securitySchemes"].is_null());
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
    let path = |suffix: &str| format!("/api/v1/apps/{{app}}/precision-speed/community{suffix}");
    let paths = &spec["paths"];
    let operations = paths
        .as_object()
        .unwrap()
        .iter()
        .filter(|(key, _)| key.starts_with(&path("/")))
        .flat_map(|(key, value)| {
            value
                .as_object()
                .unwrap()
                .keys()
                .map(move |method| (key.as_str(), method.as_str()))
        })
        .collect::<Vec<_>>();
    assert_eq!(operations.len(), 24);
    // 配图能力已交付为三个草稿/帖子锚定的写入口；仍然没有独立的附件上传或
    // `/community/media/*` 平行路由根，也没有对象键或签名地址出口。
    assert!(
        !operations
            .iter()
            .any(|(key, _)| key.contains("attachment") || key.contains("/community/media/"))
    );
    // 配图是草稿的子资源：集合上预留，成员上完成与取消。
    assert!(
        paths
            .get(path("/me/drafts/{draftId}/images"))
            .is_some_and(|item| item["post"].is_object()),
        "缺少配图预留入口"
    );
    let image = &paths[path("/me/drafts/{draftId}/images/{imageId}")];
    for method in ["put", "delete"] {
        assert!(image[method].is_object(), "缺少配图 {method} 入口");
    }
    // 释放落在「本人的配图」上：一张图绑到哪个帖子由服务端查，不由路径指定。
    let release = &paths[path("/me/images/{imageId}")]["delete"];
    assert_eq!(
        release["operationId"],
        "precisionSpeed.community.me.images.release"
    );
    assert_eq!(release["security"], json!([{"sessionBearer": []}]));
    assert!(
        paths
            .get(path("/posts/{postId}/image-grants"))
            .is_some_and(|item| item["post"].is_object()),
        "缺少图票签发入口"
    );
    // 取消由槽标识本身保证幂等，不再接受动作键。
    let cancel = &image["delete"];
    assert!(
        cancel["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .all(|parameter| parameter["name"] != "Idempotency-Key")
    );
    // 取字节只认图票：空体失败、不发挑战头，成功响应按净化产物给二进制与缓存约束。
    let bytes = &paths[path("/images/{imageId}/{variant}")]["get"];
    assert_eq!(bytes["security"], json!([{"imageTicket": []}]));
    for status in ["400", "401", "404", "416", "503"] {
        let response = &bytes["responses"][status];
        assert!(response.get("content").is_none(), "{status} 必须是空体");
        assert!(
            response["headers"].get("WWW-Authenticate").is_none(),
            "{status} 不得发挑战头"
        );
    }
    let served = &bytes["responses"]["200"];
    for (media, header, value) in [
        ("image/jpeg", "Cache-Control", "private, no-store"),
        ("image/png", "X-Content-Type-Options", "nosniff"),
    ] {
        assert_eq!(served["content"][media]["schema"]["format"], "binary");
        assert_eq!(served["headers"][header]["schema"]["enum"], json!([value]));
    }
    // 举报与维护是标准操作：举报对所有登录用户开放，队列、详情与处置只给维护者。
    let report = &paths[path("/reports")]["post"];
    let queue = &paths[path("/reports")]["get"];
    let case = &paths[path("/reports/{reportId}")]["get"];
    let resolution = &paths[path("/reports/{reportId}/resolution")]["post"];
    for operation in [report, queue, case, resolution] {
        assert_eq!(operation["security"], json!([{"sessionBearer": []}]));
        assert_eq!(
            operation["responses"]["403"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/ApiError"
        );
    }
    for operation in [report, resolution] {
        let parameters = operation["parameters"].as_array().unwrap();
        assert!(parameters.iter().any(|p| p["name"] == "Idempotency-Key"
            && p["in"] == "header"
            && p["required"] == true));
        // 客户端动作时间头已删除：窗口改由服务端时钟决定。
        assert!(
            parameters
                .iter()
                .all(|p| p["name"] != "X-Mutation-Started-At-Ms")
        );
    }
    // 话题搜索接受可选会话：带有效 A 时按本人视角计数配额，不带仍是匿名。
    let search = &paths[path("/topics")]["get"];
    assert_eq!(search["security"], json!([{}, {"sessionBearer": []}]));
    assert_eq!(
        search["responses"]["401"]["headers"]["WWW-Authenticate"]["schema"]["enum"],
        json!(["Bearer"])
    );
    for status in ["200", "400", "404", "422", "429", "503"] {
        assert_eq!(
            search["responses"][status]["headers"]["Cache-Control"]["schema"]["enum"],
            json!(["no-store"])
        );
    }
    let topic_posts = &paths[path("/topics/{topicId}/posts")]["get"];
    assert_eq!(topic_posts["security"], json!([{}, {"sessionBearer": []}]));
    assert_eq!(
        topic_posts["responses"]["401"]["headers"]["WWW-Authenticate"]["schema"]["enum"],
        json!(["Bearer"])
    );
    let feed = &paths[path("/posts")]["get"];
    assert_eq!(feed["security"], json!([{}, {"sessionBearer": []}]));
    assert_eq!(
        feed["responses"]["401"]["headers"]["WWW-Authenticate"]["schema"]["enum"],
        json!(["Bearer"])
    );
    let submit = &paths[path("/posts")]["post"];
    let revoke = &paths[path("/posts/{postId}")]["delete"];
    let context = &paths[path("/me/context")]["get"];
    for operation in [submit, revoke, context] {
        assert_eq!(operation["security"], json!([{"sessionBearer": []}]));
        let auth = &operation["responses"]["401"];
        assert_eq!(
            auth["headers"]["WWW-Authenticate"]["schema"]["enum"],
            json!(["Bearer"])
        );
    }
    for operation in [submit, revoke] {
        let parameters = operation["parameters"].as_array().unwrap();
        assert!(parameters.iter().any(|p| p["name"] == "Idempotency-Key"
            && p["in"] == "header"
            && p["required"] == true));
        assert!(
            parameters
                .iter()
                .all(|p| p["name"] != "X-Mutation-Started-At-Ms")
        );
    }
    // 无正文的删除把版本前置条件放请求头，查询串不再接受 `expectedRevision`。
    let revoke_parameters = revoke["parameters"].as_array().unwrap();
    assert!(
        revoke_parameters
            .iter()
            .any(|p| p["name"] == "X-Expected-Revision" && p["in"] == "header")
    );
    assert!(
        revoke_parameters
            .iter()
            .all(|p| p["name"] != "expectedRevision")
    );
    assert!(revoke.get("requestBody").is_none());
    for status in ["200", "201", "409", "422", "503"] {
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
    assert!(submit["responses"].get("202").is_none());
    // 两个富字段都已交付：`imageIds` 是有序数组，`scoreReport` 是可选引用。
    let images = &schemas["CreatePost"]["properties"]["imageIds"];
    assert_eq!(images["type"], "array");
    assert_eq!(images["maxItems"], 9);
    let attachment = &schemas["CreatePost"]["properties"]["scoreReport"];
    assert_eq!(
        attachment["oneOf"][0]["$ref"],
        json!("#/components/schemas/ScoreReport")
    );
    assert_eq!(
        schemas["ScoreReport"]["required"],
        json!(["resultId", "expectedRevision"])
    );
    // 公开投影带读数快照，来源与榜单统一为 `userShare`。
    assert_eq!(
        schemas["PostAttachment"]["properties"]["source"]["$ref"],
        json!("#/components/schemas/AttachmentSource")
    );
    assert_eq!(schemas["AttachmentSource"]["enum"], json!(["userShare"]));
    assert!(
        schemas["PostAttachment"]["properties"]
            .get("resultId")
            .is_none(),
        "附件快照不得暴露成绩标识"
    );
    for (path, method) in [
        ("/api/v1/apps/{app}/precision-speed/community/posts", "post"),
        (
            "/api/v1/apps/{app}/precision-speed/community/posts/{postId}/revisions",
            "post",
        ),
    ] {
        // 附件已交付：提交路径不再宣传 `501 not_implemented`，形状问题一律是 422。
        assert!(
            spec["paths"][path][method]["responses"]
                .get("501")
                .is_none(),
            "{path} 不再有未交付能力的 501"
        );
        assert!(
            spec["paths"][path][method]["responses"]["422"]["description"]
                .as_str()
                .unwrap()
                .contains("invalid_input"),
            "{path} 的 422 只表达字段级拒绝"
        );
    }
    // 只拒绝发帖与重提：回复本身不识别这两个字段。
    assert!(
        spec["paths"]["/api/v1/apps/{app}/precision-speed/community/posts/{postId}/replies"]
            ["post"]["responses"]
            .get("501")
            .is_none()
    );
    // 读侧新增配图字段，且只在增量位置出现，不改既有层级。
    assert_eq!(
        schemas["PublicPost"]["properties"]["imageCount"]["minimum"],
        0
    );
    assert!(
        schemas["PostDetail"]["allOf"][1]["properties"]
            .get("imageIds")
            .is_some(),
        "详情必须投影有序 imageIds"
    );
    assert_eq!(
        schemas["PostDetail"]["allOf"][1]["properties"]["imageIds"]["maxItems"],
        9
    );
    assert!(
        schemas["PostSummary"]["allOf"][1]["properties"]
            .get("imageIds")
            .is_none(),
        "列表不投影有序清单，只给计数与封面"
    );
    assert_eq!(
        schemas["PostState"]["enum"],
        json!([
            "pending",
            "published",
            "rejected",
            "reviewUnavailable",
            "takenDown"
        ])
    );
    assert_eq!(
        schemas["Context"]["properties"]["nickname"]["type"],
        json!(["string", "null"])
    );
    assert!(schemas["PublicPost"]["properties"].get("userId").is_none());
    assert_eq!(
        schemas["CursorPage_PostSummary"]["properties"]["items"]["items"]["$ref"],
        "#/components/schemas/PostSummary"
    );
    assert_eq!(
        schemas["PostSummary"]["allOf"][1]["properties"]["topics"]["maxItems"],
        2
    );
    assert_eq!(
        schemas["PostDetail"]["allOf"][1]["properties"]["topics"]["maxItems"],
        5
    );
    assert_eq!(
        schemas["TopicSearch"]["properties"]["exactTopicId"]["type"],
        "string"
    );
    // 搜索响应必须带可信快照时点；`exactTopicId` 仍只在命中时出现。
    assert_eq!(
        schemas["TopicSearch"]["required"],
        json!(["items", "asOfMs"])
    );
    // 案件详情带举报时的正文与目标修订，且不暴露举报人或草稿字段。
    assert_eq!(
        schemas["ReportDetail"]["allOf"][1]["properties"]["body"]["type"],
        "string"
    );
    assert_eq!(
        schemas["ReportDetail"]["allOf"][1]["required"],
        json!(["targetRevision", "body"])
    );
    assert!(
        schemas["ReportDetail"]["allOf"][1]["properties"]
            .get("imageIds")
            .is_none()
    );
}

#[tokio::test]
#[serial]
async fn profile_data_replaces_retired_path_in_standard_router() {
    let boot = crate::common::boot(sea_orm::DatabaseConnection::default())
        .await
        .unwrap();
    let current = "/api/v1/apps/{app}/platform/privacy/data";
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
            .method(method, "/api/v1/apps/example/platform/privacy/data")
            .await;
        assert_eq!(disabled.status_code(), StatusCode::NOT_FOUND);
        assert_eq!(disabled.headers()[header::CACHE_CONTROL], "no-store");
    }
}

#[test]
fn documents_private_files_as_three_session_bound_steps() {
    let doc = serde_json::to_value(ApiDoc::openapi()).unwrap();
    let files = "/api/v1/apps/{app}/platform/files";
    let file = "/api/v1/apps/{app}/platform/files/{uploadId}";
    let reserve = &doc["paths"][files]["post"];
    assert_eq!(reserve["operationId"], "platform.files.reserve");
    assert_eq!(reserve["tags"], json!(["platform-files"]));
    assert_eq!(reserve["security"], json!([{"sessionBearer": []}]));
    assert_eq!(
        reserve["responses"]["201"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/FileReservation"
    );
    for method in ["put", "post", "get"] {
        let op = &doc["paths"][file][method];
        assert_eq!(op["tags"], json!(["platform-files"]));
        // 存储层要求 slot 绑定到会话，因此三步都是会话绑定，不是匿名。
        assert_eq!(op["security"], json!([{"sessionBearer": []}]));
    }
    let upload = &doc["paths"][file]["put"];
    assert_eq!(upload["operationId"], "platform.files.upload");
    // 小程序的上传 API 固定 POST multipart，同一路径必须再有一个同义操作；
    // 两者除 operationId 与描述外逐字段相同，实现也共用一段代码。
    let via_post = &doc["paths"][file]["post"];
    assert_eq!(via_post["operationId"], "platform.files.uploadViaPost");
    let mut documented_upload = upload.clone();
    let mut documented_post = via_post.clone();
    for op in [&mut documented_upload, &mut documented_post] {
        op["operationId"] = json!("platform.files.upload");
        op.as_object_mut().unwrap().remove("description");
    }
    assert_eq!(documented_post, documented_upload);
    // 字节上传就是先 grant 后 file 的有界 multipart，没有独立的完成步骤。
    assert_eq!(
        upload["requestBody"]["content"]["multipart/form-data"]["schema"]["$ref"],
        "#/components/schemas/UploadMultipart"
    );
    assert!(
        upload["requestBody"]["content"]
            .get("application/octet-stream")
            .is_none()
    );
    // 三条响应都不该被中间层缓存：201 带 uploadId/uploadUrl，204 是写入完成，200 是私密字节。
    assert_eq!(
        reserve["responses"]["201"]["headers"]["Cache-Control"]["schema"]["enum"],
        json!(["no-store"])
    );
    assert_eq!(
        upload["responses"]["204"]["headers"]["Cache-Control"]["schema"]["enum"],
        json!(["no-store"])
    );
    let read = &doc["paths"][file]["get"];
    assert_eq!(read["operationId"], "platform.files.read");
    assert_eq!(
        read["responses"]["200"]["headers"]["Cache-Control"]["schema"]["enum"],
        json!(["no-store"])
    );
    assert!(
        read["responses"]["200"]["content"]
            .get("image/jpeg")
            .is_some()
    );
    let schema = &doc["components"]["schemas"]["FileReservation"];
    // `uploadGrant` 必须在预留响应里签发：上传端点要求它，客户端没有别的来源。
    assert_eq!(
        schema["required"],
        json!(["uploadId", "uploadUrl", "uploadGrant", "expiresAtMs"])
    );
}

#[test]
fn documents_capabilities_as_anonymous_app_scoped_discovery() {
    let doc = serde_json::to_value(ApiDoc::openapi()).unwrap();
    let op = &doc["paths"]["/api/v1/apps/{app}/platform/capabilities"]["get"];
    assert_eq!(op["operationId"], "platform.capabilities.read");
    assert_eq!(op["tags"], json!(["platform-capabilities"]));
    // 匿名即不声明 security：OAS 里缺失等同于无认证要求。
    assert!(op.get("security").is_none());
    assert_eq!(
        op["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/Capabilities"
    );
    let schema = &doc["components"]["schemas"]["Capabilities"];
    assert_eq!(
        schema["required"],
        json!(["app", "capabilities", "modules"])
    );
    assert_eq!(
        schema["properties"]["product"]["type"],
        json!(["string", "null"])
    );
}

#[tokio::test]
#[serial]
async fn retired_app_root_paths_are_gone_without_redirects() {
    let boot = crate::common::boot(sea_orm::DatabaseConnection::default())
        .await
        .unwrap();
    let server = TestServer::builder()
        .mock_transport()
        .build(boot.router.unwrap())
        .unwrap();
    for (method, suffix) in [
        (Method::GET, "/me"),
        (Method::POST, "/sessions"),
        (Method::DELETE, "/sessions/current"),
        (Method::GET, "/privacy-notice"),
    ] {
        let retired = server
            .method(method, &format!("/api/v1/apps/example{suffix}"))
            .await;
        assert_eq!(retired.status_code(), StatusCode::NOT_FOUND, "{suffix}");
        // 退役就是不存在：不重定向、不指向新路径。
        assert!(
            !retired.headers().contains_key(header::LOCATION),
            "{suffix}"
        );
    }
    // 新路径确实登记在标准路由上；没有装配时运行态仍是 404，故对照路由表而不是响应。
    let boot = crate::common::boot(sea_orm::DatabaseConnection::default())
        .await
        .unwrap();
    let routes = App::routes(&boot.app_context).collect();
    for (method, suffix) in [
        (Method::GET, "/platform/auth/me"),
        (Method::POST, "/platform/auth/sessions"),
        (Method::GET, "/platform/privacy/notice"),
    ] {
        let uri = format!("/api/v1/apps/{{app}}{suffix}");
        assert!(
            routes.iter().any(|route| {
                route.uri == uri && route.actions.iter().any(|action| action == method.as_str())
            }),
            "{suffix}"
        );
    }
}

/// 契约 1.2：precision-speed 重排后旧路径一律不存在，不加别名、不重定向。
#[tokio::test]
#[serial]
async fn retired_precision_speed_paths_are_gone_without_redirects() {
    let boot = crate::common::boot(sea_orm::DatabaseConnection::default())
        .await
        .unwrap();
    let server = TestServer::builder()
        .mock_transport()
        .build(boot.router.unwrap())
        .unwrap();
    for (method, suffix) in [
        (Method::GET, "/precision-speed/speed-tests/candidates"),
        (Method::GET, "/precision-speed/network-info/public-egress"),
        (Method::POST, "/precision-speed/results/guest-credentials"),
        (Method::POST, "/precision-speed/leaderboard/comparisons"),
        (
            Method::POST,
            "/precision-speed/me/results/{id}/claim-previews",
        ),
        (
            Method::POST,
            "/precision-speed/community/me/drafts/d/image-reservations",
        ),
        (
            Method::POST,
            "/precision-speed/community/me/drafts/d/image-cancellations",
        ),
        (
            Method::POST,
            "/precision-speed/community/posts/p/submissions",
        ),
    ] {
        let path = format!("/api/v1/apps/example{suffix}");
        let retired = server.method(method, &path).await;
        assert_eq!(retired.status_code(), StatusCode::NOT_FOUND, "{suffix}");
        assert!(
            !retired.headers().contains_key(header::LOCATION),
            "{suffix}"
        );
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
    let avatar = &paths[path("platform/avatar")];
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
    let verify = &paths[path("platform/phone/verifications")]["post"];
    let unlink = &paths[path("platform/phone")]["delete"];
    assert!(
        verify["responses"]["503"]["headers"]
            .get("Retry-After")
            .is_none()
    );
    assert!(unlink["responses"]["204"].get("content").is_none());
    let notice = &paths[path("platform/privacy/notice")]["get"];
    assert!(notice.get("security").is_none());
    assert!(notice["responses"].get("401").is_none());
    let profile = &paths[path("platform/profile")];
    let consents = &paths[path("platform/privacy/consents")];
    assert!(paths.get(path("me/personal-data")).is_none());
    let data = &paths[path("platform/privacy/data")];
    let purpose = &paths[path("platform/privacy/consents/{purpose}")]["delete"];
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

    let login = &spec["paths"]["/api/v1/apps/{app}/platform/auth/sessions"]["post"];
    let me = &spec["paths"]["/api/v1/apps/{app}/platform/auth/me"]["get"];
    let revoke = &spec["paths"]["/api/v1/apps/{app}/platform/auth/sessions/current"]["delete"];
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

/// 契约 1.2：precision-speed 的操作 ID 全表，统一 `precisionSpeed.<资源>.<动作>` 点号命名空间。
/// 断全表而不是抽样，改名时不会漏掉仍在旧命名下的操作。
#[test]
fn every_precision_speed_operation_carries_the_product_prefix() {
    let doc = serde_json::to_value(ApiDoc::openapi()).unwrap();
    let mut actual = BTreeSet::new();
    for (_, path, op) in operations(&doc) {
        if path.starts_with("/api/v1/apps/{app}/precision-speed") {
            actual.insert(op["operationId"].as_str().unwrap().to_owned());
        }
    }
    let expected = [
        "precisionSpeed.candidates.list",
        "precisionSpeed.community.imageGrants.create",
        "precisionSpeed.community.images.read",
        "precisionSpeed.community.me.context.read",
        "precisionSpeed.community.me.drafts.read",
        "precisionSpeed.community.me.images.cancel",
        "precisionSpeed.community.me.images.complete",
        "precisionSpeed.community.me.images.release",
        "precisionSpeed.community.me.images.reserve",
        "precisionSpeed.community.me.posts.list",
        "precisionSpeed.community.me.posts.read",
        "precisionSpeed.community.posts.create",
        "precisionSpeed.community.posts.delete",
        "precisionSpeed.community.posts.list",
        "precisionSpeed.community.posts.read",
        "precisionSpeed.community.replies.create",
        "precisionSpeed.community.replies.delete",
        "precisionSpeed.community.replies.list",
        "precisionSpeed.community.reports.create",
        "precisionSpeed.community.reports.list",
        "precisionSpeed.community.reports.read",
        "precisionSpeed.community.reports.resolve",
        "precisionSpeed.community.revisions.create",
        "precisionSpeed.community.topics.posts.list",
        "precisionSpeed.community.topics.search",
        "precisionSpeed.comparisons.create",
        "precisionSpeed.guestCredentials.create",
        "precisionSpeed.leaderboard.list",
        "precisionSpeed.me.results.claim.create",
        "precisionSpeed.me.results.claim.preview",
        "precisionSpeed.me.results.delete",
        "precisionSpeed.me.results.list",
        "precisionSpeed.me.results.publication.preview",
        "precisionSpeed.me.results.publication.publish",
        "precisionSpeed.me.results.publication.withdraw",
        "precisionSpeed.me.results.read",
        "precisionSpeed.me.results.receipts.read",
        "precisionSpeed.me.results.save",
        "precisionSpeed.publicEgress.read",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<BTreeSet<_>>();
    assert_eq!(actual, expected);
}

/// 契约 1.9：社区列表用 `CursorPage<T>`，与平台分页 `Page<T>` 不同名。
#[test]
fn community_lists_publish_cursor_page_not_the_platform_page() {
    let doc = serde_json::to_value(ApiDoc::openapi()).unwrap();
    let schemas = doc["components"]["schemas"].as_object().unwrap();
    for name in [
        "CursorPage_AuthorSummary",
        "CursorPage_PostSummary",
        "CursorPage_Reply",
        "CursorPage_ReportItem",
    ] {
        assert!(schemas.contains_key(name), "缺少 {name}");
        let shape = &schemas[name]["properties"];
        assert_eq!(shape["items"]["type"], "array");
        assert_eq!(shape["asOfMs"]["type"], "integer");
        assert!(
            shape.get("totalPages").is_none(),
            "{name} 是游标分页，不带平台分页的页码字段"
        );
    }
    assert!(
        !schemas
            .keys()
            .any(|name| name == "Page" || name.starts_with("Page_")),
        "社区不得再产出与平台同名的 Page 组件"
    );
}

/// 契约 1.2/1.6：成绩域版本字段叫 `resultRevision`，无正文的删除用 `X-Expected-Result-Revision`。
#[test]
fn results_revision_fields_and_delete_header_are_renamed() {
    let doc = serde_json::to_value(ApiDoc::openapi()).unwrap();
    let schemas = &doc["components"]["schemas"];
    for schema in ["PrivateResult", "ClaimPreviewView"] {
        let properties = schemas[schema]["properties"].as_object().unwrap();
        assert!(properties.contains_key("resultRevision"), "{schema}");
        assert!(
            !properties.contains_key("revision"),
            "{schema} 不得再有裸 revision"
        );
    }
    // 公开槽版本保持自己的名字。
    assert!(
        schemas["PrivateResult"]["properties"]["publication"]
            .as_object()
            .is_some()
    );
    let delete =
        &doc["paths"]["/api/v1/apps/{app}/precision-speed/me/results/{resultId}"]["delete"];
    let names = delete["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|parameter| parameter["name"].as_str().unwrap())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        names,
        BTreeSet::from([
            "app",
            "resultId",
            "X-Expected-Result-Revision",
            "Idempotency-Key"
        ])
    );
}
