use reqwest::{Client, Response};

use super::ClientBuildError;

pub(super) fn client(https_only: bool) -> Result<Client, ClientBuildError> {
    builder(https_only).build().map_err(|_| ClientBuildError)
}

pub(super) fn builder(https_only: bool) -> reqwest::ClientBuilder {
    Client::builder()
        .tls_backend_rustls()
        .https_only(https_only)
        // 微信请求结果未知时不可由传输层重发。
        .http1_only()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
}

pub(super) enum BodyError {
    Limit,
    Read(reqwest::Error),
}

pub(super) async fn read_bounded(
    mut response: Response,
    limit: usize,
) -> Result<Vec<u8>, BodyError> {
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return Err(BodyError::Limit);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(BodyError::Read)? {
        if chunk.len() > limit - body.len() {
            return Err(BodyError::Limit);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}
