mod http;
pub(crate) mod media;
pub(crate) mod moderation;
pub(crate) mod topics;

use axum::{
    Extension,
    extract::{FromRequestParts, Request},
    http::{StatusCode, header},
    middleware::{Next, from_fn},
    response::IntoResponse,
};
use loco_rs::prelude::{AppContext, Path, Response, Routes, State, debug_handler, get, post};
use sea_orm::prelude::Uuid;

use crate::{
    dtos::precision_speed_community::*,
    miniapps::precision_speed::community::{
        moderation::Maintainer,
        policy::Error,
        posts::{
            PageScope, Post, Reply as StoredReply, nickname, submission::draft_id, topic_reads,
        },
        workflow::{
            Mutation,
            admission::{Accepted, Images},
            reservation::FileEnv,
            topics::TopicSubmission,
        },
    },
    platform::{applications::AppId, storage::PrivateFiles},
};
use http::{Access, HttpError, action, empty_body, json_body, ok, query, reject_action};

pub(crate) const TAG: &str = "precision-speed-community";

pub const PREFIX: &str = "/api/v1/apps/{app}/precision-speed/community";

#[derive(Debug)]
pub struct BindingUnavailable;

pub type ResolveBinding = fn(&AppContext, &str) -> Result<Option<AppId>, BindingUnavailable>;

pub fn routes(resolve_binding: ResolveBinding) -> Routes {
    Routes::new()
        .prefix(PREFIX)
        .add("/posts", get(feed).post(submit))
        .add("/posts/{postId}", get(show).delete(remove_post))
        .add("/posts/{postId}/replies", get(replies).post(reply))
        .add("/posts/{postId}/submissions", post(revise))
        .add("/replies/{replyId}", axum::routing::delete(remove_reply))
        .add(
            "/reports",
            get(moderation::reports).post(moderation::report),
        )
        .add("/reports/{reportId}", get(moderation::report_detail))
        .add(
            "/reports/{reportId}/resolution",
            post(moderation::resolve_report),
        )
        .add("/me/posts", get(mine))
        .add("/me/posts/{postId}", get(owner_post))
        .add("/me/drafts/{draftId}/submission", get(draft_status))
        .add(media::RESERVE, post(media::reserve))
        .add(media::COMPLETE, post(media::complete))
        .add(media::CANCEL, post(media::cancel))
        .add(media::GRANTS, post(media::grant))
        .add(media::BYTES, get(media::bytes))
        .add("/me/context", get(context))
        .add("/topics", get(topics::search))
        .add("/topics/{topicId}/posts", get(topics::posts))
        .layer(Extension(resolve_binding))
        .layer(from_fn(no_store))
}

/// 把「提供了清单」与已装好的私有文件端口拼成受理输入。
///
/// 纯文字帖不碰媒体端口，所以媒体未装配时只有带图提交会保守失败（`503`）。
fn image_input<'a>(
    ids: Option<&'a [Uuid]>,
    env: Option<&'a FileEnv<'a>>,
) -> Result<Option<Images<'a>>, HttpError> {
    match (ids, env) {
        (None, _) => Ok(None),
        (Some(ids), Some(env)) => Ok(Some(Images { env, ids })),
        (Some(_), None) => Err(Error::Storage.into()),
    }
}

/// 待审受理用 `202`，其余提交仍按新建/重放区分 `201`/`200`。
fn submitted(result: Accepted) -> Response {
    match result {
        Accepted::Text(result) => created(result),
        Accepted::Pending(result) => accepted(result),
    }
}

async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    // 字节端点须回 `private, no-store`（允许中间缓存分区保存），显式声明优先。
    if !response.headers().contains_key(header::CACHE_CONTROL) {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-store"),
        );
    }
    response
}

async fn resolve(
    ctx: &AppContext,
    parts: &mut axum::http::request::Parts,
    resource: bool,
    authenticated: bool,
) -> Result<(Access, Option<String>), HttpError> {
    let (app, app_id, id) = bound_app(ctx, parts, resource).await?;
    Ok((
        Access::resolve(ctx, app_id, &app, &parts.headers, authenticated).await?,
        id,
    ))
}

