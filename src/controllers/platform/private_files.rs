//! 平台私有文件：预留、上传、读取三步。

use std::sync::Arc;

use axum::{
    Json,
    body::{Body, Bytes, to_bytes},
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
        storage::{
            FileError, PrivateFiles, Purpose, SealedFile, Slot, Upload, images::MAX_INPUT_BYTES,
        },
    },
};

mod form;

/// 旧的 multipart 直传入口。
///
/// 社区配图仍用它暂存字节；3.2 把社区配图改成自己的资源路径与 `PUT` 后就删除本入口。
pub const UPLOAD_PATH: &str = "/api/v1/apps/{app}/private-file-uploads/{upload}";

pub(crate) const FILES_PATH: &str = "/api/v1/apps/{app}/platform/files";
pub(crate) const FILE_PATH: &str = "/api/v1/apps/{app}/platform/files/{uploadId}";

pub fn routes() -> Routes {
    Routes::new()
        .add(FILES_PATH, post(reserve))
        .add(FILE_PATH, get(read).put(upload))
        .add(UPLOAD_PATH, post(stage_upload))
}

#[utoipa::path(post, operation_id = "uploadPrivateFile", path = UPLOAD_PATH, tag = "platform-files",
    params(("app" = String, Path, description = "已登记的小程序"), ("upload" = String, Path, format = "uuid", description = "写入槽位")),
    request_body(content = crate::dtos::private_files::UploadMultipart, content_type = "multipart/form-data", description = "先传 uploadGrant，再传唯一的 file；不使用 Bearer。"),
    responses((status=204, description="仅表示暂存完成"), (status=404, description="槽位或写入授权无效"),
    (status=409, description="封存冲突"), (status=413, description="上传超限"),
    (status=422, description="表单或图片无效"), (status=503, description="暂不可用或结果不明"))
)]
pub async fn stage_upload(
    State(ctx): State<AppContext>,
    path: Result<Path<(String, Uuid)>, axum::extract::rejection::PathRejection>,
    req: Request,
) -> impl IntoResponse {
    let result = async {
        let Path((key, id)) = path.map_err(|_| StatusCode::NOT_FOUND)?;
        let files = PrivateFiles::get(&ctx).ok_or(StatusCode::NOT_FOUND)?;
        let sessions = Sessions::get(&ctx).ok_or(StatusCode::NOT_FOUND)?;
        let app = sessions.resolve(&key).ok_or(StatusCode::NOT_FOUND)?.id();
        let _permit = files.admit_request(app).map_err(|e| e.status())?;
        form::stage(&files, app, id, req).await
    }
    .await;
    (
        [(header::CACHE_CONTROL, "no-store")],
        result.err().unwrap_or(StatusCode::NO_CONTENT),
    )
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
) -> Wire<(StatusCode, Json<FileReservation>)> {
    let key = path(extracted)?;
    let (sessions, files, _) = resolve(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, &headers).await?;
    let limit = i32::try_from(MAX_INPUT_BYTES).map_err(|_| FileError::InvalidLimit)?;
    let form = files
        .issue(&ctx, &key, &actor, Purpose::Feedback, limit)
        .await?;
    let upload_id = form.slot.id.to_string();
    Ok((
        StatusCode::CREATED,
        Json(FileReservation {
            upload_url: format!("/api/v1/apps/{key}/platform/files/{upload_id}"),
            upload_id,
            expires_at_ms: form.expires_at_ms,
        }),
    ))
}

#[utoipa::path(put, operation_id = "platform.files.upload", path = "/api/v1/apps/{app}/platform/files/{uploadId}", tag = "platform-files",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("uploadId" = String, Path, format = "uuid", description = "预留返回的槽标识")),
    security(("sessionBearer" = [])),
    request_body(content = Vec<u8>, content_type = "application/octet-stream", description = "按预留上传文件字节；超过上限返回 413"),
    description = "写入字节并立即净化封存：读取只可能拿到净化后的图片。设计上没有独立的完成步骤，封存就在这一步。",
    responses((status = 204, description = "仅表示暂存完成")))]
async fn upload(
    extracted: std::result::Result<Path<(String, Uuid)>, PathRejection>,
    State(ctx): State<AppContext>,
    request: Request,
) -> Wire<StatusCode> {
    let (key, id) = path(extracted)?;
    let (sessions, files, app) = resolve(&ctx, &key)?;
    let (headers, uri, body) = split(request);
    no_query(&uri)?;
    let actor = authenticate(&ctx, &sessions, &key, &headers).await?;
    let _permit = files.admit_request(app).map_err(|error| error.status())?;
    let slot = Slot {
        app,
        subject: actor.user_id(),
        id,
        purpose: Purpose::Feedback,
    };
    let session_id = actor
        .session_reference(&ctx.db)
        .await
        .map_err(|_| FileError::Missing)?
        .row_id();
    let bytes = read_bytes(body).await?;
    files.stage(Upload { slot, session_id }, bytes).await?;
    files.complete(&ctx, &actor, slot).await?;
    Ok(StatusCode::NO_CONTENT)
}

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

async fn read_bytes(body: Body) -> Wire<Bytes> {
    match to_bytes(body, MAX_INPUT_BYTES).await {
        Ok(bytes) if bytes.is_empty() => Err(WireError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_input",
            "上传正文为空",
        )),
        Ok(bytes) => Ok(bytes),
        Err(error) => {
            if std::error::Error::source(&error)
                .is_some_and(|source| source.is::<http_body_util::LengthLimitError>())
            {
                Err(WireError::new(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "payload_too_large",
                    "上传超过大小上限",
                ))
            } else {
                Err(WireError::new(
                    StatusCode::BAD_REQUEST,
                    "bad_request",
                    "上传正文读取失败",
                ))
            }
        }
    }
}

/// 头像完成端点复用同一套 grant 表单暂存：限体、流式计量与图片格式校验只在一处。
pub(crate) async fn stage_bytes(
    files: &PrivateFiles,
    app: crate::platform::applications::AppId,
    id: Uuid,
    request: Request,
) -> Result<(), StatusCode> {
    form::stage(files, app, id, request).await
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
    fn new(status: StatusCode, code: &str, message: &str) -> Self {
        Self {
            status,
            error: Some(ApiError {
                code: code.to_owned(),
                message: message.to_owned(),
                details: None,
            }),
        }
    }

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
