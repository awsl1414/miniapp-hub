use aws_lc_rs::{
    cipher::{AES_256, EncryptingKey, EncryptionContext, UnboundCipherKey},
    iv::FixedLength,
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use serde_json::{Value, json};

use super::{CallbackError, CallbackVerifier, ConfigError, MAX_BODY_BYTES, MAX_QUERY_BYTES};

#[path = "../../../../tests/fixtures/wechat_foundation_a2/vectors.rs"]
pub(super) mod vectors;
use vectors::*;
const NOW: u64 = 1_750_000_000;
const A: TestBinding = TestBinding {
    id: 1,
    app_id: "wxCallbackA",
    token: "LocalTokenAlpha",
    key: [0x31; 32],
};
const B: TestBinding = TestBinding {
    id: 2,
    app_id: "wxCallbackB",
    token: "LocalTokenBeta",
    key: [0x42; 32],
};
const TEXT: &[u8] = br#"{"ToUserName":"gh_only_an_account","MsgType":"text","Content":"sensitive message","MsgId":2333333333333333333}"#;

#[derive(Clone, Copy)]
struct TestBinding {
    id: u32,
    app_id: &'static str,
    token: &'static str,
    key: [u8; 32],
}

impl TestBinding {
    fn verifier(self) -> CallbackVerifier<u32> {
        CallbackVerifier::new(
            self.id,
            self.app_id,
            self.token,
            &STANDARD_NO_PAD.encode(self.key),
        )
        .unwrap()
    }

    fn post(self, message: &[u8], recipient: &str) -> (String, Vec<u8>) {
        let frame = padded_frame(message, recipient, u32::try_from(message.len()).unwrap());
        self.post_frame(frame)
    }

    fn post_frame(self, frame: Vec<u8>) -> (String, Vec<u8>) {
        let encrypt = encrypt_frame(self.key, frame);
        (post_query(self.token, &encrypt), envelope(&encrypt))
    }
}

fn padded_frame(message: &[u8], recipient: &str, declared: u32) -> Vec<u8> {
    let mut frame = b"0123456789012345".to_vec();
    frame.extend_from_slice(&declared.to_be_bytes());
    frame.extend_from_slice(message);
    frame.extend_from_slice(recipient.as_bytes());
    let count = 32 - frame.len() % 32;
    frame.resize(frame.len() + count, count as u8);
    frame
}

fn encrypt_frame(key: [u8; 32], mut frame: Vec<u8>) -> String {
    let cipher = EncryptingKey::cbc(UnboundCipherKey::new(&AES_256, &key).unwrap()).unwrap();
    let iv: [u8; 16] = key[..16].try_into().unwrap();
    cipher
        .less_safe_encrypt(&mut frame, EncryptionContext::Iv128(FixedLength::from(iv)))
        .unwrap();
    STANDARD.encode(frame)
}

fn hex_signature<const N: usize>(fields: [&str; N]) -> String {
    use std::fmt::Write as _;
    let mut hex = String::with_capacity(40);
    for byte in super::security::signature(fields).as_ref() {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

fn get_query(token: &str, timestamp: &str, echo: &str) -> String {
    let signature = hex_signature([token, timestamp, "99"]);
    format!("signature={signature}&timestamp={timestamp}&nonce=99&echostr={echo}")
}

fn post_query(token: &str, encrypt: &str) -> String {
    let timestamp = NOW.to_string();
    let signature = hex_signature([token, &timestamp, "99", encrypt]);
    format!("msg_signature={signature}&timestamp={timestamp}&nonce=99")
}

fn envelope(encrypt: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"Encrypt": encrypt, "ToUserName": "gh_untrusted"})).unwrap()
}

#[test]
fn official_get_exact_bytes() {
    let verifier = CallbackVerifier::new(1, OFFICIAL_APP, "AAAAA", OFFICIAL_KEY).unwrap();
    let response = verifier.verify_get(OFFICIAL_GET, NOW).unwrap();
    assert_eq!(response.into_bytes(), b"4375120948345356249");
}

#[test]
fn official_post_exact_message_and_routing_key() {
    let verifier = CallbackVerifier::new(1, OFFICIAL_APP, "AAAAA", OFFICIAL_KEY).unwrap();
    let body = json!({"ToUserName": "gh_97417a04a28d", "Encrypt": OFFICIAL_ENCRYPT});
    let body = serde_json::to_vec(&body).unwrap();
    let result = verifier.verify_post(OFFICIAL_POST, &body, NOW).unwrap();
    assert_eq!(result.app(), 1);
    assert_eq!(result.kind(), ("event", Some("debug_demo")));
    assert_eq!(result.verified_times(), (1_714_112_445, NOW));
    assert_eq!(result.payload_json(), OFFICIAL_MESSAGE);
}

