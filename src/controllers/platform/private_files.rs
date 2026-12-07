//! 平台私有文件：预留、上传、读取三步。

use std::sync::Arc;

use axum::{
    Json,
    body::Body,
    extract::{Path, Request, State, rejection::PathRejection},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use loco_rs::prelude::{AppContext, Routes, get, post};
use sea_orm::prelude::Uuid;

use crate::{
    dtos::common::{ApiError, FileReservation},
    platform::{
        auth::{Authenticated, Sessions, bearer},
        query,
        storage::{FileError, PrivateFiles, Purpose, SealedFile, Slot, images::MAX_INPUT_BYTES},
    },
};

mod form;

pub const FILES_PATH: &str = "/api/v1/apps/{app}/platform/files";
pub const FILE_PATH: &str = "/api/v1/apps/{app}/platform/files/{uploadId}";

pub fn routes() -> Routes {
    Routes::new()
        .add(FILES_PATH, post(reserve))
        .add(FILE_PATH, get(read).put(upload).post(upload_via_post))
}

// 微信小程序的上传 API 固定为 POST multipart（`wx.uploadFile` 没有 method 参数），
// 所以同一路径同时接受 PUT 与 POST，两者只在这里登记操作差异，行为由
// `stage_and_seal` 一段逻辑承担，不按方法分叉。

#[utoipa::path(put, operation_id = "platform.files.upload", path = "/api/v1/apps/{app}/platform/files/{uploadId}", tag = "platform-files",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("uploadId" = String, Path, format = "uuid", description = "预留返回的槽标识")),
    security(("sessionBearer" = [])),
    request_body(content = crate::dtos::private_files::UploadMultipart, content_type = "multipart/form-data", description = "先传 uploadGrant，再传唯一的 file；凭据是预留时签发的表单凭据，会话 Bearer 另行校验。"),
    description = "写入字节并立即净化封存：读取只可能拿到净化后的图片。设计上没有独立的完成步骤，封存就在这一步。用途与大小上限都取自预留槽本身，同一入口服务所有签发方。",
    responses((status = 204, description = "仅表示暂存完成")))]
async fn upload(
    extracted: std::result::Result<Path<(String, Uuid)>, PathRejection>,
    State(ctx): State<AppContext>,
    request: Request,
) -> Wire<([(axum::http::HeaderName, &'static str); 1], StatusCode)> {
    stage_and_seal(extracted, &ctx, request).await
}

#[utoipa::path(post, operation_id = "platform.files.uploadViaPost", path = "/api/v1/apps/{app}/platform/files/{uploadId}", tag = "platform-files",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("uploadId" = String, Path, format = "uuid", description = "预留返回的槽标识")),
    security(("sessionBearer" = [])),
    request_body(content = crate::dtos::private_files::UploadMultipart, content_type = "multipart/form-data", description = "先传 uploadGrant，再传唯一的 file；凭据是预留时签发的表单凭据，会话 Bearer 另行校验。"),
    description = "与 `platform.files.upload` 语义、校验与响应完全一致，为 `wx.uploadFile` 固定 POST 的小程序通道登记；两者共用同一段实现。",
    responses((status = 204, description = "仅表示暂存完成")))]
async fn upload_via_post(
    extracted: std::result::Result<Path<(String, Uuid)>, PathRejection>,
    State(ctx): State<AppContext>,
    request: Request,
) -> Wire<([(axum::http::HeaderName, &'static str); 1], StatusCode)> {
    stage_and_seal(extracted, &ctx, request).await
}

/// 两个方法共用的上传实现：认证、准入、表单暂存与封存都不看请求方法。
async fn stage_and_seal(
    extracted: std::result::Result<Path<(String, Uuid)>, PathRejection>,
    ctx: &AppContext,
    request: Request,
) -> Wire<([(axum::http::HeaderName, &'static str); 1], StatusCode)> {
    let (key, id) = path(extracted)?;
    let (sessions, files, app) = resolve(ctx, &key)?;
    let headers = request.headers().clone();
    no_query(request.uri())?;
    let actor = authenticate(ctx, &sessions, &key, &headers).await?;
    let _permit = files.admit_request(app).map_err(|error| error.status())?;
    // 表单凭据给出的是预留的那个槽（含用途）；封存必须封同一个槽，
    // 而认人认会话由会话 Bearer 与存储层的会话绑定共同保证。
    let slot = form::stage(&files, app, id, request)
        .await
        .map_err(WireError::from_status)?;
    if slot.slot.subject != actor.user_id() || slot.slot.app != actor.app_id() {
        return Err(FileError::Missing.into());
    }
    files
        .complete_as(ctx, &actor, slot.slot, None)
        .await
        .map_err(WireError::from)?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        StatusCode::NO_CONTENT,
    ))
}

#[utoipa::path(post, operation_id = "platform.files.reserve", path = "/api/v1/apps/{app}/platform/files", tag = "platform-files",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)),
    security(("sessionBearer" = [])),
    description = "受存储层的会话绑定约束：只有建立预留的同一会话能上传与读取。返回的 uploadId 是密码学随机的槽标识。",
    responses((status = 201, description = "已预留上传，返回 uploadId 与上传地址", body = FileReservation)))]
