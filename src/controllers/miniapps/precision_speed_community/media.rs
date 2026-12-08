use axum::extract::FromRequestParts;
use axum::http::request::Parts;

use serde::Serialize;
use utoipa::ToSchema;

use std::sync::Arc;

use sha2::{Digest, Sha256};

use super::*;
use crate::{
    miniapps::precision_speed::community::{
        receipts,
        workflow::grants::{self, ReadError, Variant},
        workflow::reservation::{self, DraftSource, Intent},
    },
    platform::{auth::bearer, storage::PrivateFiles},
};

/// 配图是草稿的子资源：预留落在集合上，就绪与取消落在同一成员上。
pub(crate) const IMAGES: &str = "/me/drafts/{draftId}/images";
pub(crate) const IMAGE: &str = "/me/drafts/{draftId}/images/{imageId}";
/// 释放落在「本人的配图」这一层：一张图绑定到哪个帖子是服务端查出来的事实，不由路径指定。
pub(crate) const RELEASE: &str = "/me/images/{imageId}";
pub(crate) const GRANTS: &str = "/posts/{postId}/image-grants";
pub(crate) const BYTES: &str = "/images/{imageId}/{variant}";

/// 两要素路径：`{app}` 必须先按绑定解析（未知/停用/未绑定 `product: precision-speed`
/// 一律 `404`，且先于凭据），再取草稿键。
async fn bound(ctx: &AppContext, parts: &mut Parts) -> Result<(String, AppId, String), HttpError> {
    let Path((app, draft)) = Path::<(String, String)>::from_request_parts(parts, ctx)
        .await
        .map_err(|_| HttpError::from(Error::NotFound))?;
    let app_id = resolve_binding(ctx, parts, &app)?;
    Ok((app, app_id, draft))
}

async fn bound_image(
    ctx: &AppContext,
    parts: &mut Parts,
) -> Result<(String, AppId, String, Uuid), HttpError> {
    let Path((app, draft, image)) =
        Path::<(String, String, String)>::from_request_parts(parts, ctx)
            .await
            .map_err(|_| HttpError::from(Error::NotFound))?;
    let app_id = resolve_binding(ctx, parts, &app)?;
    let image = Uuid::parse_str(&image).map_err(|_| HttpError::from(Error::NotFound))?;
    Ok((app, app_id, draft, image))
}

/// 释放只用两个要素：应用绑定与配图标识（草稿与帖子由服务端按绑定记录查）。
async fn bound_release(
    ctx: &AppContext,
    parts: &mut Parts,
) -> Result<(String, AppId, Uuid), HttpError> {
    let Path((app, image)) = Path::<(String, String)>::from_request_parts(parts, ctx)
        .await
        .map_err(|_| HttpError::from(Error::NotFound))?;
    let app_id = resolve_binding(ctx, parts, &app)?;
    let image = Uuid::parse_str(&image).map_err(|_| HttpError::from(Error::NotFound))?;
    Ok((app, app_id, image))
}

fn resolve_binding(ctx: &AppContext, parts: &Parts, app: &str) -> Result<AppId, HttpError> {
    let binding = parts
        .extensions
        .get::<ResolveBinding>()
        .ok_or(HttpError::from(Error::Storage))?;
    binding(ctx, app)
        .map_err(|BindingUnavailable| HttpError::from(Error::Storage))?
        .ok_or_else(|| Error::NotFound.into())
}

/// 私有文件端口只在启用了对象写时可用；未装配按 `503` 保守失败，不把缺能力当成业务错误。
fn private_files(ctx: &AppContext) -> Result<Arc<PrivateFiles>, HttpError> {
    PrivateFiles::get(ctx).ok_or_else(|| Error::Storage.into())
}

#[utoipa::path(post, operation_id = "precisionSpeed.community.me.images.reserve", path = "/api/v1/apps/{app}/precision-speed/community/me/drafts/{draftId}/images", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("draftId" = String, Path, description = "不透明草稿标识"), ("Idempotency-Key" = String, Header, format = "uuid", pattern = "^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$")), security(("sessionBearer" = [])),
    request_body = ReserveImages,
    description = "一次签发 0–9 个私有上传槽，`slots` 顺序与输入严格一致。字段级非法返回 422，`details.issues[].index` 是 `images` 零基位置；槽或上传窗已过返回 409 `upload_expired`；已写入未封存的重放返回 409 与 `details.kind=\"reservation_not_replayable\"`。未封存槽的 `uploadUrl` 指向平台通用上传入口（`PUT /platform/files/{uploadId}`），与 `formFields.uploadGrant` 一起使用。",
    responses(
        (status = 201, description = "首次签发", body = ReservationSlots),
        (status = 200, description = "可复用原批次", body = ReservationSlots)))]
