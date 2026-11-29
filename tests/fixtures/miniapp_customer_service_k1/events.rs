use std::fmt::Write as _;

use aws_lc_rs::{
    cipher::{AES_256, EncryptingKey, EncryptionContext, UnboundCipherKey},
    digest::{SHA1_FOR_LEGACY_USE_ONLY, digest},
    iv::FixedLength,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sea_orm::prelude::Uuid;
use serde_json::{Value, json};

use super::*;
use crate::integrations::wechat::callback::{CallbackError, CallbackVerifier};

const NOW: u64 = 1_750_000_000;
const SAMPLE: &str = include_str!("official-text.json");
const SYNTHETIC_OPEN_ID: &str = "fixture-open-id-never-in-diagnostics";
const SYNTHETIC_CONTENT: &str = "fixture-body-never-in-diagnostics";

fn fixture_app(id: u128) -> AppId {
    AppId::new(Uuid::from_u128(id)).unwrap()
}

fn verified(app: u8, payload: &str) -> VerifiedCallback<AppId> {
    verify(app, app, payload).unwrap()
}

fn verify(app: u8, recipient: u8, payload: &str) -> Result<VerifiedCallback<AppId>, CallbackError> {
    let key = [app; 32];
    let wechat_app_id = format!("wxFixtureK1App{app}");
    let recipient_app_id = format!("wxFixtureK1App{recipient}");
    let token = format!("SyntheticK1Token{app}");
    let mut frame = b"0123456789012345".to_vec();
    frame.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_be_bytes());
    frame.extend_from_slice(payload.as_bytes());
    frame.extend_from_slice(recipient_app_id.as_bytes());
    let padding = 32 - frame.len() % 32;
    frame.resize(frame.len() + padding, u8::try_from(padding).unwrap());
    let cipher = EncryptingKey::cbc(UnboundCipherKey::new(&AES_256, &key).unwrap()).unwrap();
    let iv = FixedLength::from(<[u8; 16]>::try_from(&key[..16]).unwrap());
    cipher
        .less_safe_encrypt(&mut frame, EncryptionContext::Iv128(iv))
        .unwrap();
    let encrypted = STANDARD.encode(frame);
    let timestamp = NOW.to_string();
    let nonce = "fixtureNonce";
    let mut signed = [token.as_str(), &timestamp, nonce, &encrypted];
    signed.sort_unstable();
    let signature = digest(&SHA1_FOR_LEGACY_USE_ONLY, signed.concat().as_bytes());
    let mut hex = String::new();
    for byte in signature.as_ref() {
        write!(hex, "{byte:02x}").unwrap();
    }
    let query = format!(
        "timestamp={timestamp}&nonce={nonce}&msg_signature={hex}&openid=query-not-the-identity"
    );
    let encoded_key = STANDARD.encode(key);
    CallbackVerifier::new(
        fixture_app(u128::from(app)),
        &wechat_app_id,
        &token,
        encoded_key.trim_end_matches('='),
    )
    .unwrap()
    .verify_post(
        &query,
        &serde_json::to_vec(&json!({"Encrypt": encrypted, "ToUserName": "gh_outer_not_app"}))
            .unwrap(),
        NOW,
    )
}

fn sample() -> Value {
    serde_json::from_str(SAMPLE).unwrap()
}

fn text(event: CustomerServiceEvent) -> CustomerText {
    let CustomerServiceEvent::Text(text) = event else {
        panic!("预期仅返回客服文本收件数据");
    };
    text
}

#[test]
fn official_text_maps_only_inbox_fields() {
    let verified = verified(1, SAMPLE);
    assert_eq!(verified.kind(), TEXT_CALLBACK_KIND);
    let parsed = text(parse(verified).unwrap());
    assert_eq!(
        parsed.inbox_key(),
        (
            fixture_app(1),
            NonZeroU64::new(1_234_567_890_123_456).unwrap()
        )
    );
    assert_eq!(parsed.sender().app(), fixture_app(1));
    assert_eq!(parsed.sender().open_id_for_storage(), "fromUser");
    assert_eq!(parsed.created_at_seconds(), 1_482_048_670);
    assert_eq!(parsed.content_for_storage(), "this is a test");
}