async fn reserve(
    extracted: std::result::Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    headers: HeaderMap,
) -> Wire<(
    [(axum::http::HeaderName, &'static str); 1],
    (StatusCode, Json<FileReservation>),
)> {
    let key = path(extracted)?;
    let (sessions, files, _) = resolve(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, &headers).await?;
    let limit = i32::try_from(MAX_INPUT_BYTES).map_err(|_| FileError::InvalidLimit)?;
    let form = files
        .issue(&ctx, &key, &actor, Purpose::Feedback, limit)
        .await?;
    let upload_id = form.slot.id.to_string();
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        (
            StatusCode::CREATED,
            Json(FileReservation {
                upload_url: format!("/api/v1/apps/{key}/platform/files/{upload_id}"),
                upload_id,
                upload_grant: form.upload_grant,
                expires_at_ms: form.expires_at_ms,
            }),
        ),
    ))
}

// 「预留—上传—读取」三步：凭证都是同应用 Bearer 会话；上传另需预留签发的表单凭据。

#[utoipa::path(get, operation_id = "platform.files.read", path = "/api/v1/apps/{app}/platform/files/{uploadId}", tag = "platform-files",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("uploadId" = String, Path, format = "uuid", description = "预留返回的槽标识")),
    security(("sessionBearer" = [])),
    description = "只返回净化后的 JPEG/PNG 字节，不带存储路径与对象键；跨应用或不属本人一律 404。封存未绑定最多保留 60 分钟。",
    responses((status = 200, description = "净化后的文件字节", content((Vec<u8> = "image/jpeg"), (Vec<u8> = "image/png")))))]
async fn read(
    extracted: std::result::Result<Path<(String, Uuid)>, PathRejection>,
    State(ctx): State<AppContext>,
    request: Request,
) -> Wire<Response> {
    let (key, id) = path(extracted)?;
    let (sessions, files, _) = resolve(&ctx, &key)?;
    let (headers, uri, _) = split(request);
    no_query(&uri)?;
    let actor = authenticate(&ctx, &sessions, &key, &headers).await?;
    let slot = Slot {
        app: actor.app_id(),
        subject: actor.user_id(),
        id,
        purpose: Purpose::Feedback,
    };
    // 存储层没有对外的「按槽读已封存代次」入口，这里只取代次与未绑定截止；
    // 可读性、跨应用与释放判定仍由 storage 的读取规则重新校验。
    let found = crate::models::miniapp_private_files::row(
        &ctx.db,
        "SELECT f.sealed AS generation, g.unbound_until AS until
         FROM miniapp_private_files f
         JOIN miniapp_private_file_generations g ON g.id = f.sealed
         WHERE f.id=$1 AND f.app_id=$2 AND f.user_id=$3 AND f.purpose=$4
           AND NOT f.released AND g.is_pair AND g.reference_id IS NULL
           AND g.reference_released_at IS NULL AND NOT g.reap_started
           AND g.deleted_at IS NULL",
        vec![
            id.into(),
            actor.app_id().as_uuid().into(),
            actor.user_id().into(),
            (Purpose::Feedback as i16).into(),
        ],
    )
    .await
    .map_err(|_| FileError::Unavailable)?
    .ok_or(FileError::Missing)?;
    let generation: Uuid = found
        .try_get("", "generation")
        .map_err(|_| FileError::Unavailable)?;
    let until: i64 = found
        .try_get("", "until")
        .map_err(|_| FileError::Unavailable)?;
    files
        .authorized_evidence(
            SealedFile { slot, generation },
            false,
            &headers,
            move |_| async move { Ok(until) },
        )
        .await
        .map_err(WireError::from)
}

