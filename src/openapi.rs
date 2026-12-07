use utoipa::openapi::{
    Content, Ref, RefOr, Response, ResponseBuilder,
    header::HeaderBuilder,
    path::Operation,
    schema::{ArrayItems, ObjectBuilder, Schema, SchemaType, Type},
    security::{ApiKey, ApiKeyValue, Http, HttpAuthScheme, SecurityScheme},
};
use utoipa::{Modify, OpenApi};

use crate::{
    controllers::{
        miniapps::{
            miniprogram_demo, precision_speed as candidates,
            precision_speed_community as community, precision_speed_results as results,
        },
        platform::{capabilities, miniapp_sessions, private_files, profile_privacy},
        webhooks::wechat_callback,
    },
    dtos::common::{ApiError, Capabilities, FileReservation},
};

#[derive(OpenApi)]
#[openapi(
    version = "3.1.0",
    info(title = "Miniapp Hub 小程序客户端 API", description = "标准装配提供的小程序客户端接口；按应用启用相应能力。"),
    paths(
        private_files::stage_upload, private_files::reserve, private_files::upload, private_files::read,
        miniapp_sessions::create, miniapp_sessions::me, miniapp_sessions::revoke,
        capabilities::read,
        profile_privacy::notice, profile_privacy::read_profile, profile_privacy::patch_profile,
        profile_privacy::consents, profile_privacy::grant, profile_privacy::withdraw,
        profile_privacy::copy, profile_privacy::erase, profile_privacy::verify_phone, profile_privacy::unlink_phone,
        profile_privacy::avatar_http::reserve, profile_privacy::avatar_http::complete, profile_privacy::avatar_http::read, profile_privacy::avatar_http::head, profile_privacy::avatar_http::delete,
        candidates::candidates, candidates::public_egress,
        miniprogram_demo::list, miniprogram_demo::create, miniprogram_demo::show,
        miniprogram_demo::update, miniprogram_demo::destroy,
        community::feed, community::show, community::replies, community::submit, community::revise,
        community::reply, community::remove_post, community::remove_reply, community::mine,
        community::owner_post, community::draft_status, community::context,
        community::media::reserve, community::media::complete, community::media::cancel,
        community::media::grant, community::media::bytes,
        community::topics::search, community::topics::posts,
        community::moderation::report, community::moderation::reports,
        community::moderation::report_detail, community::moderation::resolve_report,
        results::guest_credential, results::list, results::show, results::remove, results::save,
        results::publication_preview, results::publish, results::withdraw,
        results::claim_preview, results::claim, results::receipt,
        results::leaderboard, results::comparison
    ),
    components(schemas(ApiError, FileReservation, Capabilities, candidates::PublicEgressResponse)),
    modifiers(&SessionBearer, &PrivateFilesContract, &SessionContract, &ProfilePrivacyContract, &CandidateContract, &CommunityContract, &ImageBytesContract, &ResultsContract, &ProductGates),
    tags(
        (name = "platform-auth", description = "平台登录、会话与当前身份"),
        (name = "platform-profile", description = "平台本人资料与隐私；共用 profile_privacy 一个门"),
        (name = "platform-phone", description = "平台本人手机号"),
        (name = "platform-avatar", description = "平台本人头像；预留、完成、读取、删除"),
        (name = "platform-files", description = "平台私有文件；预留、上传、读取三步统一。当前受限于存储层的会话绑定（user_id/session_id 非空且外键到身份表），三步都要求 sessionBearer；匿名上传是后续批次的目标态"),
        (name = "platform-capabilities", description = "平台能力发现；返回当前应用启用的能力与模块"),
        (name = "precision-speed-candidates", description = "精准测速匿名候选与公网自查"),
        (name = "precision-speed-community", description = "精准测速文字社区；product: precision-speed，部署开关关闭时整组 404"),
        (name = "precision-speed-results", description = "精准测速成绩私存、公开、认领与匿名榜单"),
        (name = "miniprogram-demo", description = "示例小程序；仅用于联调与参考，不用于生产")
    )
)]
pub struct ApiDoc;

