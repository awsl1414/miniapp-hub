use std::sync::Arc;

use axum::Json;
use axum::{
    extract::{FromRequest, FromRequestParts, Query, Request},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::IntoResponse,
};
use loco_rs::prelude::{AppContext, Response};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{json, value::RawValue};

use crate::{
    dtos::common::ApiError,
    miniapps::precision_speed::community::{
        Community,
        policy::{Author, Error, Field, Issue, Result, ReviewFailure, Viewer},
        receipts::Action,
        workflow::Writes,
    },
    platform::auth::{AuthError, Authenticated, Sessions, bearer},
};

pub(super) struct Access {
    pub(super) community: Arc<Community>,
    pub(super) viewer: Viewer,
    session: Option<Authenticated>,
}

impl Access {
    pub(super) async fn resolve(
        ctx: &AppContext,
        key: &str,
        headers: &HeaderMap,
        required: bool,
    ) -> Result<Self> {
        let community = Community::get(ctx).ok_or(Error::NotFound)?;
        let sessions = Sessions::get(ctx).ok_or(Error::NotFound)?;
        let app = sessions
            .resolve(key)
            .filter(|app| community.enabled(app.id()))
            .ok_or(Error::NotFound)?;
        let session = if let Some(token) = bearer(headers) {
            match app.authenticate(&ctx.db, token).await {
                Ok(session) => Some(session),
                Err(AuthError::Unauthorized) => None,
                Err(_) => return Err(Error::Storage),
            }
        } else {
            None
        };
        if required && session.is_none() {
            return Err(Error::Unauthorized);
        }
        let viewer = Viewer {
            app: app.id(),
            user: session.as_ref().map(Authenticated::user_id),
        };
        community.admit(viewer)?;
        Ok(Self {
            community,
            viewer,
            session,
        })
    }

    pub(super) fn author(&self) -> Result<Author> {
        Ok(Author {
            app: self.viewer.app,
            user: self.viewer.user.ok_or(Error::Unauthorized)?,
        })
    }

    pub(super) fn writes<'a>(&'a self, ctx: &'a AppContext) -> Result<Writes<'a>> {
        Ok(Writes {
            db: &ctx.db,
            community: &self.community,
            session: self.session.ok_or(Error::Unauthorized)?,
        })
    }
}

pub(super) fn action(headers: &HeaderMap) -> Result<Action> {
    Action::new(
        single_header(headers, "idempotency-key", Field::IdempotencyKey)?,
        single_header(
            headers,
            "x-mutation-started-at-ms",
            Field::MutationStartedAtMs,
        )?,
    )
}

pub(super) fn reject_action(headers: &HeaderMap) -> Result<()> {
    for (name, field) in [
        ("idempotency-key", Field::IdempotencyKey),
        ("x-mutation-started-at-ms", Field::MutationStartedAtMs),
    ] {
        if headers.contains_key(name) {
            return Err(Issue::invalid(field));
        }
    }
    Ok(())
}

fn single_header<'a>(headers: &'a HeaderMap, name: &str, field: Field) -> Result<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values
        .next()
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| Issue::invalid(field))?;
    if values.next().is_some() {
        return Err(Issue::invalid(field));
    }
    Ok(value)
}

pub(super) async fn query<T: DeserializeOwned>(
    ctx: &AppContext,
    request: &mut axum::http::request::Parts,
) -> Result<T> {
    Query::<T>::from_request_parts(request, ctx)
        .await
        .map(|Query(query)| query)
        .map_err(|_| Issue::invalid(Field::Input))
}

pub(super) async fn json_body<T: DeserializeOwned>(
    ctx: &AppContext,
    request: Request,
) -> std::result::Result<T, HttpError> {
    let media = single_header(request.headers(), "content-type", Field::Input)
        .ok()
        .and_then(|value| value.split(';').next())
        .map(str::trim);
    if !media.is_some_and(|value| value.eq_ignore_ascii_case("application/json")) {
        return Err(HttpError::Status(StatusCode::UNSUPPORTED_MEDIA_TYPE));
    }
    let Json(raw) = Json::<Box<RawValue>>::from_request(request, ctx)
        .await
        .map_err(|err| HttpError::Status(err.status()))?;
    if !raw.get().starts_with('{') {
        return Err(Issue::invalid(Field::Input).into());
    }
    serde_json::from_str(raw.get()).map_err(|_| Issue::invalid(Field::Input).into())
}

pub(super) async fn empty_body(
    ctx: &AppContext,
    request: Request,
) -> std::result::Result<(), HttpError> {
    let bytes = axum::body::Bytes::from_request(request, ctx)
        .await
        .map_err(|err| HttpError::Status(err.status()))?;
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(Issue::invalid(Field::Input).into())
    }
}

pub(crate) enum HttpError {
    Status(StatusCode),
    Domain(Error),
}

impl From<Error> for HttpError {
    fn from(value: Error) -> Self {
        Self::Domain(value)
    }
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        match self {
            Self::Status(status) => status.into_response(),
            Self::Domain(error) => error_response(error),
        }
    }
}

pub(super) fn ok<T: Serialize>(value: T) -> Response {
    Json(value).into_response()
}

fn error_response(error: Error) -> Response {
    let (status, code, message, details) = match error {
        Error::Invalid(issue) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_input",
            "请求数据无效",
            Some(json!({"issues":[issue]})),
        ),
        Error::CursorInvalid => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "cursor_invalid",
            "分页游标无效，请从首屏读取",
            None,
        ),
        Error::Expired => (
            StatusCode::CONFLICT,
            "request_expired",
            "请求已超出动作确认窗口",
            None,
        ),
        Error::Review(failure @ ReviewFailure::Rejected(_)) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "content_rejected",
            "文字未通过审核",
            Some(json!({"issues": failure.issues()})),
        ),
        Error::Review(failure @ ReviewFailure::Unavailable(_)) => {
            let mut response = StatusCode::SERVICE_UNAVAILABLE.into_response();
            response.extensions_mut().insert(ReviewUnavailable {
                issues: failure.issues(),
            });
            return response;
        }
        Error::Unauthorized => {
            return (
                [(header::WWW_AUTHENTICATE, "Bearer")],
                StatusCode::UNAUTHORIZED,
            )
                .into_response();
        }
        Error::NotFound => return StatusCode::NOT_FOUND.into_response(),
        Error::Conflict => return StatusCode::CONFLICT.into_response(),
        Error::Forbidden => return StatusCode::FORBIDDEN.into_response(),
        Error::Storage | Error::RetryTransaction => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        Error::RateLimited(seconds) => {
            return (
                [(header::RETRY_AFTER, HeaderValue::from(seconds))],
                StatusCode::TOO_MANY_REQUESTS,
            )
                .into_response();
        }
    };
    ApiError {
        code: code.into(),
        message: message.into(),
        details,
    }
    .respond(status)
}

#[derive(Clone)]
pub(crate) struct ReviewUnavailable {
    issues: Vec<Issue>,
}

impl ReviewUnavailable {
    pub(crate) fn safe_details(&self) -> serde_json::Value {
        json!({"kind": "review_unavailable", "issues": &self.issues})
    }
}
