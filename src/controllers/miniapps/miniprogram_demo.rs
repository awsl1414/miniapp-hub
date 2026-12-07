//! 示例小程序的条目 CRUD 入口。
//!
//! 只做请求解析、会话校验和状态码映射；条目规则在
//! [`crate::miniapps::miniprogram_demo::items`]。五个入口都要求 Bearer 会话，且都只对显式
//! 声明 `product: miniprogram-demo` 的启用应用挂载——用别的应用键访问一律 `404`。

use axum::{
    Json,
    extract::{FromRequest, Path, RawQuery, Request, rejection::PathRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use loco_rs::prelude::*;
use serde::de::DeserializeOwned;

use crate::{
    dtos::{
        common::{ApiError, RoutePolicy},
        miniprogram_demo::{CreateItem, Item, Items, UpdateItem},
    },
    miniapps::miniprogram_demo::items::{self, ItemError},
    models::demo_b_items::Model,
    platform::{
        applications::{AppId, Product},
        auth::{AuthError, Authenticated, Sessions, bearer},
        query::{self, KeyIssue},
        runtime::PlatformRuntime,
    },
};

pub(crate) const ITEMS_PATH: &str = "/api/v1/apps/{app}/miniprogram-demo/items";
pub(crate) const ITEM_PATH: &str = "/api/v1/apps/{app}/miniprogram-demo/items/{itemId}";
const TAG: &str = "miniprogram-demo";

/// 条目响应只属于当前应用与会话，不得进入任何缓存；数据库等待超时按依赖不可用
/// 返回，与服务端把存储故障映射成 `503` 保持一致。请求 ID 不强制重发：这是登录后
/// 的内部接口，调用方的关联 ID 可以原样保留。
const POLICY: RoutePolicy = RoutePolicy {
    no_store: true,
    force_request_id: false,
    timeout_as_unavailable: true,
    normalize_errors: false,
    public_egress: false,
};

pub(crate) const fn items_policy() -> RoutePolicy {
    POLICY
}

pub fn routes() -> Routes {
    Routes::new()
        .add(ITEMS_PATH, get(list).post(create))
        .add(ITEM_PATH, get(show).patch(update).delete(destroy))
}

type Http<T> = std::result::Result<T, HttpError>;

/// 对外错误只有这几类：不存在、未认证、请求不可接受、依赖不可用。
pub(crate) enum HttpError {
    /// 应用未绑定本产品、条目不存在或路径 id 不是 UUID：对外都是「没有这个资源」。
    NotFound,
    Unauthorized,
    /// 请求体的语法、内容类型或字段取值不可接受，按提取器给出的状态码返回。
    Body(StatusCode),
    /// 携带了未声明的查询键；按平台约定回显键名。
    InvalidQuery(Vec<KeyIssue>),
    /// 运行时未装配或数据库故障。
    Unavailable,
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        match self {
            Self::NotFound => envelope(StatusCode::NOT_FOUND, "not_found", "接口或资源不存在"),
            Self::Unauthorized => {
                let mut response = envelope(StatusCode::UNAUTHORIZED, "unauthorized", "请先登录");
                response.headers_mut().insert(
                    header::WWW_AUTHENTICATE,
                    header::HeaderValue::from_static("Bearer"),
                );
                response
            }
            Self::Body(status) => {
                let (code, message) = match status {
                    StatusCode::UNSUPPORTED_MEDIA_TYPE => {
                        ("unsupported_media_type", "请求需使用 application/json")
                    }
                    StatusCode::BAD_REQUEST => ("bad_request", "请求语法无效"),
                    _ => ("invalid_input", "请求数据无效"),
                };
                envelope(status, code, message)
            }
            Self::InvalidQuery(issues) => ApiError {
                code: "invalid_input".into(),
                message: "请求数据无效".into(),
                details: Some(query::details(&issues)),
            }
            .respond(StatusCode::UNPROCESSABLE_ENTITY),
            Self::Unavailable => envelope(
                StatusCode::SERVICE_UNAVAILABLE,
                "service_unavailable",
                "服务暂不可用",
            ),
        }
    }
}

fn envelope(status: StatusCode, code: &str, message: &str) -> Response {
    ApiError {
        code: code.into(),
        message: message.into(),
        details: None,
    }
    .respond(status)
}

impl From<ItemError> for HttpError {
    fn from(error: ItemError) -> Self {
        match error {
            ItemError::NotFound => Self::NotFound,
            ItemError::InvalidInput => Self::Body(StatusCode::UNPROCESSABLE_ENTITY),
            ItemError::Storage => Self::Unavailable,
        }
    }
}

fn key(extracted: std::result::Result<Path<String>, PathRejection>) -> Http<String> {
    extracted
        .map(|Path(key)| key)
        .map_err(|_| HttpError::NotFound)
}

fn key_and_id(
    extracted: std::result::Result<Path<(String, String)>, PathRejection>,
) -> Http<(String, Uuid)> {
    let Path((key, id)) = extracted.map_err(|_| HttpError::NotFound)?;
    let id = Uuid::parse_str(&id).map_err(|_| HttpError::NotFound)?;
    Ok((key, id))
}

/// 只接受无查询键的请求；键名原样回显，客户端据此定位多带的参数。
fn no_query(raw: Option<&str>) -> Http<()> {
    let issues = query::unknown_keys(raw);
    if issues.is_empty() {
        Ok(())
    } else {
        Err(HttpError::InvalidQuery(issues))
    }
}

/// 应用绑定：只有启用的、显式声明 `product: miniprogram-demo` 的应用才解析得到。
fn binding(ctx: &AppContext, key: &str) -> Http<AppId> {
    PlatformRuntime::get(ctx)
        .and_then(|runtime| runtime.products.resolve(key, Product::MiniprogramDemo))
        .ok_or(HttpError::NotFound)
}

/// 会话校验：应用键已由 [`binding`] 定到本产品，这里只认本应用的会话。
async fn authenticate(ctx: &AppContext, app: AppId, headers: &HeaderMap) -> Http<Authenticated> {
    let sessions = Sessions::get(ctx).ok_or(HttpError::Unavailable)?;
    let enabled = sessions.resolve_id(app).ok_or(HttpError::Unavailable)?;
    let token = bearer(headers).ok_or(HttpError::Unauthorized)?;
    enabled
        .authenticate(&ctx.db, token)
        .await
        .map_err(|error| match error {
            AuthError::Unauthorized => HttpError::Unauthorized,
            _ => HttpError::Unavailable,
        })
}

async fn body<T: DeserializeOwned>(request: Request, ctx: &AppContext) -> Http<T> {
    Json::<T>::from_request(request, ctx)
        .await
        .map(|Json(body)| body)
        .map_err(|error| HttpError::Body(error.status()))
}

fn view(row: &Model) -> Item {
    Item {
        id: row.id.to_string(),
        title: row.title.clone(),
        done: row.done,
    }
}

#[utoipa::path(get, path = ITEMS_PATH, tag = TAG, operation_id = "miniprogramDemo.items.list",
    summary = "列出本应用的条目",
    description = "只接受无查询键的请求；返回按 id 升序排列的全部条目。需要 Bearer 会话。",
    security(("sessionBearer" = [])),
    params(("app" = String, Path, description = "显式绑定 miniprogram-demo 的启用应用键")),
    responses(
        (status = 200, description = "本应用的全部条目", body = Items),
        (status = 401, description = "unauthorized：缺少或无效的 Bearer 会话", body = ApiError),
        (status = 404, description = "not_found：应用未知、停用或未绑定本测试小程序", body = ApiError),
        (status = 422, description = "invalid_input：携带了未声明的查询键", body = ApiError)
    )
)]
#[debug_handler]
async fn list(
    State(ctx): State<AppContext>,
    extracted: std::result::Result<Path<String>, PathRejection>,
    RawQuery(raw): RawQuery,
    headers: HeaderMap,
) -> Http<Json<Items>> {
    let key = key(extracted)?;
    no_query(raw.as_deref())?;
    let app = binding(&ctx, &key)?;
    authenticate(&ctx, app, &headers).await?;
    let rows = items::list(&ctx.db, app).await?;
    Ok(Json(Items {
        items: rows.iter().map(view).collect(),
    }))
}