#[derive(OpenApi)]
#[openapi(
    version = "3.1.0",
    info(title = "Miniapp Hub 服务间 API", description = "微信服务端安全模式回调；按应用启用，默认关闭，不用于小程序客户端请求。"),
    paths(wechat_callback::challenge, wechat_callback::receive),
    modifiers(&CallbackContract),
    tags((name = "wechat-callback", description = "微信服务端安全模式消息推送"))
)]
pub struct ServiceApiDoc;

struct ProductGates;

/// 产品分组的启停门与 `docs/api/api-design.yaml` 的 `x-gate` 一一对应。
///
/// 生成物带上 `x-gate`，导入 ApiFox / Scalar 后能直接看出「哪条配置决定这组可用」。
/// 平台分组的门在平台批次定稿，本批标注 precision-speed 的三组与 miniprogram-demo。
impl Modify for ProductGates {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
        for (name, gate) in [
            ("precision-speed-candidates", "product_precision_speed"),
            ("precision-speed-community", "community_enabled"),
            ("precision-speed-results", "results_deployment"),
            ("miniprogram-demo", "product_miniprogram_demo"),
        ] {
            let tag = api
                .tags
                .as_mut()
                .and_then(|tags| tags.iter_mut().find(|tag| tag.name == name))
                .unwrap_or_else(|| panic!("分组 {name} 已登记"));
            tag.extensions
                .get_or_insert_default()
                .insert("x-gate".to_owned(), serde_json::Value::from(gate));
        }
    }
}

struct CandidateContract;

impl Modify for CandidateContract {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
        for path in [candidates::CANDIDATES_PATH, candidates::PUBLIC_EGRESS_PATH] {
            let operation = api
                .paths
                .paths
                .get_mut(path)
                .and_then(|item| item.get.as_mut())
                .expect("精准测速公开读取接口已登记");
            response_headers(operation);
            if let Some(RefOr::T(response)) = operation.responses.responses.get_mut("429") {
                response
                    .headers
                    .insert("Retry-After".into(), retry_after("429").into());
            }
        }
    }
}

struct PrivateFilesContract;

impl Modify for PrivateFilesContract {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
        // 旧 multipart 直传入口（社区配图仍在用）与「预留—上传—读取」三步共用同一套无线索错误面。
        let legacy = api
            .paths
            .paths
            .get_mut(private_files::UPLOAD_PATH)
            .and_then(|item| item.post.as_mut())
            .expect("私有上传已登记");
        for code in ["404", "409", "413", "422", "503"] {
            if let Some(utoipa::openapi::RefOr::T(response)) =
                legacy.responses.responses.get_mut(code)
            {
                response.content.insert(
                    "application/json".into(),
                    Content::new(Some(Ref::from_schema_name("ApiError"))).into(),
                );
            }
        }
        response_headers(legacy);

        if let Some(reserve) = api
            .paths
            .paths
            .get_mut(private_files::FILES_PATH)
            .and_then(|item| item.post.as_mut())
        {
            file_errors(reserve, &["401", "404", "408", "413", "500", "503"]);
        }
        if let Some(item) = api.paths.paths.get_mut(private_files::FILE_PATH) {
            if let Some(upload) = item.put.as_mut() {
                file_errors(upload, &["401", "404", "409", "413", "422", "503"]);
            }
            if let Some(read) = item.get.as_mut() {
                file_errors(read, &["401", "404", "408", "500", "503"]);
            }
        }
    }
}

/// 私有文件入口的错误面：认证失败带挑战头，其余走公共信封。
fn file_errors(operation: &mut Operation, codes: &[&str]) {
    for code in codes {
        let mut response = ResponseBuilder::new().description(code_note(code)).content(
            "application/json",
            Content::new(Some(Ref::from_schema_name("ApiError"))),
        );
        if *code == "401" {
            response = response.header("WWW-Authenticate", header("Bearer", Some("Bearer")));
        }
        operation
            .responses
            .responses
            .insert((*code).into(), response.build().into());
    }
    response_headers(operation);
}