/// 请求头、URI 与正文分开取：鉴权读头，查询串单独校验，正文随后受字节上限约束。
fn split(request: Request) -> (HeaderMap, axum::http::Uri, Body) {
    let (parts, body) = request.into_parts();
    (parts.headers, parts.uri, body)
}

/// 私有文件不接受查询参数；任何键都返回 422 并回显键名，与平台其余入口一致。
fn no_query(uri: &axum::http::Uri) -> Wire<()> {
    let issues = query::unknown_keys(uri.query());
    if issues.is_empty() {
        Ok(())
    } else {
        Err(WireError::invalid_query(&issues))
    }
}

/// 头像完成端点复用同一套 grant 表单暂存：限体、流式计量与图片格式校验只在一处。
pub(crate) async fn stage_bytes(
    files: &PrivateFiles,
    app: crate::platform::applications::AppId,
    id: Uuid,
    request: Request,
) -> Result<(), StatusCode> {
    form::stage(files, app, id, request).await.map(|_| ())
}

fn resolve(
    ctx: &AppContext,
    key: &str,
) -> Wire<(
    Arc<Sessions>,
    Arc<PrivateFiles>,
    crate::platform::applications::AppId,
)> {
    let sessions = Sessions::get(ctx).ok_or(FileError::Missing)?;
    let app = sessions.resolve(key).ok_or(FileError::Missing)?.id();
    let files = PrivateFiles::get(ctx).ok_or(FileError::Missing)?;
    Ok((sessions, files, app))
}

async fn authenticate(
    ctx: &AppContext,
    sessions: &Sessions,
    key: &str,
    headers: &HeaderMap,
) -> Wire<Authenticated> {
    let app = sessions.resolve(key).ok_or(FileError::Missing)?;
    let token = bearer(headers).ok_or(WireError::unauthorized())?;
    app.authenticate(&ctx.db, token)
        .await
        .map_err(|_| WireError::unauthorized())
}

fn path<T>(value: std::result::Result<Path<T>, PathRejection>) -> Wire<T> {
    value
        .map(|Path(value)| value)
        .map_err(|_| FileError::Missing.into())
}

/// 私有文件入口的错误形态：认证失败带挑战头，其余错误走公共信封。
struct WireError {
    status: StatusCode,
    error: Option<ApiError>,
}

impl WireError {
    fn unauthorized() -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            error: None,
        }
    }

    fn invalid_query(issues: &[query::KeyIssue]) -> Self {
        Self {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            error: Some(ApiError {
                code: "invalid_input".to_owned(),
                message: "请求数据无效".to_owned(),
                details: Some(query::details(issues)),
            }),
        }
    }

    fn from_status(status: StatusCode) -> Self {
        let error: Option<ApiError> = match status {
            StatusCode::NOT_FOUND => None,
            StatusCode::CONFLICT => Some(ApiError {
                code: "conflict".to_owned(),
                message: "写入状态已变化".to_owned(),
                details: None,
            }),
            StatusCode::PAYLOAD_TOO_LARGE => Some(ApiError {
                code: "payload_too_large".to_owned(),
                message: "上传超过大小上限".to_owned(),
                details: None,
            }),
            StatusCode::UNPROCESSABLE_ENTITY => Some(ApiError {
                code: "invalid_input".to_owned(),
                message: "文件格式无效".to_owned(),
                details: None,
            }),
            _ => Some(ApiError {
                code: "service_unavailable".to_owned(),
                message: "暂不可用".to_owned(),
                details: None,
            }),
        };
        Self { status, error }
    }
}

impl From<FileError> for WireError {
    fn from(error: FileError) -> Self {
        Self::from_status(error.status())
    }
}

impl From<StatusCode> for WireError {
    fn from(status: StatusCode) -> Self {
        Self::from_status(status)
    }
}

impl IntoResponse for WireError {
    fn into_response(self) -> Response {
        if self.status == StatusCode::UNAUTHORIZED {
            return ([(header::WWW_AUTHENTICATE, "Bearer")], self.status).into_response();
        }
        match (self.error, self.status) {
            (Some(error), status) => error.respond(status),
            (None, status) => status.into_response(),
        }
    }
}

type Wire<T> = Result<T, WireError>;