#[test]
fn query_decodes_once_and_echoes_without_normalizing() {
    let query = get_query(A.token, "01750000000", "%E5%BE%AE%2B+%2520%0A%00%3D%26");
    let query = query.replace("nonce=99", "%6Eonce=%39%39");
    let echo = A.verifier().verify_get(&query, NOW).unwrap().into_bytes();
    assert_eq!(echo, "微+ %20\n\0=&".as_bytes());
}

#[test]
fn query_rejects_duplicates_unknown_broken_escape_or_missing_fields() {
    let good = get_query(A.token, &NOW.to_string(), "echo");
    for suffix in [
        "&nonce=99",
        "&%6eonce=99",
        "&extra=yes",
        "&&",
        "&",
        "&=x",
        "&fragment",
        "&msg_signature=x",
    ] {
        assert_eq!(
            A.verifier()
                .verify_get(&format!("{good}{suffix}"), NOW)
                .unwrap_err(),
            CallbackError::Malformed
        );
    }
    for echo in ["", "%", "%1", "%Q0", "%ff", "%C0%AF"] {
        assert_eq!(
            A.verifier()
                .verify_get(&get_query(A.token, &NOW.to_string(), echo), NOW)
                .unwrap_err(),
            CallbackError::Malformed
        );
    }
    for field in ["signature", "timestamp", "nonce", "echostr"] {
        let query = good
            .split('&')
            .filter(|pair| !pair.starts_with(field))
            .collect::<Vec<_>>()
            .join("&");
        assert_eq!(
            A.verifier().verify_get(&query, NOW).unwrap_err(),
            CallbackError::Malformed
        );
    }
}

#[test]
fn timestamp_checks_do_not_reject_historical_retries() {
    let verifier = A.verifier();
    for timestamp in [
        "0",
        "-1",
        "",
        "18446744073709551616",
        "1750000301",
        "1e9",
        "1750000000.0",
    ] {
        assert_eq!(
            verifier
                .verify_get(&get_query(A.token, timestamp, "echo"), NOW)
                .unwrap_err(),
            CallbackError::Malformed
        );
    }
    for timestamp in ["1", "1750000300"] {
        assert_eq!(
            verifier
                .verify_get(&get_query(A.token, timestamp, "echo"), NOW)
                .unwrap()
                .into_bytes(),
            b"echo"
        );
    }
}

#[test]
fn signatures_are_fixed_size_and_verified_before_base64_decode() {
    let verifier = A.verifier();
    let query = get_query(A.token, &NOW.to_string(), "echo");
    let (_, rest) = query.split_once('&').unwrap();
    assert_eq!(
        verifier
            .verify_get(&format!("signature={}&{rest}", "0".repeat(40)), NOW)
            .unwrap_err(),
        CallbackError::Forbidden
    );
    for invalid in ["0".repeat(39), "0".repeat(41), "x".repeat(40)] {
        assert_eq!(
            verifier
                .verify_get(&format!("signature={invalid}&{rest}"), NOW)
                .unwrap_err(),
            CallbackError::Malformed
        );
    }
    let not_base64 = "***";
    assert_eq!(
        verifier
            .verify_post(&post_query(B.token, not_base64), &envelope(not_base64), NOW)
            .unwrap_err(),
        CallbackError::Forbidden
    );
    assert_eq!(
        verifier
            .verify_post(&post_query(A.token, not_base64), &envelope(not_base64), NOW)
            .unwrap_err(),
        CallbackError::Malformed
    );
}

