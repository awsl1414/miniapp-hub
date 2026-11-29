use std::{convert::Infallible, time::Duration};

use axum::{
    body::{Body, Bytes},
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::any,
};
use loco_rs::{app::AppContext, controller::Routes};

pub use crate::integrations::wechat::media_safety::PATH;
use crate::{
    integrations::wechat::media_safety::PREFIX,
    platform::content_safety::media::{Fetch, MediaReviews},
};

pub(crate) fn is_media_path(path: &str) -> bool {
    path.starts_with(PREFIX) || Some(path) == PREFIX.strip_suffix('/')
}

async fn read(State(ctx): State<AppContext>, request: Request) -> Response {
    if request.method() != Method::GET {
        return (StatusCode::METHOD_NOT_ALLOWED, [(header::ALLOW, "GET")]).into_response();
    }
    let headers = request.headers();
    if request.uri().query().is_some()
        || headers.contains_key(header::TRANSFER_ENCODING)
        || headers.contains_key(header::CONTENT_ENCODING)
        || (headers.contains_key(header::CONTENT_LENGTH)
            && (headers.get_all(header::CONTENT_LENGTH).iter().count() != 1
                || headers[header::CONTENT_LENGTH] != "0"))
        || !http_body_empty(request.body())
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(ticket) = request.uri().path().strip_prefix(PREFIX) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(media) = MediaReviews::get(&ctx) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::time::timeout(
        Duration::from_secs(2),
        media.fetch(ticket, headers.contains_key(header::RANGE)),
    )
    .await
    {
        Ok(Fetch::Image(bytes, media_type, permit)) => {
            let length = bytes.len();
            let stream = futures_util::stream::once(async move {
                Ok::<_, Infallible>(Bytes::from_owner(ReviewBytes(bytes, permit)))
            });
            let mut response = Body::from_stream(stream).into_response();
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(media_type));
            response
                .headers_mut()
                .insert(header::CONTENT_LENGTH, HeaderValue::from(length));
            response.headers_mut().insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            response
        }
        Ok(Fetch::Missing) => StatusCode::NOT_FOUND.into_response(),
        Ok(Fetch::Range) => StatusCode::RANGE_NOT_SATISFIABLE.into_response(),
        Ok(Fetch::Unavailable) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn http_body_empty(body: &Body) -> bool {
    use axum::body::HttpBody;
    body.size_hint().exact() == Some(0)
}

struct ReviewBytes(
    Vec<u8>,
    #[allow(dead_code)] tokio::sync::OwnedSemaphorePermit,
);

impl AsRef<[u8]> for ReviewBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

pub fn routes() -> Routes {
    Routes::new().add(PATH, any(read))
}
