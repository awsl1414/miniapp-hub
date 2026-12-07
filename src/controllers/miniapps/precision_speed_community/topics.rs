use super::{
    AppContext, HttpError, Request, Response, State, debug_handler, empty_body, ok, query,
    reject_action, resolve, resource_id,
};
use crate::{
    dtos::precision_speed_community::{PageQuery, TopicFeed, TopicSearch, TopicSearchQuery},
    miniapps::precision_speed::community::{posts::topic_reads, topics::reads},
};

#[utoipa::path(get, operation_id = "precisionSpeed.community.topics.search", path = "/api/v1/apps/{app}/precision-speed/community/topics", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), TopicSearchQuery), security((), ("sessionBearer" = [])),
    description = "公开搜索话题：可带可选会话（A）按本人视角计数配额，不带仍然匿名。未知查询参数返回 422，`details.issues[].key` 指明键名。",
    responses((status = 200, description = "话题搜索结果", body = TopicSearch)))]
#[debug_handler]
pub(crate) async fn search(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, _) = resolve(&ctx, &mut parts, false, false).await?;
    reject_action(&parts.headers)?;
    let input: TopicSearchQuery = query(&parts)?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    Ok(ok(TopicSearch::new(
        reads::search(&ctx.db, access.viewer.app, input.text(), input.limit()?).await?,
        access.community.now()?,
    )))
}

#[utoipa::path(get, operation_id = "precisionSpeed.community.topics.posts.list", path = "/api/v1/apps/{app}/precision-speed/community/topics/{topicId}/posts", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("topicId" = String, Path, description = "不透明话题标识"), PageQuery), security((), ("sessionBearer" = [])),
    description = "未知查询参数返回 422，`details.issues[].key` 指明键名。",
    responses((status = 200, description = "话题及公开帖子；已知零帖返回空页", body = TopicFeed)))]
#[debug_handler]
pub(crate) async fn posts(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, id) = resolve(&ctx, &mut parts, true, false).await?;
    reject_action(&parts.headers)?;
    let id = resource_id(id)?;
    let page: PageQuery = query(&parts)?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    Ok(ok(TopicFeed::from(
        topic_reads::topic_feed(
            &ctx.db,
            access.viewer,
            id,
            access.community.now()?,
            page.limit()?,
            page.cursor.as_deref(),
        )
        .await?,
    )))
}
