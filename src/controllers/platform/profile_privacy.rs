use std::sync::Arc;

use axum::{
    Json,
    body::to_bytes,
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
        profile_privacy::{Consents, GrantConsent, PatchProfile, PersonalData, VerifyPhone},
    },
    integrations::wechat::phone::DedicatedPhoneCode,
    models::{
        miniapp_privacy::{PrivacyError, PrivacyNotice, Result},
        miniapp_profile::Profile,
    },
    platform::{
        auth::{Authenticated, Sessions, bearer},
        query::{self, KeyIssue},
        users::{
            phone::{MaskedPhone, Phones},
            privacy::{Privacy, valid_version},
            profile,
        },
    },
};

// 平台能力都在 `/platform` 命名空间下：第一段永远是模块名，`/me` 只在模块内。
pub(crate) const NOTICE_PATH: &str = "/api/v1/apps/{app}/platform/privacy/notice";
pub(crate) const PROFILE_PATH: &str = "/api/v1/apps/{app}/platform/profile";
pub(crate) const CONSENTS_PATH: &str = "/api/v1/apps/{app}/platform/privacy/consents";
pub(crate) const PURPOSE_PATH: &str = "/api/v1/apps/{app}/platform/privacy/consents/{purpose}";
pub(crate) const DATA_PATH: &str = "/api/v1/apps/{app}/platform/privacy/data";

pub(crate) const VERIFY_PHONE_PATH: &str = "/api/v1/apps/{app}/platform/phone/verifications";
pub(crate) const PHONE_PATH: &str = "/api/v1/apps/{app}/platform/phone";
const MAX_PHONE_BODY: usize = 4096;

pub(crate) mod avatar_http;
#[cfg(test)]
mod phone_http_tests;

pub fn routes() -> Routes {
    Routes::new()
        .add(NOTICE_PATH, get(notice))
        .add(PROFILE_PATH, get(read_profile).patch(patch_profile))
        .add(CONSENTS_PATH, get(consents).post(grant))
        .add(PURPOSE_PATH, delete(withdraw))
        .add(DATA_PATH, get(copy).delete(erase))
        .add(VERIFY_PHONE_PATH, axum::routing::post(verify_phone))
        .add(PHONE_PATH, delete(unlink_phone))
        .add(
            avatar_http::RESERVE_PATH,
            axum::routing::post(avatar_http::reserve),
        )
        .add(
            avatar_http::COMPLETE_PATH,
            axum::routing::put(avatar_http::complete),
        )
        .add(
            avatar_http::AVATAR_PATH,
            axum::routing::on(axum::routing::MethodFilter::GET, avatar_http::read)
                .head(avatar_http::head)
                .delete(avatar_http::delete),
        )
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

pub(crate) struct HttpError(StatusCode, Option<PublicError>);

/// 公开的错误码、消息及可选的 `details` 载荷。
pub(crate) struct PublicError {
    code: &'static str,
    message: &'static str,
    details: Option<serde_json::Value>,
}

impl PublicError {
    fn new(code: &'static str, message: &'static str) -> Self {
        Self {
            code,
            message,
            details: None,
        }
    }

    fn invalid_query(issues: &[KeyIssue]) -> Self {
        Self {
            code: "invalid_input",
            message: "请求数据无效",
            details: Some(query::details(issues)),
        }
    }
}

type Http<T> = std::result::Result<T, HttpError>;

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        let Self(status, public) = self;
        if status == StatusCode::UNAUTHORIZED {
            ([(header::WWW_AUTHENTICATE, "Bearer")], status).into_response()
        } else if let Some(PublicError {
            code,
            message,
            details,
        }) = public
        {
            ApiError {
                code: code.into(),
                message: message.into(),
                details,
            }
            .respond(status)
        } else {
            status.into_response()
        }
    }
}

/// 不接受任何查询参数：无参数通过，有参数时 422 并逐条回显键名。
fn no_query(uri: &axum::http::Uri) -> std::result::Result<(), HttpError> {
    let issues = query::unknown_keys(uri.query());
    if issues.is_empty() {
        Ok(())
    } else {
        Err(HttpError(
            StatusCode::UNPROCESSABLE_ENTITY,
            Some(PublicError::invalid_query(&issues)),
        ))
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
                    Some(PublicError::new("content_rejected", "昵称未通过审核")),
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

#[utoipa::path(get, operation_id = "platform.privacy.readNotice", path = "/api/v1/apps/{app}/platform/privacy/notice", tag = "platform-profile",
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

#[utoipa::path(get, operation_id = "platform.profile.read", path = "/api/v1/apps/{app}/platform/profile", tag = "platform-profile",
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

#[utoipa::path(patch, operation_id = "platform.profile.patch", path = "/api/v1/apps/{app}/platform/profile", tag = "platform-profile", request_body = PatchProfile,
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

#[utoipa::path(get, operation_id = "platform.privacy.listConsents", path = "/api/v1/apps/{app}/platform/privacy/consents", tag = "platform-profile",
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

#[utoipa::path(post, operation_id = "platform.privacy.grantConsent", path = "/api/v1/apps/{app}/platform/privacy/consents", tag = "platform-profile", request_body = GrantConsent,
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

#[utoipa::path(delete, operation_id = "platform.privacy.withdrawConsent", path = "/api/v1/apps/{app}/platform/privacy/consents/{purpose}", tag = "platform-profile",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63), ("purpose" = String, Path, description = "已配置用途 nickname、phone 或 avatar")),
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

#[utoipa::path(get, operation_id = "platform.privacy.copyData", path = "/api/v1/apps/{app}/platform/privacy/data", tag = "platform-profile",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)),
    security(("sessionBearer" = [])),
    responses((status = 200, description = "同应用本人在此域的数据副本；合法绑定时才附完整手机号", body = PersonalData)))]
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