async fn bound_app(
    ctx: &AppContext,
    parts: &mut axum::http::request::Parts,
    resource: bool,
) -> Result<(String, AppId, Option<String>), HttpError> {
    let (app, id): (String, Option<String>) = if resource {
        let Path((app, id)) = Path::<(String, String)>::from_request_parts(parts, ctx)
            .await
            .map_err(|_| Error::NotFound)?;
        (app, Some(id))
    } else {
        let Path(app) = Path::<String>::from_request_parts(parts, ctx)
            .await
            .map_err(|_| Error::NotFound)?;
        (app, None)
    };
    let binding = parts
        .extensions
        .get::<ResolveBinding>()
        .ok_or(Error::Storage)?;
    let app_id = binding(ctx, &app)
        .map_err(|BindingUnavailable| Error::Storage)?
        .ok_or(Error::NotFound)?;
    Ok((app, app_id, id))
}

fn resource_id(id: Option<String>) -> Result<Uuid, HttpError> {
    id.and_then(|id| Uuid::parse_str(&id).ok())
        .ok_or_else(|| Error::NotFound.into())
}

fn created<T: serde::Serialize>(result: Mutation<T>) -> Response {
    let status = if result.replayed {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    (status, loco_rs::prelude::Json(result.data)).into_response()
}

/// 带图受理只在提交事务确认提交后才算发生，所以新内容与重放都用 `202`：
/// `202` 只说明受理已提交，不等于图片审核有结论。
fn accepted<T: serde::Serialize>(result: Mutation<T>) -> Response {
    (StatusCode::ACCEPTED, loco_rs::prelude::Json(result.data)).into_response()
}

#[utoipa::path(get, operation_id = "precisionSpeedCommunityListPosts", path = "/api/v1/apps/{app}/precision-speed/community/posts", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), FeedQuery), security((), ("sessionBearer" = [])),
    description = "未知查询参数返回 422，`details.issues[].key` 指明键名。",
    responses((status = 200, description = "公开帖子列表", body = Page<PostSummary>)))]
#[debug_handler]
pub(crate) async fn feed(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, _id) = resolve(&ctx, &mut parts, false, false).await?;
    reject_action(&parts.headers)?;
    let FeedQuery {
        category,
        limit,
        cursor,
    } = query(&parts)?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    let limit = PageQuery {
        limit,
        cursor: None,
    }
    .limit()?;
    let page = topic_reads::feed_with_topics(
        &ctx.db,
        access.viewer,
        &access.community.cursors,
        category,
        access.community.now()?,
        limit,
        cursor.as_deref(),
    )
    .await?;
    Ok(ok(page))
}

#[utoipa::path(get, operation_id = "precisionSpeedCommunityGetPost", path = "/api/v1/apps/{app}/precision-speed/community/posts/{postId}", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("postId" = String, Path, description = "不透明业务标识")), security((), ("sessionBearer" = [])),
    responses((status = 200, description = "公开帖子详情", body = PostDetail)))]
#[debug_handler]
pub(crate) async fn show(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, id) = resolve(&ctx, &mut parts, true, false).await?;
    reject_action(&parts.headers)?;
    query::<NoQuery>(&parts)?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    Ok(ok(topic_reads::detail_with_topics(
        &ctx.db,
        access.viewer,
        resource_id(id)?,
    )
    .await?))
}

#[utoipa::path(get, operation_id = "precisionSpeedCommunityListReplies", path = "/api/v1/apps/{app}/precision-speed/community/posts/{postId}/replies", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("postId" = String, Path, description = "不透明业务标识"), PageQuery), security((), ("sessionBearer" = [])),
    description = "未知查询参数返回 422，`details.issues[].key` 指明键名。",
    responses((status = 200, description = "公开回复列表", body = Page<Reply>)))]
#[debug_handler]
pub(crate) async fn replies(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, id) = resolve(&ctx, &mut parts, true, false).await?;
    reject_action(&parts.headers)?;
    let id = resource_id(id)?;
    let page: PageQuery = query(&parts)?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    let scan = access.community.cursors.scan(
        PageScope::Replies(id),
        access.viewer,
        access.community.now()?,
        page.limit()?,
        page.cursor.as_deref(),
    )?;
    Ok(ok(StoredReply::public_replies(
        &ctx.db,
        access.viewer,
        id,
        scan,
    )
    .await?))
}

#[utoipa::path(post, operation_id = "precisionSpeedCommunityCreatePost", path = "/api/v1/apps/{app}/precision-speed/community/posts", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("Idempotency-Key" = String, Header, min_length = 1, max_length = 128, pattern = "^[!-~]+$"), ("X-Mutation-Started-At-Ms" = String, Header, pattern = "^[0-9]+$", description = "当次动作开始时的 UTC 毫秒")), security(("sessionBearer" = [])),
    request_body = CreatePost, responses((status = 200, description = "创建文字帖子", body = Submission), (status = 201, description = "新内容已公开", body = Submission)))]
