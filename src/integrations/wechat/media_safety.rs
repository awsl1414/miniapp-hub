use std::{fmt, time::Duration};

use tokio::time::{Instant, timeout_at};

use crate::platform::{applications::AppId, auth::EnabledApp};

use super::ClientBuildError;

mod callback;
mod review_url;
mod transport;

pub use callback::{
    CallbackError, MEDIA_CALLBACK_KIND, MediaReceipt, MediaVerdict, parse_callback,
};
pub use review_url::{PATH, PREFIX, ReviewOrigin, ReviewTicket, ReviewUrl, ReviewUrlError};

#[cfg(test)]
#[path = "../../../tests/fixtures/miniapp_media_safety_m1/tests.rs"]
pub(crate) mod tests;

const WECHAT_VERSION: u8 = 2;

/// 一次图片送审（取回稳定凭证 + 一次 `media_check_async` 提交）的整链上限。
///
/// 凭证单次调用由 `access_token` 的 `REFRESH_BUDGET`（2 秒）约束；这里给整条链
/// 3.5 秒，覆盖「凭证刷新逼近 2 秒上限 + 一次提交」的极端组合。仍在请求超时（5 秒）之内。
const MAX_BUDGET: Duration = Duration::from_millis(3_500);
const MAX_TRACE_BYTES: usize = 128;

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct TraceId(String);

impl TraceId {
    fn parse(raw: String) -> Option<Self> {
        (!raw.is_empty()
            && raw.len() <= MAX_TRACE_BYTES
            && raw.bytes().all(|byte| byte.is_ascii_graphic()))
        .then_some(Self(raw))
    }

    #[cfg(test)]
    pub(crate) fn fixture(value: &str) -> Self {
        Self::parse(value.to_owned()).unwrap()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for TraceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TraceId([REDACTED])")
    }
}

#[derive(Clone, Copy)]
#[repr(u8)]
pub enum MediaScene {
    Profile = 1,
    Comment = 2,
    Forum = 3,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Submission {
    Accepted(TraceId),
    NotSent(NotSent),
    Rejected(Rejection),
    Unknown(Uncertainty),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSent {
    Scope,
    Identity,
    Token,
    Deadline,
    Encoding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    Credential,
    Identity,
    RecentVisit,
    Quota,
    MediaType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Uncertainty {
    Deadline,
    Transport,
    HttpStatus,
    Protocol,
    ResponseLimit,
    Upstream,
}

pub struct WechatMediaSafety(transport::MediaClient);

impl WechatMediaSafety {
    pub fn new() -> Result<Self, ClientBuildError> {
        transport::MediaClient::new().map(Self)
    }

    #[cfg(test)]
    pub(crate) fn loopback(addr: std::net::SocketAddr) -> Self {
        Self(transport::MediaClient::loopback(addr))
    }

    pub(crate) async fn submit_once(
        &self,
        app: &EnabledApp,
        permit: crate::platform::content_safety::media::SendPermit,
        open_id: impl AsyncFnOnce() -> Option<String>,
    ) -> Submission {
        let Some((binding, scene, url)) = permit.into_request() else {
            return Submission::NotSent(NotSent::Scope);
        };
        if !same_app(app.id(), binding.app, &url) {
            return Submission::NotSent(NotSent::Scope);
        }
        let deadline = Instant::now() + MAX_BUDGET;
        let Ok(lease) = app.access_token(deadline).await else {
            return Submission::NotSent(NotSent::Token);
        };
        let open_id = match timeout_at(deadline, open_id()).await {
            Ok(Some(open_id)) => open_id,
            Ok(None) => return Submission::NotSent(NotSent::Identity),
            Err(_) => return Submission::NotSent(NotSent::Deadline),
        };
        let Ok(token) = app.token_for_request(&lease) else {
            return Submission::NotSent(NotSent::Token);
        };
        self.0
            .submit_with_feedback(token, open_id.as_str(), scene, &url, deadline, || {
                app.reject_access_token(&lease);
            })
            .await
    }
}

fn same_app(app: AppId, actor_app: AppId, url: &ReviewUrl) -> bool {
    app == actor_app && app == url.app()
}
