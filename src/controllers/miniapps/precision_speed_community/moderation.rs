use super::{
    AppContext, HttpError, NoQuery, Request, Response, State, action, created, debug_handler,
    json_body, ok, query, reject_action, resolve, resource_id,
};
use crate::{
    dtos::common::ApiError,
    dtos::precision_speed_community::{Page, moderation::*},
    miniapps::precision_speed::community::posts::removal::Target,
};

#[utoipa::path(post, operation_id = "precisionSpeedCommunityReport", path = "/api/v1/apps/{app}/precision-speed/community/reports", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("Idempotency-Key" = String, Header, min_length = 1, max_length = 128, pattern = "^[!-~]+$"), ("X-Mutation-Started-At-Ms" = String, Header, pattern = "^[0-9]+$", description = "当次动作开始时的 UTC 毫秒")), security(("sessionBearer" = [])),
    request_body = CreateReport, responses((status = 200, description = "重放原举报或重复举报", body = ReportConfirmation), (status = 201, description = "提交新举报", body = ReportConfirmation), (status = 403, description = "不能举报自己的内容", body = ApiError)))]
#[debug_handler]
pub(crate) async fn report(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, _) = resolve(&ctx, &mut parts, false, true).await?;
    let action = action(&parts.headers)?;
    query::<NoQuery>(&parts)?;
    let input: CreateReport = json_body(&ctx, Request::from_parts(parts, body)).await?;
    let target = Target::new(input.target_type, resource_id(Some(input.target_id))?);
    Ok(created(
        access
            .writes(&ctx)?
            .report(action, target, input.reason)
            .await?,
    ))
}

#[utoipa::path(get, operation_id = "precisionSpeedCommunityListReports", path = "/api/v1/apps/{app}/precision-speed/community/reports", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ReportQuery), security(("sessionBearer" = [])),
    description = "未知查询参数返回 422，`details.issues[].key` 指明键名。",
    responses((status = 200, description = "获取本应用举报队列", body = Page<ReportItem>), (status = 403, description = "需要当前应用维护角色", body = ApiError)))]
#[debug_handler]
pub(crate) async fn reports(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, _) = request.into_parts();
    let (access, _) = resolve(&ctx, &mut parts, false, true).await?;
    reject_action(&parts.headers)?;
    let input: ReportQuery = query(&parts)?;
    Ok(ok(access.writes(&ctx)?.reports(input).await?))
}

#[utoipa::path(get, operation_id = "precisionSpeedCommunityGetReport", path = "/api/v1/apps/{app}/precision-speed/community/reports/{reportId}", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("reportId" = String, Path, description = "不透明举报标识")), security(("sessionBearer" = [])),
    responses((status = 200, description = "读取举报案件及最小证据", body = ReportDetail), (status = 403, description = "需要当前应用维护角色", body = ApiError)))]
#[debug_handler]
pub(crate) async fn report_detail(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, _) = request.into_parts();
    let (access, id) = resolve(&ctx, &mut parts, true, true).await?;
    reject_action(&parts.headers)?;
    query::<NoQuery>(&parts)?;
    Ok(ok(access
        .writes(&ctx)?
        .report_detail(resource_id(id)?)
        .await?))
}

#[utoipa::path(post, operation_id = "precisionSpeedCommunityResolveReport", path = "/api/v1/apps/{app}/precision-speed/community/reports/{reportId}/resolution", tag = "precision-speed-community",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("reportId" = String, Path, description = "不透明举报标识"), ("Idempotency-Key" = String, Header, min_length = 1, max_length = 128, pattern = "^[!-~]+$"), ("X-Mutation-Started-At-Ms" = String, Header, pattern = "^[0-9]+$", description = "当次动作开始时的 UTC 毫秒")), security(("sessionBearer" = [])),
    request_body = ResolveReport, responses((status = 200, description = "下架或返回既有结论", body = Resolution), (status = 403, description = "需要当前应用维护角色", body = ApiError)))]
#[debug_handler]
pub(crate) async fn resolve_report(
    State(ctx): State<AppContext>,
    request: Request,
) -> Result<Response, HttpError> {
    let (mut parts, body) = request.into_parts();
    let (access, id) = resolve(&ctx, &mut parts, true, true).await?;
    let action = action(&parts.headers)?;
    query::<NoQuery>(&parts)?;
    let input: ResolveReport = json_body(&ctx, Request::from_parts(parts, body)).await?;
    Ok(ok(access
        .writes(&ctx)?
        .resolve_topic_report(action, resource_id(id)?, input.revision()?)
        .await?))
}