fn code_note(code: &str) -> &'static str {
    match code {
        "401" => "unauthorized",
        "404" => "not_found：槽位不存在、跨应用或不属于本人",
        "409" => "conflict：写入状态已变化",
        "413" => "payload_too_large",
        "422" => "invalid_input：图片格式无效",
        "408" => "request_timeout",
        "500" => "internal_error",
        _ => "service_unavailable",
    }
}

struct ProfilePrivacyContract;

impl Modify for ProfilePrivacyContract {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = &mut api.components {
            // 派生会自动收录候选头像审核状态，但该字段内联枚举，不引用独立组件。
            components.schemas.remove("Review");
        }
        use profile_privacy::{
            CONSENTS_PATH, DATA_PATH, NOTICE_PATH, PHONE_PATH, PROFILE_PATH, PURPOSE_PATH,
            VERIFY_PHONE_PATH,
            avatar_http::{AVATAR_PATH, COMPLETE_PATH, RESERVE_PATH},
        };
        for (path, item) in &mut api.paths.paths {
            if !matches!(
                path.as_str(),
                NOTICE_PATH
                    | PROFILE_PATH
                    | CONSENTS_PATH
                    | PURPOSE_PATH
                    | DATA_PATH
                    | PHONE_PATH
                    | VERIFY_PHONE_PATH
                    | AVATAR_PATH
                    | COMPLETE_PATH
                    | RESERVE_PATH
            ) {
                continue;
            }
            for (method, operation) in [
                ("get", &mut item.get),
                ("patch", &mut item.patch),
                ("post", &mut item.post),
                ("put", &mut item.put),
                ("delete", &mut item.delete),
            ] {
                let Some(op) = operation else {
                    continue;
                };
                let mut errors = vec![
                    ("404", "not_found"),
                    ("408", "request_timeout"),
                    ("500", "internal_error"),
                ];
                if path != NOTICE_PATH {
                    errors.push(("401", "unauthorized"));
                }
                if matches!(method, "patch" | "post" | "put") {
                    errors.extend([
                        ("400", "bad_request"),
                        ("409", "conflict"),
                        ("413", "payload_too_large"),
                        ("415", "unsupported_media_type"),
                    ]);
                }
                match (path.as_str(), method) {
                    (RESERVE_PATH, "post") | (COMPLETE_PATH, "put") => {
                        errors.extend([("422", "invalid_input"), ("503", "service_unavailable")])
                    }
                    (AVATAR_PATH, "get") => errors.extend([
                        ("416", "range_not_satisfiable"),
                        ("422", "invalid_input"),
                        ("503", "service_unavailable"),
                    ]),
                    (AVATAR_PATH | PURPOSE_PATH, "delete") => {
                        errors.push(("503", "service_unavailable"))
                    }
                    (DATA_PATH, "delete") => {
                        errors.extend([("422", "invalid_input"), ("503", "service_unavailable")])
                    }
                    (VERIFY_PHONE_PATH, "post") => errors.extend([
                        ("422", "invalid_input / invalid_phone_code"),
                        ("503", "service_unavailable；结果可能未知，不重发专用码"),
                    ]),
                    (PHONE_PATH, "delete") | (DATA_PATH, "get") => {
                        errors.push(("503", "service_unavailable"))
                    }
                    (PROFILE_PATH, "patch") => errors.extend([
                        ("422", "invalid_input / content_rejected"),
                        ("503", "service_unavailable"),
                    ]),
                    (CONSENTS_PATH, "post") => errors.push(("422", "invalid_input")),
                    _ => (),
                }
                for (status, code) in errors {
                    if status == "408" && matches!(path.as_str(), PHONE_PATH | VERIFY_PHONE_PATH) {
                        continue;
                    }
                    let mut response = ResponseBuilder::new().description(code).content(
                        "application/json",
                        Content::new(Some(Ref::from_schema_name("ApiError"))),
                    );
                    if status == "401" {
                        response =
                            response.header("WWW-Authenticate", header("Bearer", Some("Bearer")));
                    }
                    op.responses
                        .responses
                        .insert(status.into(), response.build().into());
                }
                response_headers(op);
                if path == AVATAR_PATH
                    && method == "get"
                    && let Some(utoipa::openapi::RefOr::T(response)) =
                        op.responses.responses.get_mut("200")
                {
                    response.headers.insert(
                        "Cache-Control".into(),
                        header("不缓存本人图片", Some("private, no-store")).into(),
                    );
                    response.headers.insert(
                        "X-Content-Type-Options".into(),
                        header("按可信媒体类型解码", Some("nosniff")).into(),
                    );
                    for item in response
                        .content
                        .values_mut()
                        .filter_map(|value| match value {
                            utoipa::openapi::RefOr::T(item) => Some(item),
                            utoipa::openapi::RefOr::Ref(_) => None,
                        })
                    {
                        item.schema = Some(
                            ObjectBuilder::new()
                                .schema_type(Type::String)
                                .format(Some(utoipa::openapi::schema::SchemaFormat::KnownFormat(
                                    utoipa::openapi::schema::KnownFormat::Binary,
                                )))
                                .into(),
                        );
                    }
                }
            }
        }
    }
}

