use std::sync::Arc;

use axum::{
    Json,
    extract::{FromRequest, Request, rejection::PathRejection},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
};
use loco_rs::prelude::{AppContext, Path, Response, Routes, State, delete, get};
use serde::de::DeserializeOwned;
use serde_json::value::RawValue;

use crate::{
    dtos::{
        common::ApiError,
        profile_privacy::{Consents, GrantConsent, PatchProfile, PersonalData},
    },
    models::{
        miniapp_privacy::{PrivacyError, PrivacyNotice, Result},
        miniapp_profile::Profile,
    },
    platform::{
        auth::{Authenticated, Sessions, bearer},
        users::{
            privacy::{Privacy, valid_version},
            profile,
        },
    },
};

pub(crate) const NOTICE_PATH: &str = "/api/v1/apps/{app}/privacy-notice";
pub(crate) const PROFILE_PATH: &str = "/api/v1/apps/{app}/me/profile";
pub(crate) const CONSENTS_PATH: &str = "/api/v1/apps/{app}/me/privacy-consents";
pub(crate) const PURPOSE_PATH: &str = "/api/v1/apps/{app}/me/privacy-consents/{purpose}";
pub(crate) const DATA_PATH: &str = "/api/v1/apps/{app}/me/personal-data";

pub fn routes() -> Routes {
    Routes::new()
        .add(NOTICE_PATH, get(notice))
        .add(PROFILE_PATH, get(read_profile).patch(patch_profile))
        .add(CONSENTS_PATH, get(consents).post(grant))
        .add(PURPOSE_PATH, delete(withdraw))
        .add(DATA_PATH, get(copy).delete(erase))
}

fn resolve(ctx: &AppContext, key: &str) -> Result<(Arc<Sessions>, Arc<Privacy>)> {
    let sessions = Sessions::get(ctx).ok_or(PrivacyError::NotFound)?;
    let app = sessions.resolve(key).ok_or(PrivacyError::NotFound)?;
    Ok((sessions.clone(), Privacy::get(ctx, app.id())?))
}

async fn authenticate(
    ctx: &AppContext,
    sessions: &Sessions,
    key: &str,
    headers: &HeaderMap,
) -> Result<Authenticated> {
    let app = sessions.resolve(key).ok_or(PrivacyError::NotFound)?;
    let token = bearer(headers).ok_or(PrivacyError::Unauthorized)?;
    Ok(app.authenticate(&ctx.db, token).await?)
}

struct HttpError(StatusCode, Option<(&'static str, &'static str)>);

type Http<T> = std::result::Result<T, HttpError>;

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        let Self(status, details) = self;
        if status == StatusCode::UNAUTHORIZED {
            ([(header::WWW_AUTHENTICATE, "Bearer")], status).into_response()
        } else if let Some((code, message)) = details {
            ApiError {
                code: code.into(),
                message: message.into(),
                details: None,
            }
            .respond(status)
        } else {
            status.into_response()
        }
    }
}

impl From<PrivacyError> for HttpError {
    fn from(error: PrivacyError) -> Self {
        let status = match error {
            PrivacyError::NotFound => StatusCode::NOT_FOUND,
            PrivacyError::Unauthorized => StatusCode::UNAUTHORIZED,
            PrivacyError::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
            PrivacyError::Conflict => StatusCode::CONFLICT,
            PrivacyError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            PrivacyError::Storage => StatusCode::INTERNAL_SERVER_ERROR,
            PrivacyError::Rejected => {
                return Self(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Some(("content_rejected", "昵称未通过审核")),
                );
            }
        };
        Self(status, None)
    }
}

fn path<T>(value: std::result::Result<Path<T>, PathRejection>) -> Result<T> {
    value
        .map(|Path(value)| value)
        .map_err(|_| PrivacyError::NotFound)
}

async fn parse<T: DeserializeOwned>(ctx: &AppContext, request: Request) -> Http<T> {
    let Json(raw) = Json::<Box<RawValue>>::from_request(request, ctx)
        .await
        .map_err(|error| HttpError(error.status(), None))?;
    if !raw.get().starts_with('{') {
        return Err(PrivacyError::InvalidInput.into());
    }
    serde_json::from_str(raw.get()).map_err(|_| PrivacyError::InvalidInput.into())
}

#[utoipa::path(get, path = "/api/v1/apps/{app}/privacy-notice", tag = "platform",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)),
    responses((status = 200, description = "当前应用用途声明", body = PrivacyNotice)))]
async fn notice(
    extracted: std::result::Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
) -> Http<Json<PrivacyNotice>> {
    let key = path(extracted)?;
    let (sessions, privacy) = resolve(&ctx, &key)?;
    let app = sessions.resolve(&key).ok_or(PrivacyError::NotFound)?;
    Ok(Json(privacy.notice(&ctx.db, app.id()).await?))
}