#[test]
fn applications_are_independent_and_outer_accounts_do_not_bind() {
    let (qa, ba) = A.post(TEXT, A.app_id);
    let (qb, bb) = B.post(TEXT, B.app_id);
    let a = A.verifier();
    let b = B.verifier();
    assert_eq!(a.verify_post(&qa, &ba, NOW).unwrap().app(), A.id);
    assert_eq!(b.verify_post(&qb, &bb, NOW).unwrap().app(), B.id);
    assert_eq!(
        a.verify_post(&qb, &bb, NOW).unwrap_err(),
        CallbackError::Forbidden
    );
    assert_eq!(
        b.verify_post(&qa, &ba, NOW).unwrap_err(),
        CallbackError::Forbidden
    );
    let challenge = get_query(A.token, &NOW.to_string(), "echo");
    assert_eq!(
        b.verify_get(&challenge, NOW).unwrap_err(),
        CallbackError::Forbidden
    );
    let (wrong_recipient, body) = A.post(TEXT, B.app_id);
    assert_eq!(
        a.verify_post(&wrong_recipient, &body, NOW).unwrap_err(),
        CallbackError::Forbidden
    );
    let (extra_trailer, body) = A.post(TEXT, &format!("{}junk", A.app_id));
    assert_eq!(
        a.verify_post(&extra_trailer, &body, NOW).unwrap_err(),
        CallbackError::Forbidden
    );
    let query = format!("{qa}&openid=someone_else&signature={}", "0".repeat(40));
    let received = a.verify_post(&query, &ba, NOW).unwrap();
    assert_eq!(received.payload_json(), TEXT);
    let parsed: Value = serde_json::from_slice(received.payload_json()).unwrap();
    assert_eq!(parsed["MsgId"].as_u64(), Some(2_333_333_333_333_333_333));
    for altered in [
        qa.replace("nonce=99", "nonce=98"),
        qa.replace("timestamp=1750000000", "timestamp=1750000001"),
    ] {
        assert_eq!(
            a.verify_post(&altered, &ba, NOW).unwrap_err(),
            CallbackError::Forbidden
        );
    }
}

#[test]
fn correct_signature_with_wrong_aes_key_cannot_produce_an_event() {
    let (query, body) = A.post(TEXT, A.app_id);
    let mismatched = TestBinding { key: B.key, ..A }.verifier();
    assert_eq!(
        mismatched.verify_post(&query, &body, NOW).unwrap_err(),
        CallbackError::Malformed
    );
}

#[test]
fn post_needs_message_signature_and_only_accepts_aes_mode() {
    let (query, body) = A.post(TEXT, A.app_id);
    for bad_query in [
        query.replace("msg_signature", "signature"),
        format!("{query}&encrypt_type=raw"),
        format!("{query}&encrypt_type=aes&encrypt_type=aes"),
        format!("{query}&openid=a&%6fpenid=b"),
    ] {
        assert_eq!(
            A.verifier()
                .verify_post(&bad_query, &body, NOW)
                .unwrap_err(),
            CallbackError::Malformed
        );
    }
    assert!(
        A.verifier()
            .verify_post(&format!("{query}&encrypt_type=aes"), &body, NOW)
            .is_ok()
    );
}

#[test]
fn rejects_cleartext_xml_mixed_or_ambiguous_envelopes() {
    let (query, _) = A.post(TEXT, A.app_id);
    for body in [
        TEXT,
        b"<xml><Encrypt>AA==</Encrypt></xml>",
        br#"["AA=="]"#,
        br#"{"Encrypt":"AA==","MsgType":"text","Content":"plaintext"}"#,
        br#"{"Encrypt":"AA==","\u0045ncrypt":"AQ=="}"#,
        br#"{"Encrypt":"AA==","ToUserName":"a","ToUserName":"b"}"#,
        br#"{"Encrypt":"AA==","ToUserName":null}"#,
        br#"{"Encrypt":null}"#,
        br#"{"Encrypt":""}"#,
        br#"{"Encrypt":"AA=="}{}"#,
        b"{\"Encrypt\":\"\xff\"}",
    ] {
        assert_eq!(
            A.verifier().verify_post(&query, body, NOW).unwrap_err(),
            CallbackError::Malformed
        );
    }
}

#[test]
fn rejects_ciphertext_tampering_and_truncation() {
    let (query, body) = A.post(TEXT, A.app_id);
    let outer: Value = serde_json::from_slice(&body).unwrap();
    let encrypt = outer["Encrypt"].as_str().unwrap();
    let mut text = encrypt.to_owned();
    text.replace_range(0..1, if text.starts_with('A') { "B" } else { "A" });
    assert_eq!(
        A.verifier()
            .verify_post(&query, &envelope(&text), NOW)
            .unwrap_err(),
        CallbackError::Forbidden
    );
    let without_padding = encrypt.trim_end_matches('=');
    assert_ne!(without_padding, encrypt);
    assert_eq!(
        A.verifier()
            .verify_post(
                &post_query(A.token, without_padding),
                &envelope(without_padding),
                NOW
            )
            .unwrap_err(),
        CallbackError::Malformed
    );
    let mut bytes = STANDARD.decode(encrypt).unwrap();
    bytes.truncate(bytes.len() - 1);
    let truncated = STANDARD.encode(bytes);
    assert_eq!(
        A.verifier()
            .verify_post(&post_query(A.token, &truncated), &envelope(&truncated), NOW)
            .unwrap_err(),
        CallbackError::Malformed
    );
}