#[utoipa::path(post, path = ITEMS_PATH, tag = TAG, operation_id = "miniprogramDemo.items.create",
    summary = "创建条目",
    description = "标题裁剪后须为 1–80 个字符；未知字段一律 422。需要 Bearer 会话。",
    security(("sessionBearer" = [])),
    params(("app" = String, Path, description = "显式绑定 miniprogram-demo 的启用应用键")),
    request_body = CreateItem,
    responses(
        (status = 201, description = "已创建，响应体为服务端生成的条目", body = Item),
        (status = 400, description = "bad_request：请求体不是合法 JSON", body = ApiError),
        (status = 401, description = "unauthorized：缺少或无效的 Bearer 会话", body = ApiError),
        (status = 404, description = "not_found：应用未知、停用或未绑定本测试小程序", body = ApiError),
        (status = 415, description = "unsupported_media_type：Content-Type 不是 application/json", body = ApiError),
        (status = 422, description = "invalid_input：字段缺失、未知或标题不满足长度", body = ApiError)
    )
)]
#[debug_handler]
async fn create(
    State(ctx): State<AppContext>,
    extracted: std::result::Result<Path<String>, PathRejection>,
    RawQuery(raw): RawQuery,
    request: Request,
) -> Http<(StatusCode, Json<Item>)> {
    let key = key(extracted)?;
    no_query(raw.as_deref())?;
    let app = binding(&ctx, &key)?;
    authenticate(&ctx, app, request.headers()).await?;
    let body: CreateItem = body(request, &ctx).await?;
    let title = items::normalized_title(&body.title)?;
    let row = items::create(&ctx.db, app, &title, body.done).await?;
    Ok((StatusCode::CREATED, Json(view(&row))))
}

