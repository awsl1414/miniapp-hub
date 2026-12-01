use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub(super) const MAX_SAFE: u64 = (1 << 53) - 1;

pub(super) fn valid_token(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", try_from = "SummaryFields")]
pub(super) struct Summary {
    node_id: String,
    method_id: String,
    completed_at_ms: u64,
    download_bps: u64,
    upload_bps: u64,
    latency_ms: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SummaryFields {
    node_id: String,
    method_id: String,
    completed_at_ms: u64,
    download_bps: u64,
    upload_bps: u64,
    latency_ms: u64,
}

impl TryFrom<SummaryFields> for Summary {
    type Error = &'static str;

    fn try_from(fields: SummaryFields) -> Result<Self, Self::Error> {
        if !valid_token(&fields.node_id)
            || !valid_token(&fields.method_id)
            || fields.completed_at_ms > MAX_SAFE
            || !(1..=MAX_SAFE).contains(&fields.download_bps)
            || !(1..=MAX_SAFE).contains(&fields.upload_bps)
            || fields.latency_ms > MAX_SAFE
        {
            return Err("成绩摘要字段超出有效范围");
        }
        Ok(Self {
            node_id: fields.node_id,
            method_id: fields.method_id,
            completed_at_ms: fields.completed_at_ms,
            download_bps: fields.download_bps,
            upload_bps: fields.upload_bps,
            latency_ms: fields.latency_ms,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SummaryDigest([u8; 32]);

impl SummaryDigest {
    pub(super) fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub(super) fn bytes(self) -> [u8; 32] {
        self.0
    }
}

impl Summary {
    pub(super) fn node_method(&self) -> (&str, &str) {
        (&self.node_id, &self.method_id)
    }

    pub(super) fn readings(&self) -> [u64; 3] {
        [self.download_bps, self.upload_bps, self.latency_ms]
    }

    pub(super) fn completed_at_ms(&self) -> u64 {
        self.completed_at_ms
    }

    pub(super) fn digest(&self) -> SummaryDigest {
        // 持久化防重依赖此编码；JSON 的字段顺序与空白不能改变同一原动作的身份。
        let mut hash = Sha256::new();
        hash.update(b"precision-speed/result-summary/v1\0");
        for id in [&self.node_id, &self.method_id] {
            hash.update(id.as_bytes());
            hash.update([0]);
        }
        for value in [
            self.completed_at_ms,
            self.download_bps,
            self.upload_bps,
            self.latency_ms,
        ] {
            hash.update(value.to_be_bytes());
        }
        SummaryDigest(hash.finalize().into())
    }
}
