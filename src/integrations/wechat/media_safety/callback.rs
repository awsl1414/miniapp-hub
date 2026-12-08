use serde::Deserialize;

use crate::platform::applications::AppId;

use super::{super::callback::VerifiedCallback, TraceId, WECHAT_VERSION};

pub const MEDIA_CALLBACK_KIND: (&str, Option<&str>) = ("event", Some("wxa_media_check"));
const MAX_DETAILS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaVerdict {
    Pass,
    Review,
    Risky,
    Unclear,
}

#[derive(Debug, PartialEq, Eq)]
pub struct MediaReceipt {
    app: AppId,
    trace: TraceId,
    verdict: MediaVerdict,
}

impl MediaReceipt {
    pub fn key(&self) -> (AppId, &TraceId) {
        (self.app, &self.trace)
    }

    pub const fn verdict(&self) -> MediaVerdict {
        self.verdict
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallbackError {
    WrongKind,
    Malformed,
    UnsupportedVersion,
}

/// A2 已检查密文接收方及负载 appid；仅保留其认证的内部应用，不从负载重新选应用。
pub fn parse_callback(event: VerifiedCallback<AppId>) -> Result<MediaReceipt, CallbackError> {
    if event.kind() != MEDIA_CALLBACK_KIND {
        return Err(CallbackError::WrongKind);
    }
    let wire: WireCallback =
        serde_json::from_slice(event.payload_json()).map_err(|_| CallbackError::Malformed)?;
    if wire.version != u64::from(WECHAT_VERSION) {
        return Err(CallbackError::UnsupportedVersion);
    }
    let verdict = if wire.errcode == 0 {
        wire.verdict()?
    } else {
        MediaVerdict::Unclear
    };
    let trace = TraceId::parse(wire.trace_id).ok_or(CallbackError::Malformed)?;
    Ok(MediaReceipt {
        app: event.app(),
        trace,
        verdict,
    })
}

#[derive(Deserialize)]
struct WireCallback {
    trace_id: String,
    version: u64,
    errcode: i64,
    #[serde(default, deserialize_with = "present")]
    result: Option<WireResult>,
    #[serde(default, deserialize_with = "present")]
    detail: Option<Vec<WireDetail>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WireResult {
    Object { suggest: String, label: u64 },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WireDetail {
    Object {
        errcode: i64,
        #[serde(default, deserialize_with = "present")]
        strategy: Option<String>,
        #[serde(default, deserialize_with = "present")]
        suggest: Option<String>,
        #[serde(default, deserialize_with = "present")]
        label: Option<u64>,
        #[serde(default, deserialize_with = "present")]
        prob: Option<u8>,
    },
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

impl WireCallback {
    fn verdict(&self) -> Result<MediaVerdict, CallbackError> {
        let Some(WireResult::Object { suggest, label }) = &self.result else {
            return Err(CallbackError::Malformed);
        };
        let details = self.detail.as_ref().ok_or(CallbackError::Malformed)?;
        if details.len() > MAX_DETAILS {
            return Err(CallbackError::Malformed);
        }
        let verdict = classify(suggest, *label);
        // 综合结论才是判定来源；明细只能阻止放行，不能把不明确的综合结论提升为通过。
        if verdict == MediaVerdict::Pass
            && (details.is_empty() || !details.iter().all(WireDetail::supports_pass))
        {
            return Ok(MediaVerdict::Unclear);
        }
        Ok(verdict)
    }
}

impl WireDetail {
    fn supports_pass(&self) -> bool {
        let Self::Object {
            errcode,
            strategy,
            suggest,
            label,
            prob,
        } = self;
        *errcode == 0
            && strategy.as_deref().is_some_and(|name| {
                !name.is_empty() && name.len() <= 128 && name.bytes().all(|b| b.is_ascii_graphic())
            })
            && suggest.as_deref() == Some("pass")
            && *label == Some(100)
            && prob.is_some_and(|value| value <= 100)
    }
}

fn classify(suggest: &str, label: u64) -> MediaVerdict {
    match (suggest, label) {
        ("pass", 100) => MediaVerdict::Pass,
        ("review", 20001 | 20002 | 20006 | 21000) => MediaVerdict::Review,
        ("risky", 20001 | 20002 | 20006 | 21000) => MediaVerdict::Risky,
        _ => MediaVerdict::Unclear,
    }
}
