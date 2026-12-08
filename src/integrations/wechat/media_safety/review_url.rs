use std::fmt;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Url;
use sha2::{Digest, Sha256};

use crate::platform::applications::AppId;

pub const PATH: &str = "/internal/wechat-media-review/{ticket}";
pub const PREFIX: &str = "/internal/wechat-media-review/";

pub struct ReviewOrigin(Url);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewUrlError;

impl ReviewOrigin {
    /// 仅从平台启动配置装配。HTTPS 语法检查不能证明域名属于平台。
    pub fn from_system_config(origin: &str) -> Result<Self, ReviewUrlError> {
        let url = Url::parse(origin).map_err(|_| ReviewUrlError)?;
        if url.scheme() != "https"
            || url.host_str().is_none_or(|host| {
                host.starts_with('[') || host.parse::<std::net::Ipv4Addr>().is_ok()
            })
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.path() != "/"
            || (origin != url.as_str() && Some(origin) != url.as_str().strip_suffix('/'))
        {
            return Err(ReviewUrlError);
        }
        Ok(Self(url))
    }

    pub fn url_for_ticket(&self, ticket: ReviewTicket) -> ReviewUrl {
        let mut url = self.0.clone();
        url.set_path(&format!(
            "{PREFIX}{}",
            URL_SAFE_NO_PAD.encode(ticket.secret)
        ));
        ReviewUrl {
            app: ticket.app,
            url,
        }
    }
}

pub struct ReviewTicket {
    app: AppId,
    secret: [u8; 16],
}

impl ReviewTicket {
    pub fn issue(app: AppId) -> Result<Self, ReviewUrlError> {
        let mut secret = [0; 16];
        getrandom::fill(&mut secret).map_err(|_| ReviewUrlError)?;
        Ok(Self { app, secret })
    }

    /// 只保存摘要；尝试、代次和过期时间由持久层绑定。
    pub fn digest_for_storage(&self) -> [u8; 32] {
        Sha256::digest(self.secret).into()
    }

    pub(crate) fn digest_from_path(segment: &str) -> Option<[u8; 32]> {
        if segment.len() != 22 {
            return None;
        }
        let mut secret = [0; 16];
        (URL_SAFE_NO_PAD.decode_slice(segment, &mut secret).ok()? == secret.len()
            && URL_SAFE_NO_PAD.encode(secret) == segment)
            .then(|| Sha256::digest(secret).into())
    }
}

pub struct ReviewUrl {
    app: AppId,
    url: Url,
}

impl ReviewUrl {
    pub(super) const fn app(&self) -> AppId {
        self.app
    }

    #[cfg(test)]
    pub(crate) fn fixture_path_segment(&self) -> &str {
        self.url.path().strip_prefix(PREFIX).unwrap()
    }

    pub(super) fn for_wechat_request(&self) -> &str {
        self.url.as_str()
    }
}

impl fmt::Debug for ReviewUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReviewUrl([REDACTED])")
    }
}
