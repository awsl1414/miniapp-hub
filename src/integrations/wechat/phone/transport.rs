use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use serde_json::value::RawValue;
use tokio::time::{Instant, timeout_at};

use super::{ClientBuildError, DedicatedPhoneCode, PhoneFailure, PhoneRejection, VerifiedPhone};

const ENDPOINT: &str = "https://api.weixin.qq.com/wxa/business/getuserphonenumber";
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
const MAX_CODE_AGE: Duration = Duration::from_secs(5 * 60);
const MAX_CLOCK_SKEW: Duration = Duration::from_secs(30);

pub(super) struct PhoneClient {
    client: Client,
    endpoint: Url,
}

pub(super) enum Reply {
    Verified(VerifiedPhone),
    InvalidToken,
}

pub(super) struct WatermarkCheck<'a> {
    pub(super) app_id: &'a str,
    pub(super) started_at: SystemTime,
    pub(super) now: fn() -> SystemTime,
}

impl PhoneClient {
    pub(super) fn new() -> Result<Self, ClientBuildError> {
        Self::build(ENDPOINT, true)
    }

    #[cfg(test)]
    pub(super) fn endpoint(&self) -> &Url {
        &self.endpoint
    }

    pub(super) fn loopback(addr: std::net::SocketAddr) -> Self {
        assert!(addr.ip().is_loopback());
        Self::build(
            &format!("http://{addr}/wxa/business/getuserphonenumber"),
            false,
        )
        .unwrap()
    }

    fn build(endpoint: &str, https_only: bool) -> Result<Self, ClientBuildError> {
        let client = super::super::http::builder(https_only)
            .no_gzip()
            .no_brotli()
            .no_zstd()
            .no_deflate()
            // 禁止复用连接，避免底层 HTTP 客户端在池中连接失效时补发。
            .pool_max_idle_per_host(0)
            .build()
            .map_err(|_| ClientBuildError)?;
        Ok(Self {
            client,
            endpoint: Url::parse(endpoint).map_err(|_| ClientBuildError)?,
        })
    }

    pub(super) async fn exchange(
        &self,
        token: &str,
        open_id: &str,
        code: DedicatedPhoneCode,
        watermark: WatermarkCheck<'_>,
        deadline: Instant,
    ) -> Result<Reply, PhoneFailure> {
        let body = serde_json::to_vec(&WireRequest {
            code: &code.0,
            openid: open_id,
        })
        .map_err(|_| PhoneFailure::NotSent)?;
        let request = self
            .client
            .post(self.endpoint.clone())
            .query(&[("access_token", token)])
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .build()
            .map_err(|_| PhoneFailure::NotSent)?;
        if Instant::now() >= deadline {
            return Err(PhoneFailure::NotSent);
        }

        // 交给传输层后，只有建连错误能证明手机号 POST 尚未发出。
        let result = timeout_at(deadline, async {
            let response = self.client.execute(request).await.map_err(|error| {
                if error.is_connect() {
                    PhoneFailure::NotSent
                } else if error.is_timeout() {
                    PhoneFailure::UnknownTimeout
                } else {
                    PhoneFailure::Unknown
                }
            })?;
            if response.status() != StatusCode::OK {
                return Err(PhoneFailure::Unknown);
            }
            let body = super::super::http::read_bounded(response, MAX_RESPONSE_BYTES)
                .await
                .map_err(|_| PhoneFailure::Unknown)?;
            decode(&body, watermark)
        })
        .await
        .map_err(|_| PhoneFailure::UnknownTimeout)?;
        if Instant::now() >= deadline && !matches!(result, Err(PhoneFailure::NotSent)) {
            return Err(PhoneFailure::UnknownTimeout);
        }
        result
    }
}

#[derive(Serialize)]
struct WireRequest<'a> {
    code: &'a str,
    openid: &'a str,
}

#[derive(Deserialize)]
struct WireResponse {
    errcode: i64,
    #[serde(default, deserialize_with = "phone_info_object")]
    phone_info: Option<PhoneInfo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PhoneInfo {
    phone_number: String,
    pure_phone_number: String,
    country_code: String,
    #[serde(deserialize_with = "json_object")]
    watermark: Watermark,
}

#[derive(Deserialize)]
struct Watermark {
    appid: String,
    timestamp: i128,
}

fn phone_info_object<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<PhoneInfo>, D::Error> {
    json_object(deserializer).map(Some)
}

fn json_object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<T, D::Error> {
    let raw = <&RawValue>::deserialize(deserializer)?;
    if !raw.get().starts_with('{') {
        return Err(D::Error::custom("expected object"));
    }
    serde_json::from_str(raw.get()).map_err(|_| D::Error::custom("invalid object"))
}

fn decode(body: &[u8], watermark: WatermarkCheck<'_>) -> Result<Reply, PhoneFailure> {
    // Serde 的派生结构也接受数组，微信协议只返回 JSON 对象。
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(PhoneFailure::Unknown);
    }
    let reply: WireResponse = serde_json::from_slice(body).map_err(|_| PhoneFailure::Unknown)?;
    // 未知或矛盾的信封不能作为废弃共享凭证的依据。
    let info = match (reply.errcode, reply.phone_info) {
        (0, Some(info)) => info,
        (40001 | 40014 | 42001, None) => return Ok(Reply::InvalidToken),
        (40003 | 40013 | 40029, None) => {
            return Err(PhoneFailure::Rejected(PhoneRejection::CodeOrBinding));
        }
        _ => return Err(PhoneFailure::Unknown),
    };
    let watermark_at = watermark.verify(&info.watermark)?;
    Ok(Reply::Verified(VerifiedPhone {
        canonical_number: info.canonical_number()?,
        watermark_at,
    }))
}

impl WatermarkCheck<'_> {
    fn verify(&self, watermark: &Watermark) -> Result<SystemTime, PhoneFailure> {
        let rejected = PhoneFailure::Rejected(PhoneRejection::Watermark);
        let seconds = u64::try_from(watermark.timestamp).map_err(|_| rejected)?;
        let at = UNIX_EPOCH
            .checked_add(Duration::from_secs(seconds))
            .ok_or(rejected)?;
        let earliest = self
            .started_at
            .checked_sub(MAX_CODE_AGE)
            .ok_or(PhoneFailure::Unknown)?;
        let latest = (self.now)()
            .checked_add(MAX_CLOCK_SKEW)
            .ok_or(PhoneFailure::Unknown)?;
        if watermark.appid != self.app_id || at < earliest || at > latest {
            return Err(rejected);
        }
        Ok(at)
    }
}

impl PhoneInfo {
    fn canonical_number(&self) -> Result<String, PhoneFailure> {
        let country = &self.country_code;
        let national = &self.pure_phone_number;
        if self.phone_number.is_empty()
            || !(1..=3).contains(&country.len())
            || country.starts_with('0')
            || national.is_empty()
            || country.len() + national.len() > 15
            || !country
                .bytes()
                .chain(national.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return Err(PhoneFailure::Unknown);
        }
        Ok(format!("+{country}{national}"))
    }
}