struct CallbackContract;

impl Modify for CallbackContract {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
        if let Some(item) = api.paths.paths.get_mut(wechat_callback::PATH) {
            for operation in item.get.iter_mut().chain(item.post.iter_mut()) {
                response_headers(operation);
                if let Some(utoipa::openapi::RefOr::T(response)) =
                    operation.responses.responses.get_mut("408")
                {
                    response.headers.remove("Cache-Control");
                }
            }
        }
    }
}

struct SessionBearer;

impl Modify for SessionBearer {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
        api.components.get_or_insert_default().add_security_scheme(
            "sessionBearer",
            SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)),
        );
        // 图票不是会话：单值 `Authorization: Bearer <图票>`，字节端点不接受会话凭据充当票。
        api.components.get_or_insert_default().add_security_scheme(
            "imageTicket",
            SecurityScheme::ApiKey(ApiKey::Header(ApiKeyValue::new("Authorization"))),
        );
        // 游客凭证是自定义 http 方案 `Authorization: PrecisionGuest <opaque>`；utoipa 的
        // `HttpAuthScheme` 只有 RFC 7235 固定取值，表达不了自定义 scheme 名，因此按
        // `Authorization` 头声明，实际写法由描述与 `x-http-scheme` 扩展给出。
        api.components.get_or_insert_default().add_security_scheme(
            "precisionGuest",
            SecurityScheme::ApiKey(ApiKey::Header(precision_guest_value(
                "Authorization",
                "游客身份凭证：`Authorization: PrecisionGuest <opaque>`。绑定本部署与本应用，过期即失效。",
            ))),
        );
        // 认领额外要求原游客专用头，与 `sessionBearer` 置于同一 requirement（A 加 G）。
        api.components.get_or_insert_default().add_security_scheme(
            "precisionGuestClaim",
            SecurityScheme::ApiKey(ApiKey::Header(ApiKeyValue::with_description(
                "X-Precision-Guest-Token",
                "认领专用：原游客凭证秘密。缺头、重复头或不属于该游客一律 `401`。",
            ))),
        );
    }
}

/// 给 `Authorization` 头补上自定义 http scheme 名；OAS 3.1 的 `http` 类型无法用
/// utoipa 6 的固定枚举表达，扩展键保留了机器可读的 scheme。
fn precision_guest_value(name: &str, description: &str) -> ApiKeyValue {
    let mut value = ApiKeyValue::with_description(name, description);
    value.extensions = Some(
        [(
            "x-http-scheme".to_owned(),
            serde_json::Value::String("PrecisionGuest".to_owned()),
        )]
        .into_iter()
        .collect(),
    );
    value
}

struct SessionContract;

impl Modify for SessionContract {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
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
    response_headers(operation);
}