#[debug_handler]
pub(crate) async fn submit(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, _id) = resolve(&ctx, &mut parts, false, true).await?;
    let action = action(&parts.headers)?;
    query::<NoQuery>(&parts)?;
    let input: CreatePost = json_body(&ctx, Request::from_parts(parts, body)).await?;
    let unsupported = input.unsupported();
    if !unsupported.is_empty() {
        return Err(HttpError::Unsupported(unsupported));
    }
    let ids = input.images()?;
    let files = ids.as_ref().and_then(|_| PrivateFiles::get(&ctx));
    let env = files.as_ref().map(|files| access.file_env(&ctx, files));
    let images = image_input(ids.as_deref(), env.as_ref())?;
    let (draft, topics) = input.validated()?;
    let choices = topics.as_deref().map(topic_choices);
    let submission = match choices.as_deref() {
        Some(items) => TopicSubmission::First(draft, items),
        None => TopicSubmission::FirstOmitted(draft),
    };
    Ok(submitted(
        access
            .writes(&ctx)?
            .submit_with_images(action, submission, images)
            .await?,
    ))
}

#[utoipa::path(post, operation_id = "precisionSpeedCommunityRevisePost", path = "/api/v1/apps/{app}/precision-speed/community/posts/{postId}/submissions", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("postId" = String, Path, description = "不透明业务标识"), ("Idempotency-Key" = String, Header, min_length = 1, max_length = 128, pattern = "^[!-~]+$"), ("X-Mutation-Started-At-Ms" = String, Header, pattern = "^[0-9]+$", description = "当次动作开始时的 UTC 毫秒")), security(("sessionBearer" = [])),
    request_body = RevisePost, responses((status = 200, description = "以当前版本重提文字帖子", body = Submission), (status = 201, description = "新内容已公开", body = Submission)))]
#[debug_handler]
pub(crate) async fn revise(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, id) = resolve(&ctx, &mut parts, true, true).await?;
    let action = action(&parts.headers)?;
    let post_id = resource_id(id)?;
    query::<NoQuery>(&parts)?;
    let input: RevisePost = json_body(&ctx, Request::from_parts(parts, body)).await?;
    let unsupported = input.unsupported();
    if !unsupported.is_empty() {
        return Err(HttpError::Unsupported(unsupported));
    }
    let ids = input.images()?;
    let files = ids.as_ref().and_then(|_| PrivateFiles::get(&ctx));
    let env = files.as_ref().map(|files| access.file_env(&ctx, files));
    let images = image_input(ids.as_deref(), env.as_ref())?;
    let choices = input.choices();
    let submission = input.validated(post_id, choices.as_deref())?;
    Ok(submitted(
        access
            .writes(&ctx)?
            .submit_with_images(action, submission, images)
            .await?,
    ))
}

#[utoipa::path(post, operation_id = "precisionSpeedCommunityCreateReply", path = "/api/v1/apps/{app}/precision-speed/community/posts/{postId}/replies", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("postId" = String, Path, description = "不透明业务标识"), ("Idempotency-Key" = String, Header, min_length = 1, max_length = 128, pattern = "^[!-~]+$"), ("X-Mutation-Started-At-Ms" = String, Header, pattern = "^[0-9]+$", description = "当次动作开始时的 UTC 毫秒")), security(("sessionBearer" = [])),
    request_body = CreateReply, responses((status = 200, description = "回复公开帖子", body = CreatedReply), (status = 201, description = "新内容已公开", body = CreatedReply)))]
#[debug_handler]
pub(crate) async fn reply(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, id) = resolve(&ctx, &mut parts, true, true).await?;
    let action = action(&parts.headers)?;
    let id = resource_id(id)?;
    query::<NoQuery>(&parts)?;
    let input: CreateReply = json_body(&ctx, Request::from_parts(parts, body)).await?;
    Ok(created(
        access
            .writes(&ctx)?
            .reply(action, id, input.validated()?)
            .await?,
    ))
}

#[utoipa::path(delete, operation_id = "precisionSpeedCommunityDeletePost", path = "/api/v1/apps/{app}/precision-speed/community/posts/{postId}", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("postId" = String, Path, description = "不透明业务标识"), RemoveQuery, ("Idempotency-Key" = String, Header, min_length = 1, max_length = 128, pattern = "^[!-~]+$"), ("X-Mutation-Started-At-Ms" = String, Header, pattern = "^[0-9]+$", description = "当次动作开始时的 UTC 毫秒")), security(("sessionBearer" = [])),
    description = "未知查询参数返回 422，`details.issues[].key` 指明键名。",
    responses((status = 200, description = "删除本人帖子", body = Removal)))]
