use axum::{body::to_bytes, http::HeaderValue};
use sea_orm::prelude::Uuid;

use super::*;
use crate::{
    dtos::profile_privacy::{AvatarCompletion, AvatarUpload, ReserveAvatar},
    platform::{
        storage::{PrivateFiles, images::MAX_FULL_BYTES},
        users::avatar,
    },
};

// 平台能力都在 `/platform` 命名空间下：第一段永远是模块名。
pub(crate) const RESERVE_PATH: &str = "/api/v1/apps/{app}/platform/avatar/uploads";
pub(crate) const COMPLETE_PATH: &str = "/api/v1/apps/{app}/platform/avatar/uploads/{uploadId}";
pub(crate) const AVATAR_PATH: &str = "/api/v1/apps/{app}/platform/avatar";

#[utoipa::path(post, operation_id = "platform.avatar.reserveUpload", path = "/api/v1/apps/{app}/platform/avatar/uploads", tag = "platform-avatar",
    params(("app" = String, Path, description = "已启用头像的小程序")),
    security(("sessionBearer" = [])), request_body = ReserveAvatar,
    description = "仅接受不超过 4096 字节的 JSON，不接受查询参数；带查询键返回 422，`details.issues[].key` 指明键名。返回的同源地址用于现有 F1 multipart 接口，先提交 uploadGrant 再提交 file。",
    responses((status=201, description="已预留私有上传", body=AvatarUpload)))]
pub(crate) async fn reserve(
    extracted: std::result::Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    request: Request,
) -> Http<(StatusCode, Json<AvatarUpload>)> {
    let key = path(extracted)?;
    let (sessions, _) = resolve(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, request.headers()).await?;
    no_query(request.uri())?;
    let mut types = request.headers().get_all(header::CONTENT_TYPE).iter();
    if !types
        .next()
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<mime::Mime>().ok())
        .is_some_and(|m| {
            m.type_() == mime::APPLICATION && m.subtype() == mime::JSON && m.suffix().is_none()
        })
        || types.next().is_some()
    {
        return Err(HttpError(StatusCode::UNSUPPORTED_MEDIA_TYPE, None));
    }
    let body = to_bytes(request.into_body(), 4096)
        .await
        .map_err(body_error)?;
    let raw: &RawValue =
        serde_json::from_slice(&body).map_err(|_| HttpError(StatusCode::BAD_REQUEST, None))?;
    let input: ReserveAvatar =
        serde_json::from_str(raw.get()).map_err(|_| PrivacyError::InvalidInput)?;
    if i64::from(input.size_bytes) > MAX_FULL_BYTES as i64 {
        return Err(HttpError(StatusCode::PAYLOAD_TOO_LARGE, None));
    }
    let mut form = avatar::reserve(&ctx, &key, &actor, input).await?;
    // 字节直接提交到本组的完成端点；旧 F1 multipart 路径要退役，不再回给它。
    // 不能拿 `RESERVE_PATH` 拼响应：它是路由模板常量，含 `{app}` 占位符，客户端拿到
    // 不可用的地址。这里用实际应用键，与 `platform.files.reserve` 的拼法一致。
    form.upload_url = format!(
        "/api/v1/apps/{key}/platform/avatar/uploads/{}",
        form.slot.id
    );
    Ok((StatusCode::CREATED, Json(form.into())))
}

fn body_error(error: axum::Error) -> HttpError {
    if std::error::Error::source(&error)
        .is_some_and(|err| err.is::<http_body_util::LengthLimitError>())
    {
        HttpError(StatusCode::PAYLOAD_TOO_LARGE, None)
    } else {
        HttpError(StatusCode::BAD_REQUEST, None)
    }
}

#[utoipa::path(put, operation_id = "platform.avatar.completeUpload", path = "/api/v1/apps/{app}/platform/avatar/uploads/{uploadId}", tag = "platform-avatar",
    params(("app" = String, Path, description="已启用头像的小程序"), ("uploadId" = String, Path, format="uuid", description="本人预留标识")),
    security(("sessionBearer" = [])),
    request_body(content = crate::dtos::private_files::UploadMultipart, content_type = "multipart/form-data", description = "先传 uploadGrant，再传唯一的 file"),
    description="提交字节即完成：暂存、净化封存并送审。不接受查询参数；带查询键返回 422，`details.issues[].key` 指明键名。同一有效完成重放返回原头像与修订快照，不重新提交审核。",
    responses((status=202, description="精确净化代次已持久登记审核，仍不可读", body=AvatarCompletion)))]