fn response_headers(operation: &mut Operation) {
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

/// 成绩路由的公共约束：no-store、x-request-id、认证失败挑战头，以及 503 语义。
struct ResultsContract;

impl Modify for ResultsContract {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
        // 回执的 result 以自由对象发布；派生出的具体载荷组件不再单独引用。
        if let Some(components) = &mut api.components {
            components.schemas.remove("ClaimAppliedView");
            components.schemas.remove("Deleted");
            components.schemas.remove("SaveReceipt");
            components.schemas.remove("PublicationChange");
        }
        use results::*;
        for path in [
            GUEST_CREDENTIALS_PATH,
            RESULTS_PATH,
            RESULT_PATH,
            PUBLICATION_PREVIEW_PATH,
            PUBLICATION_PATH,
            CLAIM_PREVIEW_PATH,
            CLAIM_PATH,
            RECEIPT_PATH,
            LEADERBOARD_PATH,
            COMPARISON_PATH,
        ] {
            let Some(item) = api.paths.paths.get_mut(path) else {
                continue;
            };
            for (method, operation) in [
                ("get", &mut item.get),
                ("post", &mut item.post),
                ("put", &mut item.put),
                ("delete", &mut item.delete),
            ] {
                let Some(op) = operation else {
                    continue;
                };
                // 签发游客凭证是匿名安全动作：不需要动作键，也不接受动作头。
                let issuance = path == GUEST_CREDENTIALS_PATH;
                let anonymous = issuance || matches!(path, LEADERBOARD_PATH | COMPARISON_PATH);
                // A/G 路由同时声明两种挑战；只 A 的路由与 AG 认领只声明 `Bearer`。
                let challenge = if anonymous {
                    None
                } else if path == RECEIPT_PATH {
                    Some((
                        "认证失败；`claim` 动作只声明 `Bearer`，其余动作同时声明 `Bearer` 与 `PrecisionGuest`",
                        None,
                    ))
                } else if matches!(path, RESULTS_PATH | RESULT_PATH) {
                    Some((
                        "认证失败；同时声明 `Bearer` 与 `PrecisionGuest` 两个挑战",
                        None,
                    ))
                } else {
                    Some(("认证失败；只声明 `Bearer` 挑战", Some("Bearer")))
                };
                let mut errors = if issuance {
                    vec![
                        ("422", "invalid_input；签发不要求也不接受动作头"),
                        ("429", "too_many_requests"),
                        ("503", "service_unavailable；依赖暂不可用"),
                    ]
                } else {
                    vec![
                        ("400", "bad_request"),
                        ("413", "payload_too_large"),
                        ("415", "unsupported_media_type"),
                        (
                            "422",
                            "invalid_input；游标无效时 details.kind 为 cursor_invalid",
                        ),
                        ("503", "service_unavailable；部署秘密或依赖暂不可用"),
                    ]
                };
                if !anonymous {
                    errors.push(("401", "unauthorized"));
                }
                if matches!(method, "put" | "post" | "delete") && !anonymous {
                    errors.push((
                        "409",
                        "conflict；details.kind 区分 idempotency_conflict / revision_conflict / claim_conflict",
                    ));
                }
                errors.push(("404", "not_found"));
                errors.push(("429", "too_many_requests"));
                for (status, code) in errors {
                    let mut builder = ResponseBuilder::new().description(code).content(
                        "application/json",
                        Content::new(Some(Ref::from_schema_name("ApiError"))),
                    );
                    if status == "401"
                        && let Some((description, value)) = challenge
                    {
                        builder = builder.header("WWW-Authenticate", header(description, value));
                    }
                    if status == "429" {
                        builder = builder.header("Retry-After", retry_after("429"));
                    }
                    op.responses
                        .responses
                        .insert(status.into(), builder.build().into());
                }
                response_headers(op);
            }
        }
    }
}

struct CommunityContract;

