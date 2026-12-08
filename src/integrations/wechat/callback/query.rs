use std::collections::HashMap;

use super::{CallbackError, MAX_FUTURE_SKEW_SECONDS, MAX_QUERY_BYTES, check_identifier};

const MAX_NONCE_BYTES: usize = 128;
const MAX_ECHO_BYTES: usize = 1024;
const MAX_OPEN_ID_BYTES: usize = 128;

const GET_KEYS: &[&str] = &["signature", "timestamp", "nonce", "echostr"];
const POST_KEYS: &[&str] = &[
    "msg_signature",
    "timestamp",
    "nonce",
    "encrypt_type",
    "signature",
    "openid",
];

pub(super) struct SignedQuery {
    pub signature: [u8; 20],
    pub timestamp: String,
    pub seconds: u64,
    pub nonce: String,
}

pub(super) struct GetQuery {
    pub signed: SignedQuery,
    pub echo: String,
}

pub(super) fn get(raw: &str, now: u64) -> Result<GetQuery, CallbackError> {
    let mut fields = parse(raw, GET_KEYS)?;
    let signed = signed(&mut fields, "signature", now)?;
    let echo = fields.remove("echostr").ok_or(CallbackError::Malformed)?;
    if echo.is_empty() {
        return Err(CallbackError::Malformed);
    }
    if echo.len() > MAX_ECHO_BYTES {
        return Err(CallbackError::LimitExceeded);
    }
    Ok(GetQuery { signed, echo })
}

pub(super) fn post(raw: &str, now: u64) -> Result<SignedQuery, CallbackError> {
    let mut fields = parse(raw, POST_KEYS)?;
    if fields.get("encrypt_type").is_some_and(|mode| mode != "aes") {
        return Err(CallbackError::Malformed);
    }
    // 这两个辅助字段不是签名输入，也不参与应用选择。
    if let Some(value) = fields.get("signature") {
        decode_signature(value)?;
    }
    if let Some(value) = fields.get("openid") {
        check_identifier(value, MAX_OPEN_ID_BYTES)?;
    }
    signed(&mut fields, "msg_signature", now)
}

fn signed(
    fields: &mut HashMap<String, String>,
    signature_key: &str,
    now: u64,
) -> Result<SignedQuery, CallbackError> {
    let signature = decode_signature(
        &fields
            .remove(signature_key)
            .ok_or(CallbackError::Malformed)?,
    )?;
    let timestamp = fields.remove("timestamp").ok_or(CallbackError::Malformed)?;
    if timestamp.len() > 20 || !timestamp.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(CallbackError::Malformed);
    }
    let seconds: u64 = timestamp.parse().map_err(|_| CallbackError::Malformed)?;
    if seconds == 0 || seconds > now.saturating_add(MAX_FUTURE_SKEW_SECONDS) {
        return Err(CallbackError::Malformed);
    }
    let nonce = fields.remove("nonce").ok_or(CallbackError::Malformed)?;
    check_identifier(&nonce, MAX_NONCE_BYTES)?;
    Ok(SignedQuery {
        signature,
        timestamp,
        seconds,
        nonce,
    })
}

fn parse(raw: &str, allowed: &[&str]) -> Result<HashMap<String, String>, CallbackError> {
    if raw.len() > MAX_QUERY_BYTES {
        return Err(CallbackError::LimitExceeded);
    }
    let mut fields = HashMap::with_capacity(allowed.len());
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or(CallbackError::Malformed)?;
        let key = decode_component(key)?;
        if !allowed.contains(&key.as_str()) || fields.contains_key(&key) {
            return Err(CallbackError::Malformed);
        }
        fields.insert(key, decode_component(value)?);
    }
    Ok(fields)
}

fn decode_component(raw: &str) -> Result<String, CallbackError> {
    let mut decoded = Vec::with_capacity(raw.len());
    let mut bytes = raw.bytes();
    while let Some(byte) = bytes.next() {
        decoded.push(match byte {
            b'%' => {
                let hi = bytes.next().and_then(hex).ok_or(CallbackError::Malformed)?;
                let lo = bytes.next().and_then(hex).ok_or(CallbackError::Malformed)?;
                (hi << 4) | lo
            }
            b'+' => b' ',
            b'!'..=b'~' => byte,
            _ => return Err(CallbackError::Malformed),
        });
    }
    String::from_utf8(decoded).map_err(|_| CallbackError::Malformed)
}

fn decode_signature(value: &str) -> Result<[u8; 20], CallbackError> {
    if value.len() != 40 {
        return Err(CallbackError::Malformed);
    }
    let mut signature = [0; 20];
    let (digits, _) = value.as_bytes().as_chunks::<2>();
    for (byte, digits) in signature.iter_mut().zip(digits) {
        let hi = hex(digits[0]).ok_or(CallbackError::Malformed)?;
        let lo = hex(digits[1]).ok_or(CallbackError::Malformed)?;
        *byte = (hi << 4) | lo;
    }
    Ok(signature)
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}