#[test]
fn verifies_all_padding_bytes_and_network_length() {
    let verifier = A.verifier();
    let valid = padded_frame(TEXT, A.app_id, TEXT.len() as u32);
    for count in [0, 33, 255] {
        let mut frame = valid.clone();
        *frame.last_mut().unwrap() = count;
        let (query, body) = A.post_frame(frame);
        assert_eq!(
            verifier.verify_post(&query, &body, NOW).unwrap_err(),
            CallbackError::Malformed
        );
    }
    let mut frame = valid;
    let last_but_one = frame.len() - 2;
    assert!(frame[last_but_one] > 1);
    frame[last_but_one] ^= 1;
    let frames = [
        frame,
        padded_frame(&[], "", 0),
        padded_frame(TEXT, A.app_id, 400),
        padded_frame(TEXT, "", TEXT.len() as u32),
    ];
    for frame in frames {
        let (query, body) = A.post_frame(frame);
        assert_eq!(
            verifier.verify_post(&query, &body, NOW).unwrap_err(),
            CallbackError::Malformed
        );
    }
    let (query, body) = A.post_frame(padded_frame(TEXT, A.app_id, u32::MAX));
    assert_eq!(
        verifier.verify_post(&query, &body, NOW).unwrap_err(),
        CallbackError::LimitExceeded
    );
    for pad in [1, 16, 17, 32] {
        let mut message = TEXT.to_vec();
        while !(20 + message.len() + A.app_id.len() + pad).is_multiple_of(32) {
            message.push(b' ');
        }
        let (query, body) = A.post(&message, A.app_id);
        assert_eq!(
            verifier
                .verify_post(&query, &body, NOW)
                .unwrap()
                .payload_json(),
            message
        );
    }
}