impl Modify for CommunityContract {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = api.components.as_mut()
            && let Some(RefOr::T(Schema::Object(page))) =
                components.schemas.get_mut("CursorPage_PostSummary")
            && let Some(RefOr::T(Schema::Array(items))) = page.properties.get_mut("items")
        {
            items.items =
                ArrayItems::RefOrSchema(Box::new(Ref::from_schema_name("PostSummary").into()));
        }
        for item in api.paths.paths.values_mut() {
            for (method, operation) in [
                ("get", &mut item.get),
                ("post", &mut item.post),
                ("delete", &mut item.delete),
            ] {
                let Some(op) = operation.as_mut().filter(|op| {
                    op.tags
                        .as_ref()
                        .is_some_and(|tags| tags.iter().any(|tag| tag == community::TAG))
                }) else {
                    continue;
                };
                // 字节端点只有一个凭据（图票），错误一律空体且不发挑战头，另由 `ImageBytesContract` 收口。
                if op.operation_id.as_deref() == Some("precisionSpeed.community.images.read") {
                    continue;
                }
                let mut errors = vec![
                    ("404", "not_found"),
                    ("408", "request_timeout"),
                    ("429", "too_many_requests"),
                    ("503", "service_unavailable"),
                ];
                let search =
                    op.operation_id.as_deref() == Some("precisionSpeed.community.topics.search");
                // 话题搜索可选会话：带了就必须校验，因此也回 401 与挑战头。
                errors.push(("401", "unauthorized"));
                match method {
                    "post" => {
                        errors.extend([
                            ("400", "bad_request"),
                            ("409", "conflict"),
                            ("413", "payload_too_large"),
                            ("415", "unsupported_media_type"),
                            ("422", "invalid_input / content_rejected"),
                        ]);
                    }
                    "delete" => errors.extend([
                        ("409", "conflict"),
                        ("413", "payload_too_large"),
                        ("422", "invalid_input"),
                    ]),
                    _ if search => errors.extend([
                        ("400", "bad_request"),
                        ("413", "payload_too_large"),
                        ("422", "invalid_input"),
                    ]),
                    _ if op.operation_id.as_deref()
                        == Some("precisionSpeed.community.topics.posts.list") =>
                    {
                        errors.extend([
                            ("400", "bad_request"),
                            ("413", "payload_too_large"),
                            ("422", "invalid_input"),
                        ])
                    }
                    _ => errors.push(("422", "invalid_input")),
                }
                for (status, codes) in errors {
                    let mut response = ResponseBuilder::new().description(codes).content(
                        "application/json",
                        Content::new(Some(Ref::from_schema_name("ApiError"))),
                    );
                    if status == "401" {
                        response =
                            response.header("WWW-Authenticate", header("Bearer", Some("Bearer")));
                    }
                    if status == "429" {
                        response = response.header("Retry-After", retry_after(status));
                    }
                    if status == "503" && method == "post" {
                        response = response.description("service_unavailable；文字审核暂不可用时 details.kind 为 review_unavailable，并附脱敏字段问题");
                    }
                    op.responses
                        .responses
                        .insert(status.into(), response.build().into());
                }
                response_headers(op);
            }
        }
    }
}

/// 字节端点的公开契约：成功只回净化产物，失败一律空体。
///
/// 它与社区其余接口不同：凭据是图票而非会话，失败不发 `WWW-Authenticate`，也不用 JSON 信封。
struct ImageBytesContract;

impl Modify for ImageBytesContract {
    fn modify(&self, api: &mut utoipa::openapi::OpenApi) {
        let path = format!("{}{}", community::PREFIX, community::media::BYTES);
        let op = api
            .paths
            .paths
            .get_mut(&path)
            .and_then(|item| item.get.as_mut())
            .expect("社区取图字节接口已登记");
        let binary: Schema = ObjectBuilder::new()
            .schema_type(Type::String)
            .format(Some(utoipa::openapi::schema::SchemaFormat::KnownFormat(
                utoipa::openapi::schema::KnownFormat::Binary,
            )))
            .into();
        let mut ok = ResponseBuilder::new().description("净化后的精确代次字节");
        for media in ["image/jpeg", "image/png"] {
            ok = ok.content(media, Content::new(Some(RefOr::T(binary.clone()))));
        }
        op.responses.responses.insert(
            "200".into(),
            ok.header(
                "Cache-Control",
                header("不缓存，允许中间缓存分区保存", Some("private, no-store")),
            )
            .header(
                "X-Content-Type-Options",
                header("按可信媒体类型解码", Some("nosniff")),
            )
            .header("x-request-id", header("用于关联请求日志的标识", None))
            .build()
            .into(),
        );
        for status in ["400", "401", "404", "416", "503"] {
            op.responses.responses.insert(
                status.into(),
                ResponseBuilder::new()
                    .description("空体；无 `WWW-Authenticate`")
                    .build()
                    .into(),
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
