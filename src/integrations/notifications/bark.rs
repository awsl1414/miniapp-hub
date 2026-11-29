use std::fmt;

use reqwest::{Client, Response, StatusCode, Url};
use serde::{Deserialize, Serialize, de::IgnoredAny};

use super::http::{self, DeliveryOutcome, NotificationText, SetupError, UnknownReason};

pub(crate) struct Bark {
    client: Client,
    endpoint: Url,
    device_key: String,
}

impl fmt::Debug for Bark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bark").finish_non_exhaustive()
    }
}

impl Bark {
    pub(crate) fn new(authorized_https_origin: &str, device_key: &str) -> Result<Self, SetupError> {
        let endpoint = endpoint(authorized_https_origin)?;
        if device_key.is_empty()
            || device_key.len() > 256
            || device_key
                .chars()
                .any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(SetupError::InvalidTarget);
        }
        Ok(Self {
            client: http::client()?,
            endpoint,
            device_key: device_key.to_owned(),
        })
    }

    pub(crate) async fn send(&self, message: &NotificationText<'_>) -> DeliveryOutcome {
        if message.title.is_empty() && message.body.is_empty() {
            return DeliveryOutcome::NotSent;
        }
        let payload = Push {
            title: message.title,
            body: message.body,
            device_key: &self.device_key,
        };
        match http::post_json(&self.client, &self.endpoint, &payload).await {
            Ok(response) => classify(response).await,
            Err(outcome) => outcome,
        }
    }
}

fn endpoint(origin: &str) -> Result<Url, SetupError> {
    let authority = origin
        .strip_prefix("https://")
        .ok_or(SetupError::InvalidTarget)?;
    let authority = authority.strip_suffix('/').unwrap_or(authority);
    if authority.is_empty()
        || authority.bytes().any(|b| {
            b.is_ascii_whitespace()
                || b.is_ascii_control()
                || matches!(b, b'/' | b'\\' | b'@' | b'?' | b'#')
        })
    {
        return Err(SetupError::InvalidTarget);
    }
    let mut url = Url::parse(origin).map_err(|_| SetupError::InvalidTarget)?;
    if !matches!(url.host(), Some(url::Host::Domain(host)) if host.contains('.') && host.is_ascii())
        || url.path() != "/"
        || url.port().is_some()
    {
        return Err(SetupError::InvalidTarget);
    }
    url.set_path("/push");
    Ok(url)
}

#[derive(Serialize)]
struct Push<'a> {
    title: &'a str,
    body: &'a str,
    device_key: &'a str,
}

#[derive(Deserialize)]
struct Envelope {
    code: u16,
    message: String,
    timestamp: i64,
    data: Option<IgnoredAny>,
}

async fn classify(response: Response) -> DeliveryOutcome {
    use DeliveryOutcome::{Accepted, Unknown};
    let status = response.status();
    let code = status.as_u16();
    if status != StatusCode::OK && !http::known_negative(code) {
        return Unknown(UnknownReason::UnexpectedStatus);
    }
    let header_delay = http::retry_after_header(&response);
    let body = match http::read_bounded(response).await {
        Ok(body) => body,
        Err(outcome) => return outcome,
    };
    let envelope = http::decode_object::<Envelope>(&body);
    match envelope {
        Some(ack)
            if status == StatusCode::OK
                && ack.code == 200
                && ack.message == "success"
                && ack.timestamp > 0
                && ack.data.is_none() =>
        {
            Accepted
        }
        Some(ack)
            if ack.timestamp > 0
                && ack.message != "success"
                && ack.data.is_none()
                && http::known_negative(ack.code)
                && (status == StatusCode::OK || code == ack.code) =>
        {
            http::negative(ack.code, header_delay)
        }
        None if !status.is_success() && !http::looks_like_json(&body) => {
            http::negative(code, header_delay)
        }
        _ => Unknown(UnknownReason::InvalidResponse),
    }
}

#[cfg(test)]
#[path = "bark_tests.rs"]
mod tests;
