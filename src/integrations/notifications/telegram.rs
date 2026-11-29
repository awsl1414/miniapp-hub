use std::{fmt, time::Duration};

use reqwest::{Client, Response, Url};
use serde::{Deserialize, Serialize};

use super::http::{self, DeliveryOutcome, NotificationText, SetupError, UnknownReason};

const ORIGIN: &str = "https://api.telegram.org";
const MAX_TEXT_CHARS: usize = 4096;

pub(crate) struct Telegram {
    client: Client,
    endpoint: Url,
    chat_id: i64,
}

impl fmt::Debug for Telegram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Telegram").finish_non_exhaustive()
    }
}

impl Telegram {
    pub(crate) fn new(bot_token: &str, chat_id: i64) -> Result<Self, SetupError> {
        let origin = Url::parse(ORIGIN).map_err(|_| SetupError::InvalidTarget)?;
        let endpoint = endpoint(origin, bot_token, chat_id)?;
        Ok(Self {
            client: http::client()?,
            endpoint,
            chat_id,
        })
    }

    pub(crate) async fn send(&self, message: &NotificationText<'_>) -> DeliveryOutcome {
        let mut parts = [message.title, message.body]
            .into_iter()
            .filter(|part| !part.is_empty());
        let Some(first) = parts.next() else {
            return DeliveryOutcome::NotSent;
        };
        let second = parts.next();
        let chars = first.chars().take(MAX_TEXT_CHARS + 1).count()
            + second.map_or(0, |part| 2 + part.chars().take(MAX_TEXT_CHARS + 1).count());
        if chars > MAX_TEXT_CHARS {
            return DeliveryOutcome::NotSent;
        }
        let text = match second {
            Some(part) => format!("{first}\n\n{part}"),
            None => first.to_owned(),
        };
        let payload = SendMessage {
            chat_id: self.chat_id,
            text: &text,
            link_preview_options: LinkPreviewOptions { is_disabled: true },
        };
        match http::post_json(&self.client, &self.endpoint, &payload).await {
            Ok(response) => classify(response).await,
            Err(outcome) => outcome,
        }
    }
}

fn endpoint(mut origin: Url, token: &str, chat_id: i64) -> Result<Url, SetupError> {
    let (id, secret) = token.split_once(':').ok_or(SetupError::InvalidTarget)?;
    if token.len() > 128
        || chat_id == 0
        || id.is_empty()
        || secret.is_empty()
        || !id.bytes().all(|b| b.is_ascii_digit())
        || !secret
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(SetupError::InvalidTarget);
    }
    origin.set_path(&format!("/bot{token}/sendMessage"));
    Ok(origin)
}

#[derive(Serialize)]
struct SendMessage<'a> {
    chat_id: i64,
    text: &'a str,
    link_preview_options: LinkPreviewOptions,
}

#[derive(Serialize)]
struct LinkPreviewOptions {
    is_disabled: bool,
}

#[derive(Deserialize)]
struct Envelope {
    ok: bool,
    result: Option<serde_json::Value>,
    error_code: Option<u16>,
    parameters: Option<serde_json::Value>,
}

impl Envelope {
    fn confirms_send(&self) -> bool {
        self.result
            .as_ref()
            .and_then(|result| result.get("message_id"))
            .and_then(serde_json::Value::as_i64)
            .is_some()
            && self.error_code.is_none()
            && self.parameters.is_none()
    }

    fn retry_after(&self) -> Option<Duration> {
        self.parameters
            .as_ref()?
            .get("retry_after")?
            .as_u64()
            .filter(|&seconds| seconds > 0)
            .map(Duration::from_secs)
    }
}

async fn classify(response: Response) -> DeliveryOutcome {
    use DeliveryOutcome::{Accepted, Unknown};
    let status = response.status();
    let code = status.as_u16();
    if !status.is_success() && !http::known_negative(code) {
        return Unknown(UnknownReason::UnexpectedStatus);
    }
    let header_delay = http::retry_after_header(&response);
    let body = match http::read_bounded(response).await {
        Ok(body) => body,
        Err(outcome) => return outcome,
    };
    let envelope = http::decode_object::<Envelope>(&body);
    if !status.is_success() {
        return match envelope {
            Some(ack) if !ack.ok && ack.result.is_none() && ack.error_code == Some(code) => {
                http::negative(code, ack.retry_after().or(header_delay))
            }
            Some(_) => Unknown(UnknownReason::InvalidResponse),
            None if !http::looks_like_json(&body) => http::negative(code, header_delay),
            None => Unknown(UnknownReason::InvalidResponse),
        };
    }
    match envelope {
        Some(ack) if ack.ok && ack.confirms_send() => Accepted,
        Some(ack) if !ack.ok && ack.result.is_none() => match ack.error_code {
            Some(code) if http::known_negative(code) => {
                http::negative(code, ack.retry_after().or(header_delay))
            }
            _ => Unknown(UnknownReason::InvalidResponse),
        },
        _ => Unknown(UnknownReason::InvalidResponse),
    }
}

#[cfg(test)]
#[path = "telegram_tests.rs"]
mod tests;