pub(crate) async fn complete(
    extracted: std::result::Result<Path<(String, Uuid)>, PathRejection>,
    State(ctx): State<AppContext>,
    request: Request,
) -> Http<(StatusCode, Json<AvatarCompletion>)> {
    let (key, id) = path(extracted)?;
    let (sessions, _) = resolve(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, request.headers()).await?;
    no_query(request.uri())?;
    // 暂存沿用 F1 的 grant 表单校验（限体、流式计量、图片格式），随后封存并送审。
    let files = PrivateFiles::get(&ctx).ok_or(PrivacyError::NotFound)?;
    let app = actor.app_id();
    let _permit = files
        .admit_request(app)
        .map_err(|error| HttpError(error.status(), None))?;
    match crate::controllers::platform::private_files::stage_bytes(&files, app, id, request).await {
        Ok(()) => {}
        // 重放不经暂存：已封存返回 409；头像行被提升为 active 或 rejected 后退出了
        // `miniapp_profile_avatar_live_uploads` 视图（只含 reserved/pending），暂存因此返回 404。
        // 两者都交由 avatar::complete 按会话与回执复核，它才是重放的授权点。
        Err(status) if status == StatusCode::CONFLICT || status == StatusCode::NOT_FOUND => {}
        Err(status) => return Err(HttpError(status, None)),
    }
    Ok((
        StatusCode::ACCEPTED,
        Json(avatar::complete(&ctx, &actor, id).await?),
    ))
}

#[utoipa::path(get, operation_id = "platform.avatar.read", path = "/api/v1/apps/{app}/platform/avatar", tag = "platform-avatar",
    params(("app" = String, Path, description="已启用头像的小程序")),
    security(("sessionBearer" = [])),
    description="仅经有效本人会话读取当前有权的净化图，最多 5 MiB。不接受查询参数，带查询键返回 422 并在 `details.issues[].key` 指明键名。有权限时带 Range 返回 416；无重定向，不支持 HEAD。",
    responses((status=200, description="完整净化图", content((Vec<u8> = "image/jpeg"), (Vec<u8> = "image/png")), headers(("X-Content-Type-Options" = String, description="nosniff"))))) ]
pub(crate) async fn read(
    extracted: std::result::Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    request: Request,
) -> Http<Response> {
    let key = path(extracted)?;
    let (sessions, _) = resolve(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, request.headers()).await?;
    no_query(request.uri())?;
    avatar::read(&ctx, &actor, request.headers())
        .await
        .map_err(|e| match e {
            avatar::ReadError::Range => HttpError(StatusCode::RANGE_NOT_SATISFIABLE, None),
            avatar::ReadError::Privacy(error) => error.into(),
        })
}

#[utoipa::path(head, path = "/api/v1/apps/{app}/platform/avatar", tag = "platform-avatar",
    operation_id = "platform.avatar.head", params(("app" = String, Path, description="应用键")),
    responses((status=405, description="不支持 HEAD，不检查会话或对象存在性",
        headers(("Allow" = String, description="GET, DELETE")))))]
pub(crate) async fn head() -> impl IntoResponse {
    (
        [(header::ALLOW, HeaderValue::from_static("GET, DELETE"))],
        StatusCode::METHOD_NOT_ALLOWED,
    )
}

#[utoipa::path(delete, operation_id = "platform.avatar.delete", path = "/api/v1/apps/{app}/platform/avatar", tag = "platform-avatar",
    params(("app" = String, Path, description="已启用头像的小程序")), security(("sessionBearer" = [])),
    responses((status=204, description="已断读并登记释放，重复清除同样返回 204")))]
pub(crate) async fn delete(
    extracted: std::result::Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    headers: HeaderMap,
) -> Http<StatusCode> {
    let key = path(extracted)?;
    let (sessions, _) = resolve(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, &headers).await?;
    avatar::delete(&ctx, &actor).await?;
    Ok(StatusCode::NO_CONTENT)
}