pub(crate) async fn reserve(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (app, app_id, draft) = bound(&ctx, &mut parts).await?;
    let access = Access::resolve(&ctx, app_id, &app, &parts.headers, true).await?;
    let action = action(&parts.headers)?;
    query::<NoQuery>(&parts)?;
    let input: ReserveImages = json_body(&ctx, Request::from_parts(parts, body)).await?;
    let expected = input.expected_revision()?;
    let specs = input.specs();
    let inputs = reservation::validated(&specs)?;
    let files = private_files(&ctx)?;
    let env = access.file_env(&ctx, &files);
    let reserved = access
        .writes(&ctx)?
        .reserve_images(
            &env,
            DraftSource {
                draft: &draft,
                expected_revision: expected,
            },
            &action,
            Intent::Confirm,
            &inputs,
        )
        .await?;
    // 首次签发才 201；同键重放复用原批次，仍是 200。
    let created = matches!(reserved, reservation::Reservations::First(_));
    let slots = ReservationSlots::project(reserved)?;
    Ok((
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        loco_rs::prelude::Json(slots),
    )
        .into_response())
}

#[utoipa::path(put, operation_id = "precisionSpeed.community.me.images.complete", path = "/api/v1/apps/{app}/precision-speed/community/me/drafts/{draftId}/images/{imageId}", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("draftId" = String, Path, description = "不透明草稿标识"), ("imageId" = String, Path, format = "uuid", description = "预留返回的槽标识")), security(("sessionBearer" = [])),
    request_body = CompleteImage,
    description = "正文必须是 `{}`：完全空正文返回 400，带任何成员返回 422。同槽同代次重复完成返回同一份截止，不产生第二个代次。`state:\"ready\"` 只表示精确代次已封存且未绑定。幂等性由槽与代次本身保证，因此不接受 `Idempotency-Key`：带了按 `422 invalid_input` 拒绝。",
    responses((status = 200, description = "精确代次已封存且未绑定", body = ImageCompletion)))]
pub(crate) async fn complete(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (app, app_id, draft, image) = bound_image(&ctx, &mut parts).await?;
    let access = Access::resolve(&ctx, app_id, &app, &parts.headers, true).await?;
    // 完成入口的幂等性由槽与代次本身保证，契约没有动作键；带了动作键说明误解了幂等语义，
    // 明确拒绝而不是默默忽略。
    reject_action(&parts.headers)?;
    query::<NoQuery>(&parts)?;
    let _: CompleteImage = json_body(&ctx, Request::from_parts(parts, body)).await?;
    let files = private_files(&ctx)?;
    let env = access.file_env(&ctx, &files);
    let until = access
        .writes(&ctx)?
        .complete_image(
            &env,
            DraftSource {
                draft: &draft,
                expected_revision: None,
            },
            image,
        )
        .await?;
    Ok(ok(ImageCompletion::ready(image, until)))
}

/// 取消一个仍可关闭的未绑定槽。
///
/// `DELETE` 的幂等性由槽标识本身保证：回执键直接取槽标识，因此同一槽重复取消重放同一份
/// 关闭结果（仍 `200`），不需要客户端另给动作键。被占用、错归属或跨草稿的槽不关闭，
/// 结果就是服务端实际关闭的那个槽。
#[utoipa::path(delete, operation_id = "precisionSpeed.community.me.images.cancel", path = "/api/v1/apps/{app}/precision-speed/community/me/drafts/{draftId}/images/{imageId}", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("draftId" = String, Path, description = "不透明草稿标识"), ("imageId" = String, Path, format = "uuid", description = "要取消的预留槽标识")), security(("sessionBearer" = [])),
    description = "取消一个仍可取消的未绑定槽，不删除已绑定证据，也不带正文。被占用、错归属或跨草稿的槽不关闭，也不做部分关闭，返回 `422 invalid_input` 且 `details.issues[].field` 为 `imageIds`；重复取消已关闭的槽仍 `200` 并返回同一份关闭结果，`cancelledImageIds` 至多一项。",
    responses((status = 200, description = "服务端实际关闭的槽，`cancelledImageIds` 至多一项", body = ImageCancellation)))]