#[utoipa::path(delete, operation_id = "platform.privacy.eraseData", path = "/api/v1/apps/{app}/platform/privacy/data", tag = "platform-profile",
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

fn phone_context(ctx: &AppContext, key: &str) -> Result<(Arc<Sessions>, Arc<Phones>)> {
    let sessions = Sessions::get(ctx).ok_or(PrivacyError::NotFound)?;
    let app = sessions.resolve(key).ok_or(PrivacyError::NotFound)?;
    let phones = Phones::get(ctx, app.id()).ok_or(PrivacyError::NotFound)?;
    Ok((sessions, phones))
}

async fn parse_phone(request: Request) -> Http<DedicatedPhoneCode> {
    no_query(request.uri())?;
    let mut types = request.headers().get_all(header::CONTENT_TYPE).iter();
    let media = types
        .next()
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<mime::Mime>().ok());
    if types.next().is_some()
        || !media.is_some_and(|media| {
            media.type_() == mime::APPLICATION
                && media.subtype() == mime::JSON
                && media.suffix().is_none()
        })
    {
        return Err(HttpError(StatusCode::UNSUPPORTED_MEDIA_TYPE, None));
    }
    if request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .is_some_and(|n| n > MAX_PHONE_BODY as u64)
    {
        return Err(HttpError(StatusCode::PAYLOAD_TOO_LARGE, None));
    }
    let body = to_bytes(request.into_body(), MAX_PHONE_BODY)
        .await
        .map_err(|error| {
            let too_large = std::error::Error::source(&error)
                .is_some_and(|source| source.is::<http_body_util::LengthLimitError>());
            HttpError(
                if too_large {
                    StatusCode::PAYLOAD_TOO_LARGE
                } else {
                    StatusCode::BAD_REQUEST
                },
                None,
            )
        })?;
    let raw: &RawValue =
        serde_json::from_slice(&body).map_err(|_| HttpError(StatusCode::BAD_REQUEST, None))?;
    if !raw.get().starts_with('{') {
        return Err(PrivacyError::InvalidInput.into());
    }
    let input: VerifyPhone =
        serde_json::from_str(raw.get()).map_err(|_| PrivacyError::InvalidInput)?;
    DedicatedPhoneCode::parse(input.code).map_err(|_| PrivacyError::InvalidInput.into())
}

#[utoipa::path(post, operation_id = "platform.phone.verify", path = "/api/v1/apps/{app}/platform/phone/verifications", tag = "platform-phone", request_body = VerifyPhone,
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)),
    security(("sessionBearer" = [])),
    description = "仅接受单个合法 application/json，正文最多 4096 字节，专用码为 1–256 可见 ASCII 字节且不裁剪。不接受查询参数：带查询键返回 422 并在 `details.issues[].key` 指明键名。失败后不得重发该码。",
    responses((status = 200, description = "已绑定，仅返回掩码及验证时点", body = MaskedPhone)))]
async fn verify_phone(
    extracted: std::result::Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    request: Request,
) -> Http<Json<MaskedPhone>> {
    let key = path(extracted)?;
    let (sessions, phones) = phone_context(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, request.headers())
        .await
        .map_err(phone_error)?;
    let app = sessions.resolve(&key).ok_or(PrivacyError::NotFound)?;
    let code = parse_phone(request).await?;
    phones
        .verify(&ctx.db, app, &actor, code)
        .await
        .map(Json)
        .map_err(phone_error)
}

fn phone_error(error: PrivacyError) -> HttpError {
    match error {
        PrivacyError::Rejected => HttpError(
            StatusCode::UNPROCESSABLE_ENTITY,
            Some(PublicError::new(
                "invalid_phone_code",
                "手机号专用码无效，请重新获取",
            )),
        ),
        PrivacyError::Storage => PrivacyError::Unavailable.into(),
        error => error.into(),
    }
}

#[utoipa::path(delete, operation_id = "platform.phone.unlink", path = "/api/v1/apps/{app}/platform/phone", tag = "platform-phone",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)),
    security(("sessionBearer" = [])),
    responses((status = 204, description = "本人手机号已解绑，重复解绑亦成功")))]
async fn unlink_phone(
    extracted: std::result::Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
    headers: HeaderMap,
) -> Http<StatusCode> {
    let key = path(extracted)?;
    let (sessions, phones) = phone_context(&ctx, &key)?;
    let actor = authenticate(&ctx, &sessions, &key, &headers)
        .await
        .map_err(phone_error)?;
    phones.unlink(&ctx.db, &actor).await.map_err(phone_error)?;
    Ok(StatusCode::NO_CONTENT)
}