#[debug_handler]
pub(crate) async fn remove_post(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, id) = resolve(&ctx, &mut parts, true, true).await?;
    let action = action(&parts.headers)?;
    let id = resource_id(id)?;
    let (expected, unpublished_only) = query::<RemoveQuery>(&parts)?.validated()?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    Ok(ok(access
        .writes(&ctx)?
        .remove_topic_post(action, id, expected, unpublished_only)
        .await?))
}

#[utoipa::path(delete, operation_id = "precisionSpeedCommunityDeleteReply", path = "/api/v1/apps/{app}/precision-speed/community/replies/{replyId}", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("replyId" = String, Path, description = "不透明业务标识"), ("Idempotency-Key" = String, Header, min_length = 1, max_length = 128, pattern = "^[!-~]+$"), ("X-Mutation-Started-At-Ms" = String, Header, pattern = "^[0-9]+$", description = "当次动作开始时的 UTC 毫秒")), security(("sessionBearer" = [])),
    responses((status = 200, description = "删除本人回复", body = Removal)))]
#[debug_handler]
pub(crate) async fn remove_reply(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, id) = resolve(&ctx, &mut parts, true, true).await?;
    let action = action(&parts.headers)?;
    let id = resource_id(id)?;
    query::<NoQuery>(&parts)?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    Ok(ok(access.writes(&ctx)?.remove_reply(action, id).await?))
}

#[utoipa::path(get, operation_id = "precisionSpeedCommunityListMyPosts", path = "/api/v1/apps/{app}/precision-speed/community/me/posts", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), PageQuery), security(("sessionBearer" = [])),
    description = "未知查询参数返回 422，`details.issues[].key` 指明键名。",
    responses((status = 200, description = "本人帖子列表", body = Page<AuthorSummary>)))]
#[debug_handler]
pub(crate) async fn mine(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, _id) = resolve(&ctx, &mut parts, false, true).await?;
    reject_action(&parts.headers)?;
    let page: PageQuery = query(&parts)?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    let scan = access.community.cursors.scan(
        PageScope::Mine,
        access.viewer,
        access.community.now()?,
        page.limit()?,
        page.cursor.as_deref(),
    )?;
    Ok(ok(Post::mine(&ctx.db, access.author()?, scan).await?))
}

#[utoipa::path(get, operation_id = "precisionSpeedCommunityGetMyPost", path = "/api/v1/apps/{app}/precision-speed/community/me/posts/{postId}", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("postId" = String, Path, description = "不透明业务标识")), security(("sessionBearer" = [])),
    responses((status = 200, description = "本人帖子详情", body = AuthorDetail)))]
#[debug_handler]
pub(crate) async fn owner_post(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, id) = resolve(&ctx, &mut parts, true, true).await?;
    reject_action(&parts.headers)?;
    query::<NoQuery>(&parts)?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    Ok(ok(Post::owner_post(
        &ctx.db,
        access.author()?,
        resource_id(id)?,
    )
    .await?))
}

#[utoipa::path(get, operation_id = "precisionSpeedCommunityGetDraftSubmission", path = "/api/v1/apps/{app}/precision-speed/community/me/drafts/{draftId}/submission", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("draftId" = String, Path, description = "不透明业务标识")), security(("sessionBearer" = [])),
    responses((status = 200, description = "查询本人草稿的提交状态", body = DraftStatus)))]
#[debug_handler]
pub(crate) async fn draft_status(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, id) = resolve(&ctx, &mut parts, true, true).await?;
    reject_action(&parts.headers)?;
    query::<NoQuery>(&parts)?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    let draft = draft_id(id.ok_or(Error::NotFound)?)?;
    Ok(ok(
        Post::draft_status(&ctx.db, access.author()?, &draft).await?
    ))
}

#[utoipa::path(get, operation_id = "precisionSpeedCommunityGetContext", path = "/api/v1/apps/{app}/precision-speed/community/me/context", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)), security(("sessionBearer" = [])),
    responses((status = 200, description = "查询当前会话的社区昵称与维护能力；`canModerate` 读当前应用的维护角色表", body = Context)))]
#[debug_handler]
pub(crate) async fn context(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, _id) = resolve(&ctx, &mut parts, false, true).await?;
    reject_action(&parts.headers)?;
    query::<NoQuery>(&parts)?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    let author = access.author()?;
    Ok(ok(Context {
        nickname: nickname(&ctx.db, author).await?,
        can_moderate: Maintainer::holds(&ctx.db, author).await?,
    }))
}