pub(crate) async fn cancel(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (app, app_id, draft, image) = bound_image(&ctx, &mut parts).await?;
    let access = Access::resolve(&ctx, app_id, &app, &parts.headers, true).await?;
    reject_action(&parts.headers)?;
    query::<NoQuery>(&parts)?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    let action = receipts::Action::new(&image.to_string())?;
    let files = private_files(&ctx)?;
    let env = access.file_env(&ctx, &files);
    let closed = access
        .writes(&ctx)?
        .cancel_images(
            &env,
            DraftSource {
                draft: &draft,
                expected_revision: None,
            },
            &action,
            Intent::Confirm,
            &[image],
        )
        .await?
        .ok_or(Error::Conflict)?;
    Ok(ok(ImageCancellation::closed(closed)))
}

/// 图票里的字节地址必须用已登记的应用键拼装：不采信 `Host`/转发头，也不含主机名。
pub(crate) fn bytes_base(app: &str) -> String {
    PREFIX.replace("{app}", app)
}

/// 释放回执：只有这张图本身的标识。
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImageRelease {
    /// 服务端实际释放的配图标识；同一动作键重放同一份回执。
    pub(crate) released_image_id: String,
}

impl ImageRelease {
    pub(crate) fn released(id: Uuid) -> Self {
        Self {
            released_image_id: id.to_string(),
        }
    }
}

/// 释放一张已绑定到本人帖子的配图，不删帖；重复释放同键重放同一份回执。
///
/// 未知、非本人、已释放后换新动作键（不再有绑定可释放）与从未绑定的槽一律 `404`，
/// 不区分「不存在」与「不是你的」；待审在途的版本 `409`：整组正在按连续位置受理与收敛。
#[utoipa::path(delete, operation_id = "precisionSpeed.community.me.images.release", path = "/api/v1/apps/{app}/precision-speed/community/me/images/{imageId}", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("imageId" = String, Path, format = "uuid", description = "要释放的已绑定配图槽标识"), ("Idempotency-Key" = String, Header, format = "uuid", pattern = "^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$")), security(("sessionBearer" = [])),
    description = "只释放引用与这张图在当版清单中的位置，不删除帖子、不改帖版；该图此后不再计入帖子也不再占草稿配额，字节按回收策略回收。同一动作键重放同一份回执，换新动作键且已无绑定可释放时回 `404`。",
    responses((status = 200, description = "已释放引用；`releasedImageId` 就是请求的配图标识", body = ImageRelease)))]
pub(crate) async fn release(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (app, app_id, image) = bound_release(&ctx, &mut parts).await?;
    let access = Access::resolve(&ctx, app_id, &app, &parts.headers, true).await?;
    let action = action(&parts.headers)?;
    query::<NoQuery>(&parts)?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    let files = private_files(&ctx)?;
    let env = access.file_env(&ctx, &files);
    access
        .writes(&ctx)?
        .release_image(&env, &action, image)
        .await?;
    Ok(ok(ImageRelease::released(image)))
}

#[utoipa::path(post, operation_id = "precisionSpeed.community.imageGrants.create", path = "/api/v1/apps/{app}/precision-speed/community/posts/{postId}/image-grants", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("postId" = String, Path, description = "不透明业务标识")), security((), ("sessionBearer" = [])),
    request_body = GrantImageReads,
    description = "按读者与用途签发 300 秒不透明图票：`public` 认当前公开版，`mine` 认本人当前未删除未下架的版（含待审精确候选），`report` 认当前维护角色与该帖有效证据版及保留期。任一 `imageId` 不满足依据即整单 404，不做部分签发；合法但非维护者申请案件图同为 404，不用 403 暴露存在性。",
    responses((status = 201, description = "已提交签发；`images` 顺序与请求一致", body = ImageGrant)))]