#[test]
fn media_appid_is_required_and_card_appid_is_not_a_binding() {
    let verifier = A.verifier();
    for (app_field, expected) in [
        (r#", "appid":"wxCallbackA""#, None),
        (r#", "appid":"wxCallbackB""#, Some(CallbackError::Forbidden)),
        (r#", "appid":"gh_expected""#, Some(CallbackError::Forbidden)),
        (r#", "appid":null"#, Some(CallbackError::Malformed)),
        ("", Some(CallbackError::Malformed)),
    ] {
        let payload = format!(
            r#"{{"ToUserName":"gh_expected","MsgType":"event","Event":"wxa_media_check"{app_field}}}"#
        );
        let (query, body) = A.post(payload.as_bytes(), A.app_id);
        let result = verifier.verify_post(&query, &body, NOW);
        if let Some(error) = expected {
            assert_eq!(result.unwrap_err(), error);
        } else {
            assert_eq!(result.unwrap().kind(), ("event", Some("wxa_media_check")));
        }
    }
    let card =
        br#"{"ToUserName":"gh_expected","MsgType":"miniprogrampage","AppId":"wxAnotherApp"}"#;
    let (query, body) = A.post(card, A.app_id);
    assert_eq!(
        verifier.verify_post(&query, &body, NOW).unwrap().kind(),
        ("miniprogrampage", None)
    );
}

#[test]
fn rejects_invalid_inner_shape_and_duplicates_even_in_unknown_nested_fields() {
    for message in [
        &b"not json"[..],
        br#"["text","gh_account"]"#,
        br#"{"MsgType":"event","ToUserName":"gh_account"}"#,
        br#"{"MsgType":"text","Event":null,"ToUserName":"gh_account"}"#,
        br#"{"MsgType":"text","Event":"fake","ToUserName":"gh_account"}"#,
        br#"{"MsgType":"text","ToUserName":null}"#,
        br#"{"MsgType":"","ToUserName":"gh_account"}"#,
        br#"{"MsgType":"text","MsgType":"event","ToUserName":"gh_account"}"#,
        br#"{"MsgType":"text","ToUserName":"gh_account","Other":[{"same":1,"\u0073ame":2}]}"#,
        br#"{"MsgType":"text","ToUserName":"gh_account"} null"#,
        b"{\"MsgType\":\"text\",\"ToUserName\":\"gh\",\"value\":\"\xff\"}",
    ] {
        let (query, body) = A.post(message, A.app_id);
        assert_eq!(
            A.verifier().verify_post(&query, &body, NOW).unwrap_err(),
            CallbackError::Malformed
        );
    }
}

#[test]
fn limits_raw_query_nonce_echo_and_body() {
    let verifier = A.verifier();
    let query = get_query(A.token, &NOW.to_string(), &"e".repeat(1024));
    assert_eq!(
        verifier.verify_get(&query, NOW).unwrap().into_bytes().len(),
        1024
    );
    assert_eq!(
        verifier
            .verify_get(
                &get_query(A.token, &NOW.to_string(), &"e".repeat(1025)),
                NOW
            )
            .unwrap_err(),
        CallbackError::LimitExceeded
    );
    let too_long_nonce = query.replace("nonce=99", &format!("nonce={}", "n".repeat(129)));
    assert_eq!(
        verifier.verify_get(&too_long_nonce, NOW).unwrap_err(),
        CallbackError::LimitExceeded
    );
    assert_eq!(
        verifier
            .verify_get(&"x".repeat(MAX_QUERY_BYTES + 1), NOW)
            .unwrap_err(),
        CallbackError::LimitExceeded
    );
    let (query, mut body) = A.post(TEXT, A.app_id);
    body.resize(MAX_BODY_BYTES, b' ');
    assert!(verifier.verify_post(&query, &body, NOW).is_ok());
    body.push(b' ');
    assert_eq!(
        verifier.verify_post(&query, &body, NOW).unwrap_err(),
        CallbackError::LimitExceeded
    );
}

#[test]
fn limits_json_containers_and_decoded_strings_including_unknown_values() {
    let verifier = A.verifier();
    for depth in [15, 16] {
        let payload = format!(
            r#"{{"ToUserName":"gh","MsgType":"text","nested":{}"[{{"{}}}"#,
            "[".repeat(depth),
            "]".repeat(depth)
        );
        let (query, body) = A.post(payload.as_bytes(), A.app_id);
        let result = verifier.verify_post(&query, &body, NOW);
        if depth == 15 {
            assert!(result.is_ok());
        } else {
            assert_eq!(result.unwrap_err(), CallbackError::LimitExceeded);
        }
    }
    for value in [
        json!(vec![0; 1025]),
        json!("x".repeat(8193)),
        json!({"x".repeat(129): 0}),
    ] {
        let payload = json!({"ToUserName":"gh","MsgType":"text","unknown":value});
        let (query, body) = A.post(&serde_json::to_vec(&payload).unwrap(), A.app_id);
        assert_eq!(
            verifier.verify_post(&query, &body, NOW).unwrap_err(),
            CallbackError::LimitExceeded
        );
    }
    let too_deep = format!(
        r#"{{"Encrypt":[],"unknown":{}0{}}}"#,
        "[".repeat(16),
        "]".repeat(16)
    );
    assert_eq!(
        verifier
            .verify_post(&post_query(A.token, "unused"), too_deep.as_bytes(), NOW)
            .unwrap_err(),
        CallbackError::LimitExceeded
    );
}

#[test]
fn configuration_requires_explicit_usable_values_and_canonical_key() {
    for app in ["", "bad app", "wx\0bad"] {
        assert_eq!(
            CallbackVerifier::new(1, app, A.token, OFFICIAL_KEY).unwrap_err(),
            ConfigError::AppId
        );
    }
    for token in ["", " ", "token\n"] {
        assert_eq!(
            CallbackVerifier::new(1, A.app_id, token, OFFICIAL_KEY).unwrap_err(),
            ConfigError::Token
        );
    }
    for key in [
        "",
        "-".repeat(43).as_str(),
        &format!("{OFFICIAL_KEY}="),
        &format!("{}B", &OFFICIAL_KEY[..42]),
    ] {
        assert_eq!(
            CallbackVerifier::new(1, A.app_id, A.token, key).unwrap_err(),
            ConfigError::EncodingAesKey
        );
    }
}

#[test]
fn debug_and_errors_never_include_secrets_payload_or_challenge() {
    let verifier = A.verifier();
    let (query, body) = A.post(TEXT, A.app_id);
    let verified = verifier.verify_post(&query, &body, NOW).unwrap();
    let challenge = verifier
        .verify_get(&get_query(A.token, &NOW.to_string(), "sensitive_echo"), NOW)
        .unwrap();
    let error = verifier
        .verify_post(&query, br#"{"sensitive_message":true}"#, NOW)
        .unwrap_err();
    assert_eq!(format!("{verifier:?}"), "CallbackVerifier([REDACTED])");
    assert_eq!(format!("{verified:?}"), "VerifiedCallback([REDACTED])");
    assert_eq!(format!("{challenge:?}"), "Challenge([REDACTED])");
    assert_eq!(format!("{error:?}: {error}"), "Malformed: 微信回调格式无效");
    assert_eq!(
        std::error::Error::source(&error).map(ToString::to_string),
        None
    );
}
