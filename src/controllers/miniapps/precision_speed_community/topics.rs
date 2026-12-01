use super::{
    AppContext, HttpError, Request, Response, State, bound_app, debug_handler, empty_body, ok,
    query, reject_action, resolve, resource_id,
};
use crate::{
    dtos::precision_speed_community::{PageQuery, TopicFeed, TopicSearch, TopicSearchQuery},
    miniapps::precision_speed::community::{
        Community,
        policy::{Error, Viewer},
        posts::topic_reads,
        topics::reads,
    },
};

#[utoipa::path(get, operation_id = "precisionSpeedCommunitySearchTopics", path = "/api/v1/apps/{app}/precision-speed/community/topics", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), TopicSearchQuery), security(()),
    responses((status = 200, description = "匿名搜索公开话题", body = TopicSearch)))]
#[debug_handler]
pub(crate) async fn search(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (_, app, _) = bound_app(&ctx, &mut parts, false).await?;
    let community = Community::get(&ctx).ok_or(Error::Storage)?;
    community.admit(Viewer { app, user: None })?;
    reject_action(&parts.headers)?;
    let input: TopicSearchQuery = query(&ctx, &mut parts).await?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    Ok(ok(TopicSearch::from(
        reads::search(&ctx.db, app, input.text(), input.limit()?).await?,
    )))
}

#[utoipa::path(get, operation_id = "precisionSpeedCommunityListTopicPosts", path = "/api/v1/apps/{app}/precision-speed/community/topics/{topicId}/posts", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("topicId" = String, Path, description = "不透明话题标识"), PageQuery), security((), ("sessionBearer" = [])),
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
    let page: PageQuery = query(&ctx, &mut parts).await?;
    empty_body(&ctx, Request::from_parts(parts, body)).await?;
    Ok(ok(TopicFeed::from(
        topic_reads::topic_feed(
            &ctx.db,
            access.viewer,
            &access.community.cursors,
            id,
            access.community.now()?,
            page.limit()?,
            page.cursor.as_deref(),
        )
        .await?,
    )))
}