#[utoipa::path(get, path = "/api/v1/apps/{app}/me/profile", tag = "platform",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)),
    security(("sessionBearer" = [])),
    responses((status = 200, description = "本人资料，未设置时返回空态", body = Profile)))]
async fn read_profile(
    extracted: std::result::Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    headers: HeaderMap,
) -> Http<Json<Profile>> {
    let key = path(extracted)?;
    let (sessions, _) = resolve(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, &headers).await?;
    Ok(Json(profile::read(&ctx, &actor).await?))
}

#[utoipa::path(patch, path = "/api/v1/apps/{app}/me/profile", tag = "platform", request_body = PatchProfile,
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)),
    security(("sessionBearer" = [])),
    responses((status = 200, description = "已保存的新资料", body = Profile)))]
async fn patch_profile(
    extracted: std::result::Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    request: Request,
) -> Http<Json<Profile>> {
    let key = path(extracted)?;
    let (sessions, privacy) = resolve(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, request.headers()).await?;
    let app = sessions.resolve(&key).ok_or(PrivacyError::NotFound)?;
    let request: PatchProfile = parse(&ctx, request).await?;
    Ok(Json(
        profile::patch(
            &ctx,
            app,
            &actor,
            &privacy,
            request.expected_revision,
            request.nickname.as_deref(),
        )
        .await?,
    ))
}

#[utoipa::path(get, path = "/api/v1/apps/{app}/me/privacy-consents", tag = "platform",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)),
    security(("sessionBearer" = [])),
    responses((status = 200, description = "本人对当前声明各用途的授权状态", body = Consents)))]
async fn consents(
    extracted: std::result::Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    headers: HeaderMap,
) -> Http<Json<Consents>> {
    let key = path(extracted)?;
    let (sessions, privacy) = resolve(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, &headers).await?;
    Ok(Json(privacy.consents(&ctx, &actor).await?))
}

#[utoipa::path(post, path = "/api/v1/apps/{app}/me/privacy-consents", tag = "platform", request_body = GrantConsent,
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)),
    security(("sessionBearer" = [])),
    responses((status = 204, description = "已同意当前声明用途")))]
async fn grant(
    extracted: std::result::Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    request: Request,
) -> Http<StatusCode> {
    let key = path(extracted)?;
    let (sessions, privacy) = resolve(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, request.headers()).await?;
    let request: GrantConsent = parse(&ctx, request).await?;
    if !valid_version(&request.notice_version) {
        return Err(PrivacyError::InvalidInput.into());
    }
    privacy
        .consent(
            &ctx,
            &actor,
            &request.purpose,
            Some(&request.notice_version),
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, path = "/api/v1/apps/{app}/me/privacy-consents/{purpose}", tag = "platform",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("purpose" = String, Path, description = "已配置用途；P1 为 nickname")),
    security(("sessionBearer" = [])),
    responses((status = 204, description = "对应处理用途未获授权")))]
async fn withdraw(
    extracted: std::result::Result<Path<(String, String)>, PathRejection>,
    State(ctx): State<AppContext>,
    headers: HeaderMap,
) -> Http<StatusCode> {
    let (key, purpose) = path(extracted)?;
    let (sessions, privacy) = resolve(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, &headers).await?;
    privacy.consent(&ctx, &actor, &purpose, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/v1/apps/{app}/me/personal-data", tag = "platform",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)),
    security(("sessionBearer" = [])),
    responses((status = 200, description = "同应用本人在此域的数据副本", body = PersonalData)))]
async fn copy(
    extracted: std::result::Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    headers: HeaderMap,
) -> Http<Json<PersonalData>> {
    let key = path(extracted)?;
    let (sessions, privacy) = resolve(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, &headers).await?;
    Ok(Json(privacy.copy(&ctx, &actor).await?))
}

#[utoipa::path(delete, path = "/api/v1/apps/{app}/me/personal-data", tag = "platform",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("X-Confirm-Erase" = String, Header, pattern = "^profile-privacy$", description = "必须显式确认为 profile-privacy")),
    security(("sessionBearer" = [])),
    responses((status = 204, description = "本域数据已断读，不撤销会话")))]
async fn erase(
    extracted: std::result::Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    headers: HeaderMap,
) -> Http<StatusCode> {
    let key = path(extracted)?;
    let (sessions, _) = resolve(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, &headers).await?;
    let mut confirmation = headers.get_all("x-confirm-erase").iter();
    if confirmation
        .next()
        .is_none_or(|value| value != "profile-privacy")
        || confirmation.next().is_some()
    {
        return Err(PrivacyError::InvalidInput.into());
    }
    Privacy::erase(&ctx, &actor).await?;
    Ok(StatusCode::NO_CONTENT)
}