pub(crate) async fn grant(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (app, app_id, post) = bound_post(&ctx, &mut parts).await?;
    let access = Access::resolve(&ctx, app_id, &app, &parts.headers, false).await?;
    reject_action(&parts.headers)?;
    query::<NoQuery>(&parts)?;
    let input: GrantImageReads = json_body(&ctx, Request::from_parts(parts, body)).await?;
    let request = input.validated()?;
    let files = private_files(&ctx)?;
    let issued = grants::issue(&ctx.db, &files, app_id, access.session(), post, &request).await?;
    Ok((
        StatusCode::CREATED,
        loco_rs::prelude::Json(ImageGrant::issued(&bytes_base(&app), issued)),
    )
        .into_response())
}

async fn bound_post(
    ctx: &AppContext,
    parts: &mut Parts,
) -> Result<(String, AppId, Uuid), HttpError> {
    let Path((app, post)) = Path::<(String, String)>::from_request_parts(parts, ctx)
        .await
        .map_err(|_| HttpError::from(Error::NotFound))?;
    let app_id = resolve_binding(ctx, parts, &app)?;
    let post = Uuid::parse_str(&post).map_err(|_| HttpError::from(Error::NotFound))?;
    Ok((app, app_id, post))
}

/// 取字节只认图票，凭据由 `security(imageTicket)` 表达，不另列 `Authorization` 参数。
#[utoipa::path(get, operation_id = "precisionSpeed.community.images.read", path = "/api/v1/apps/{app}/precision-speed/community/images/{imageId}/{variant}", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("imageId" = String, Path, format = "uuid", description = "图票覆盖的槽标识"), ("variant" = String, Path, description = "`thumb`｜`full`，必须与图票一致")),
    security(("imageTicket" = [])),
    description = "只认单值 Bearer 图票。读字节前后各开一次只读一致快照复核票、当版、会话/角色、案件与精确 F1 出处；两次快照之间只读净化对象，不持库锁。失败一律空体、不返回挑战头。",
    responses(
        (status = 200, description = "净化后的精确代次字节", content((Vec<u8> = "image/jpeg"), (Vec<u8> = "image/png"))),
        (status = 400, description = "带查询参数、带正文或畸形变体段"),
        (status = 401, description = "缺失、多值、错方案或拿会话凭据冒充图票"),
        (status = 404, description = "票过期或已撤销、票与图不匹配、依据失权"),
        (status = 416, description = "读者本来有权却带 `Range`；无权仍按 404"),
        (status = 503, description = "依赖或对象暂时不可读")
    ))]
pub(crate) async fn bytes(State(ctx): State<AppContext>, request: Request) -> Response {
    match read_bytes(&ctx, request).await {
        Ok(response) => response,
        Err(status) => status.into_response(),
    }
}

/// 字节端点的全部失败出口都是空体与状态码：不区分「不存在」与「不是你的」，也不发挑战头。
async fn read_bytes(
    ctx: &AppContext,
    request: Request,
) -> std::result::Result<Response, StatusCode> {
    let (mut parts, body) = request.into_parts();
    let Path((app, image, variant)) =
        Path::<(String, String, String)>::from_request_parts(&mut parts, ctx)
            .await
            .map_err(|_| StatusCode::NOT_FOUND)?;
    let app_id = resolve_binding(ctx, &parts, &app).map_err(|_| StatusCode::NOT_FOUND)?;
    // 只认单值 Bearer 图票：这里不解析会话，也不接受其它凭据方案。
    let token = bearer(&parts.headers).ok_or(StatusCode::UNAUTHORIZED)?;
    let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
    let headers = parts.headers.clone();
    if parts.uri.query().is_some() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let variant = Variant::parse(&variant).ok_or(StatusCode::BAD_REQUEST)?;
    empty_body(ctx, Request::from_parts(parts, body))
        .await
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    let image = Uuid::parse_str(&image).map_err(|_| StatusCode::NOT_FOUND)?;
    let ticket = grants::ticket(&ctx.db, app_id, digest)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        // 摘要不存在（含拿会话凭据冒充）与「票已过期」必须分开。
        .ok_or(StatusCode::UNAUTHORIZED)?;
    if !ticket.covers(image, variant) {
        return Err(StatusCode::NOT_FOUND);
    }
    let files = private_files(ctx).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    match grants::read(&ctx.db, &files, &ticket, image, &headers).await {
        Ok(response) => Ok(response),
        Err(ReadError::Denied) => Err(StatusCode::NOT_FOUND),
        Err(ReadError::Range) => Err(StatusCode::RANGE_NOT_SATISFIABLE),
        Err(ReadError::Unavailable) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}