#[test]
fn exact_id_and_sender_are_scoped_to_verified_app() {
    let input = SAMPLE.replace("1234567890123456", "9007199254740993");
    let adjacent_input = input.replace("9007199254740993", "9007199254740992");
    let a = text(parse(verified(1, &input)).unwrap());
    let adjacent = text(parse(verified(1, &adjacent_input)).unwrap());
    let b = text(parse(verified(2, &input)).unwrap());
    assert_eq!(a.inbox_key().1.get(), 9_007_199_254_740_993);
    assert_eq!(adjacent.inbox_key().1.get(), 9_007_199_254_740_992);
    assert_ne!(a.inbox_key(), adjacent.inbox_key());
    assert_eq!(a.inbox_key().1, b.inbox_key().1);
    assert_ne!(a.inbox_key(), b.inbox_key());
    assert_eq!(
        a.sender().open_id_for_storage(),
        b.sender().open_id_for_storage()
    );
    assert_ne!(a.sender(), b.sender());
}

#[test]
fn a2_rejects_wrong_recipient_or_ambiguous_envelope_before_text_mapping() {
    assert_eq!(verify(1, 2, SAMPLE).unwrap_err(), CallbackError::Forbidden);
    for payload in [
        SAMPLE.replace(
            "\"MsgType\": \"text\"",
            "\"MsgType\": \"text\", \"Event\": \"user_enter_tempsession\"",
        ),
        SAMPLE.replace("\"MsgId\":", "\"MsgId\": 1, \"MsgId\":"),
    ] {
        assert_eq!(
            verify(1, 1, &payload).unwrap_err(),
            CallbackError::Malformed
        );
    }
}

#[test]
fn message_id_accepts_only_positive_unsigned_64_bit_json_integers() {
    let max = SAMPLE.replace("1234567890123456", "18446744073709551615");
    assert_eq!(
        text(parse(verified(1, &max)).unwrap()).inbox_key().1.get(),
        u64::MAX
    );
    for wrong in [
        "0",
        "-1",
        "18446744073709551616",
        "1.0",
        "1e0",
        r#""1""#,
        "true",
        "null",
        "[]",
        "{}",
    ] {
        let input = SAMPLE.replace("1234567890123456", wrong);
        assert_eq!(
            parse(verified(1, &input)).unwrap_err(),
            ParseError::Malformed
        );
    }
}

#[test]
fn non_text_kinds_cannot_turn_into_text_even_with_text_fields() {
    for (msg_type, event, expected) in [
        (
            "event",
            Some("user_enter_tempsession"),
            NonTextKind::EnterSession,
        ),
        ("image", None, NonTextKind::Image),
        ("miniprogrampage", None, NonTextKind::MiniappCard),
    ] {
        let mut payload = sample();
        payload["MsgType"] = json!(msg_type);
        if let Some(event) = event {
            payload["Event"] = json!(event);
            payload.as_object_mut().unwrap().remove("MsgId");
        }
        assert!(
            matches!(parse(verified(1, &payload.to_string())), Ok(CustomerServiceEvent::NonText(actual)) if actual == expected)
        );
    }
}

#[test]
fn unsupported_kinds_remain_distinct_from_known_non_text() {
    let mut payload = sample();
    payload["MsgType"] = json!("event");
    payload["Event"] = json!("other_event");
    assert!(matches!(
        parse(verified(1, &payload.to_string())),
        Ok(CustomerServiceEvent::Unsupported)
    ));
    for kind in ["Text", "voice", "transfer_customer_service"] {
        let mut payload = sample();
        payload["MsgType"] = json!(kind);
        assert!(matches!(
            parse(verified(1, &payload.to_string())),
            Ok(CustomerServiceEvent::Unsupported)
        ));
    }
}

#[test]
fn old_and_future_text_keep_original_create_time_without_a_reply_decision() {
    for seconds in [
        NOW - 48 * 3600 - 1,
        NOW - 48 * 3600,
        NOW,
        NOW + 1,
        NOW + 24 * 3600,
    ] {
        let mut payload = sample();
        payload["CreateTime"] = json!(seconds);
        let parsed = text(parse(verified(1, &payload.to_string())).unwrap());
        assert_eq!(parsed.created_at_seconds(), seconds);
    }
}