#[utoipa::path(get, path = ITEM_PATH, tag = TAG, operation_id = "miniprogramDemo.items.read",
    summary = "读取单条条目",
    description = "id 必须是本应用条目的 UUID；格式不合法与不存在都返回 404。需要 Bearer 会话。",
    security(("sessionBearer" = [])),
    params(
        ("app" = String, Path, description = "显式绑定 miniprogram-demo 的启用应用键"),
        ("itemId" = String, Path, description = "条目 UUID")
    ),
    responses(
        (status = 200, description = "条目内容", body = Item),
        (status = 401, description = "unauthorized：缺少或无效的 Bearer 会话", body = ApiError),
        (status = 404, description = "not_found：应用未绑定、id 不是 UUID 或条目不存在", body = ApiError),
        (status = 422, description = "invalid_input：携带了未声明的查询键", body = ApiError)
    )
)]
#[debug_handler]
async fn show(
    State(ctx): State<AppContext>,
    extracted: std::result::Result<Path<(String, String)>, PathRejection>,
    RawQuery(raw): RawQuery,
    headers: HeaderMap,
) -> Http<Json<Item>> {
    let (key, id) = key_and_id(extracted)?;
    no_query(raw.as_deref())?;
    let app = binding(&ctx, &key)?;
    authenticate(&ctx, app, &headers).await?;
    Ok(Json(view(&items::find(&ctx.db, app, id).await?)))
}

#[utoipa::path(patch, path = ITEM_PATH, tag = TAG, operation_id = "miniprogramDemo.items.update",
    summary = "部分更新条目",
    description = "只写请求给出的字段；两个字段都不给、给出 null 或未知字段都是 422。需要 Bearer 会话。",
    security(("sessionBearer" = [])),
    params(
        ("app" = String, Path, description = "显式绑定 miniprogram-demo 的启用应用键"),
        ("itemId" = String, Path, description = "条目 UUID")
    ),
    request_body = UpdateItem,
    responses(
        (status = 200, description = "更新后的条目", body = Item),
        (status = 400, description = "bad_request：请求体不是合法 JSON", body = ApiError),
        (status = 401, description = "unauthorized：缺少或无效的 Bearer 会话", body = ApiError),
        (status = 404, description = "not_found：应用未绑定、id 不是 UUID 或条目不存在", body = ApiError),
        (status = 415, description = "unsupported_media_type：Content-Type 不是 application/json", body = ApiError),
        (status = 422, description = "invalid_input：没有可更新字段、未知字段或标题不满足长度", body = ApiError)
    )
)]
#[debug_handler]
async fn update(
    State(ctx): State<AppContext>,
    extracted: std::result::Result<Path<(String, String)>, PathRejection>,
    RawQuery(raw): RawQuery,
    request: Request,
) -> Http<Json<Item>> {
    let (key, id) = key_and_id(extracted)?;
    no_query(raw.as_deref())?;
    let app = binding(&ctx, &key)?;
    authenticate(&ctx, app, request.headers()).await?;
    let body: UpdateItem = body(request, &ctx).await?;
    let title = match body.title.as_deref() {
        Some(title) => Some(items::normalized_title(title)?),
        None => None,
    };
    if title.is_none() && body.done.is_none() {
        return Err(HttpError::Body(StatusCode::UNPROCESSABLE_ENTITY));
    }
    let row = items::update(&ctx.db, app, id, title.as_deref(), body.done).await?;
    Ok(Json(view(&row)))
}

#[utoipa::path(delete, path = ITEM_PATH, tag = TAG, operation_id = "miniprogramDemo.items.delete",
    summary = "删除条目",
    description = "删除后同一 id 再读返回 404。需要 Bearer 会话。",
    security(("sessionBearer" = [])),
    params(
        ("app" = String, Path, description = "显式绑定 miniprogram-demo 的启用应用键"),
        ("itemId" = String, Path, description = "条目 UUID")
    ),
    responses(
        (status = 204, description = "已删除，无正文"),
        (status = 401, description = "unauthorized：缺少或无效的 Bearer 会话", body = ApiError),
        (status = 404, description = "not_found：应用未绑定、id 不是 UUID 或条目不存在", body = ApiError),
        (status = 422, description = "invalid_input：携带了未声明的查询键", body = ApiError)
    )
)]
#[debug_handler]
async fn destroy(
    State(ctx): State<AppContext>,
    extracted: std::result::Result<Path<(String, String)>, PathRejection>,
    RawQuery(raw): RawQuery,
    headers: HeaderMap,
) -> Http<StatusCode> {
    let (key, id) = key_and_id(extracted)?;
    no_query(raw.as_deref())?;
    let app = binding(&ctx, &key)?;
    authenticate(&ctx, app, &headers).await?;
    items::delete(&ctx.db, app, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