#[test]
fn reply_shaped_text_remains_inbox_content() {
    let mut payload = sample();
    let body = r#"{"msgtype":"text","touser":"not-a-recipient","text":{"content":"不要发送"}}"#;
    payload["Content"] = json!(body);
    payload["touser"] = json!("not-the-sender");
    let parsed = text(parse(verified(1, &payload.to_string())).unwrap());
    assert_eq!(parsed.content_for_storage(), body);
    assert_eq!(parsed.sender().open_id_for_storage(), "fromUser");
}

#[test]
fn rejects_missing_wrong_type_or_malformed_fields() {
    for field in ["FromUserName", "Content", "CreateTime", "MsgId"] {
        let mut payload = sample();
        payload.as_object_mut().unwrap().remove(field);
        assert_eq!(
            parse(verified(1, &payload.to_string())).unwrap_err(),
            ParseError::Malformed
        );
    }
    for (field, value) in [
        ("FromUserName", json!(123)),
        ("FromUserName", json!("")),
        ("FromUserName", json!("fr om")),
        ("FromUserName", json!("from\nuser")),
        ("Content", json!([])),
        ("Content", json!("")),
        ("Content", json!(" \t\n　")),
        ("Content", json!("bad\0body")),
        ("CreateTime", json!("1482048670")),
        ("CreateTime", json!(1482048670.0)),
        ("CreateTime", json!(-1)),
        ("CreateTime", json!(0)),
        ("CreateTime", json!(MAX_CREATE_TIME_SECONDS + 1)),
    ] {
        let mut payload = sample();
        payload[field] = value;
        assert_eq!(
            parse(verified(1, &payload.to_string())).unwrap_err(),
            ParseError::Malformed,
            "{field}"
        );
    }
}

#[test]
fn limits_decoded_bytes_without_mutating_text() {
    let mut payload = sample();
    let sender = "a".repeat(MAX_OPEN_ID_BYTES);
    let body = format!("  {}\t ", "测".repeat((MAX_CONTENT_BYTES - 4) / 3));
    assert_eq!(body.len(), MAX_CONTENT_BYTES);
    payload["Content"] = json!(body);
    payload["FromUserName"] = json!(sender);
    payload["CreateTime"] = json!(MAX_CREATE_TIME_SECONDS);
    let parsed = text(parse(verified(1, &payload.to_string())).unwrap());
    assert_eq!(parsed.content_for_storage(), body);
    assert_eq!(parsed.sender().open_id_for_storage(), sender);
    assert_eq!(parsed.created_at_seconds(), MAX_CREATE_TIME_SECONDS);

    payload["Content"] = json!(format!("{body}测"));
    assert_eq!(
        parse(verified(1, &payload.to_string())).unwrap_err(),
        ParseError::LimitExceeded
    );
    payload["Content"] = json!(body);
    payload["FromUserName"] = json!(format!("{sender}x"));
    assert_eq!(
        parse(verified(1, &payload.to_string())).unwrap_err(),
        ParseError::LimitExceeded
    );
}

#[test]
fn sensitive_values_and_serde_errors_are_not_exposed_in_diagnostics() {
    let mut payload = sample();
    payload["Content"] = json!(SYNTHETIC_CONTENT);
    payload["FromUserName"] = json!(SYNTHETIC_OPEN_ID);
    let result = parse(verified(1, &payload.to_string()));
    let debug = format!("{result:#?}");
    assert!(debug.contains("CustomerText([REDACTED])"));
    assert!(!debug.contains(SYNTHETIC_CONTENT));
    assert!(!debug.contains(SYNTHETIC_OPEN_ID));
    assert_eq!(
        format!("{:?}", text(result.unwrap()).sender()),
        "CustomerSender([REDACTED])"
    );

    payload["MsgId"] = json!(SYNTHETIC_CONTENT);
    let error = parse(verified(1, &payload.to_string())).unwrap_err();
    assert_eq!(error, ParseError::Malformed);
    assert_eq!(format!("{error:?}"), "Malformed");
    assert_eq!(error.to_string(), "微信客服文本格式无效");
    assert!(std::error::Error::source(&error).is_none());
}
