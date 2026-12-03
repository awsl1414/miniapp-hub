use std::{fmt::Write as _, time::Duration};

use aws_lc_rs::{
    cipher::{AES_256, EncryptingKey, EncryptionContext, UnboundCipherKey},
    digest::{SHA1_FOR_LEGACY_USE_ONLY, digest},
    iv::FixedLength,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sea_orm::prelude::Uuid;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

use super::*;
use crate::integrations::wechat::{
    WechatCredentials,
    access_token::AppAccessTokens,
    callback::{CallbackError as A2Error, CallbackVerifier, VerifiedCallback},
};

const WAIT: Duration = Duration::from_secs(2);
const TOKEN: &str = "fixture-media-token+/?&";
const OPEN_ID: &str = "fixture-media-open-id";
const TRACE: &str = "Case-Sensitive-fixture-Trace-7_9";
const NOW: u64 = 1_750_000_000;
const SAMPLE: &str = include_str!("media-result.json");

fn id(app: u8) -> AppId {
    AppId::new(Uuid::from_u128(u128::from(app))).unwrap()
}

fn review_url(app: AppId) -> ReviewUrl {
    let origin = ReviewOrigin::from_system_config("https://media-review.example.invalid").unwrap();
    origin.url_for_ticket(ReviewTicket::issue(app).unwrap())
}

#[test]
fn url_is_constructed_from_system_origin_and_app_bound_ticket() {
    for bad in [
        "http://media-review.example.invalid",
        "https://media-review.example.invalid/input.png",
        "https://media-review.example.invalid/a/..",
        "https://media-review.example.invalid/?x=1",
        "https://media-review.example.invalid/#part",
        "https://user@media-review.example.invalid",
        "https://127.0.0.1",
        "https://[::1]",
    ] {
        assert!(ReviewOrigin::from_system_config(bad).is_err());
    }
    let app = id(1);
    let origin = ReviewOrigin::from_system_config("https://media-review.example.invalid/").unwrap();
    let ticket = ReviewTicket::issue(app).unwrap();
    let ticket_digest = ticket.digest_for_storage();
    let url = origin.url_for_ticket(ticket);
    assert!(same_app(app, app, &url));
    assert!(!same_app(app, id(2), &url));
    assert!(!same_app(id(2), id(2), &url));
    let prefix = "https://media-review.example.invalid/internal/wechat-media-review/";
    let raw = url.for_wechat_request().strip_prefix(prefix).unwrap();
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(raw)
        .unwrap();
    assert_eq!(decoded.len(), 16);
    let expected: [u8; 32] = sha2::Sha256::digest(decoded).into();
    assert_eq!(ticket_digest, expected);
    assert_ne!(
        ticket_digest,
        ReviewTicket::issue(app).unwrap().digest_for_storage()
    );
    assert!(!format!("{url:?}").contains(raw));
}

use sha2::Digest as _;

fn verify(app: u8, recipient: u8, payload: &str) -> Result<VerifiedCallback<AppId>, A2Error> {
    let (query, body) = callback_wire(app, recipient, payload, NOW);
    CallbackVerifier::new(
        id(app),
        &format!("wxFixtureM1App{app}"),
        &format!("SyntheticM1SigningToken{app}"),
        STANDARD.encode([app; 32]).trim_end_matches('='),
    )
    .unwrap()
    .verify_post(&query, body.as_bytes(), NOW)
}

pub(crate) fn callback_wire(app: u8, recipient: u8, payload: &str, now: u64) -> (String, String) {
    let key = [app; 32];
    let recipient = format!("wxFixtureM1App{recipient}");
    let token = format!("SyntheticM1SigningToken{app}");
    let mut frame = b"0123456789012345".to_vec();
    frame.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_be_bytes());
    frame.extend_from_slice(payload.as_bytes());
    frame.extend_from_slice(recipient.as_bytes());
    let padding = 32 - frame.len() % 32;
    frame.resize(frame.len() + padding, u8::try_from(padding).unwrap());
    let cipher = EncryptingKey::cbc(UnboundCipherKey::new(&AES_256, &key).unwrap()).unwrap();
    let iv = FixedLength::from(<[u8; 16]>::try_from(&key[..16]).unwrap());
    cipher
        .less_safe_encrypt(&mut frame, EncryptionContext::Iv128(iv))
        .unwrap();
    let encrypted = STANDARD.encode(frame);
    let timestamp = now.to_string();
    let nonce = "syntheticNonce";
    let mut signed = [token.as_str(), &timestamp, nonce, &encrypted];
    signed.sort_unstable();
    let signature = digest(&SHA1_FOR_LEGACY_USE_ONLY, signed.concat().as_bytes());
    let mut hex = String::new();
    for byte in signature.as_ref() {
        write!(hex, "{byte:02x}").unwrap();
    }
    let query = format!("timestamp={timestamp}&nonce={nonce}&msg_signature={hex}");
    (query, json!({"Encrypt":encrypted}).to_string())
}

fn receipt(payload: &str) -> Result<MediaReceipt, CallbackError> {
    parse_callback(verify(1, 1, payload).unwrap())
}

fn sample() -> Value {
    serde_json::from_str(SAMPLE).unwrap()
}

#[test]
fn verified_receipts_keep_exact_app_trace_and_no_diagnostics() {
    let first = receipt(SAMPLE).unwrap();
    let other_app = parse_callback(
        verify(2, 2, &SAMPLE.replace("wxFixtureM1App1", "wxFixtureM1App2")).unwrap(),
    )
    .unwrap();
    assert_eq!(first.key().0, id(1));
    assert_eq!(first.key().1.as_str(), TRACE);
    assert_eq!(first.key().1, other_app.key().1);
    assert_ne!(first.key(), other_app.key());
    let other_trace = receipt(&SAMPLE.replace(TRACE, &TRACE.to_ascii_lowercase())).unwrap();
    assert_ne!(first.key(), other_trace.key());
    assert_eq!(first.verdict(), MediaVerdict::Pass);
    let changed = SAMPLE
        .replace("fixture-upstream-diagnostic", "another-diagnostic")
        .replace("1750000000", "1750000001");
    assert_eq!(first, receipt(&changed).unwrap());
    for secret in [
        TRACE,
        "fixture-upstream-diagnostic",
        "fixture-push-user",
        "content_model",
        "fixture-open-url",
    ] {
        assert!(!format!("{first:?}").contains(secret));
    }
}

#[test]
fn a2_blocks_mismatched_missing_or_ambiguous_app_before_mapping() {
    assert_eq!(verify(1, 2, SAMPLE).unwrap_err(), A2Error::Forbidden);
    assert_eq!(verify(2, 2, SAMPLE).unwrap_err(), A2Error::Forbidden);
    let mut missing = sample();
    missing.as_object_mut().unwrap().remove("appid");
    assert_eq!(
        verify(1, 1, &missing.to_string()).unwrap_err(),
        A2Error::Malformed
    );
    for (field, extra) in [
        ("trace_id", "\"other\""),
        ("suggest", "\"risky\""),
        ("version", "1"),
        ("Event", "\"other\""),
    ] {
        let key = format!("\"{field}\":");
        let duplicate = SAMPLE.replacen(&key, &format!("{key}{extra},{key}"), 1);
        assert_eq!(verify(1, 1, &duplicate).unwrap_err(), A2Error::Malformed);
    }
    assert_eq!(
        receipt(&SAMPLE.replace("wxa_media_check", "other_event")),
        Err(CallbackError::WrongKind)
    );
    let oversized = format!("{{\"padding\":\"{}\"}}", "x".repeat(64 * 1024));
    assert_eq!(
        verify(1, 1, &oversized).unwrap_err(),
        A2Error::LimitExceeded
    );
}

#[test]
fn result_requires_exact_v2_and_unambiguous_pass() {
    for (suggest, label, expected) in [
        ("review", 20002, MediaVerdict::Review),
        ("risky", 20006, MediaVerdict::Risky),
        ("PASS", 100, MediaVerdict::Unclear),
        ("future", 100, MediaVerdict::Unclear),
        ("pass", 20002, MediaVerdict::Unclear),
        ("pass", 99999, MediaVerdict::Unclear),
    ] {
        let mut value = sample();
        value["result"] = json!({"suggest":suggest,"label":label});
        assert_eq!(receipt(&value.to_string()).unwrap().verdict(), expected);
    }
    for field in ["result", "detail", "errcode", "trace_id", "version"] {
        let mut value = sample();
        value.as_object_mut().unwrap().remove(field);
        assert_eq!(receipt(&value.to_string()), Err(CallbackError::Malformed));
    }
    for (field, wrong) in [
        ("result", json!(["pass", 100])),
        ("result", json!(null)),
        ("detail", json!([[0, "content_model", "pass", 100, 90]])),
        ("detail", json!({})),
        ("detail", json!(vec![sample()["detail"][0].clone(); 33])),
        ("trace_id", json!(TRACE.to_string() + " ")),
        ("trace_id", json!("x".repeat(129))),
        ("trace_id", json!(123)),
        ("version", json!(2.0)),
        ("version", json!("2")),
    ] {
        let mut value = sample();
        value[field] = wrong;
        assert_eq!(receipt(&value.to_string()), Err(CallbackError::Malformed));
    }
    let mut value = sample();
    value["version"] = json!(3);
    assert_eq!(
        receipt(&value.to_string()),
        Err(CallbackError::UnsupportedVersion)
    );
}

#[test]
fn download_error_and_conflicting_detail_never_promote() {
    for (field, value) in [
        ("errcode", json!(-1008)),
        ("errcode", json!(-9999)),
        ("detail", json!([])),
    ] {
        let mut input = sample();
        input[field] = value;
        assert_eq!(
            receipt(&input.to_string()).unwrap().verdict(),
            MediaVerdict::Unclear
        );
    }
    let mut no_result = sample();
    no_result["errcode"] = json!(-1008);
    no_result.as_object_mut().unwrap().remove("result");
    no_result.as_object_mut().unwrap().remove("detail");
    assert_eq!(
        receipt(&no_result.to_string()).unwrap().verdict(),
        MediaVerdict::Unclear
    );
    for (field, value) in [
        ("errcode", json!(9)),
        ("suggest", json!("review")),
        ("label", json!(999)),
        ("prob", json!(101)),
    ] {
        let mut input = sample();
        input["detail"][0][field] = value;
        assert_eq!(
            receipt(&input.to_string()).unwrap().verdict(),
            MediaVerdict::Unclear
        );
    }
}

pub(crate) struct Loopback(TcpListener);

impl Loopback {
    pub(crate) async fn start() -> Self {
        Self(TcpListener::bind("127.0.0.1:0").await.unwrap())
    }

    pub(crate) fn addr(&self) -> std::net::SocketAddr {
        self.0.local_addr().unwrap()
    }

    pub(crate) async fn request(&self) -> (TcpStream, String, Value) {
        timeout(WAIT, async {
            let (mut stream, _) = self.0.accept().await.unwrap();
            let mut request = Vec::new();
            let (header_end, header, body_len) = loop {
                let mut buf = [0; 4096];
                let count = stream.read(&mut buf).await.unwrap();
                assert!(count > 0);
                request.extend_from_slice(&buf[..count]);
                assert!(request.len() <= 16 * 1024);
                if let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                    let header = String::from_utf8(request[..end].to_vec()).unwrap();
                    let body_len: usize = header
                        .lines()
                        .find_map(|line| {
                            let (field, value) = line.split_once(':')?;
                            field
                                .eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse().unwrap())
                        })
                        .unwrap();
                    break (end + 4, header, body_len);
                }
            };
            while request.len() < header_end + body_len {
                let mut buf = [0; 4096];
                let count = stream.read(&mut buf).await.unwrap();
                assert!(count > 0);
                request.extend_from_slice(&buf[..count]);
            }
            let body = serde_json::from_slice(&request[header_end..header_end + body_len]).unwrap();
            (stream, header, body)
        })
        .await
        .unwrap()
    }

    pub(crate) async fn quiet(&self) {
        assert!(
            timeout(Duration::from_millis(30), self.0.accept())
                .await
                .is_err()
        );
    }
}

pub(crate) async fn reply(mut stream: TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await.unwrap();
}

fn client(server: &Loopback) -> transport::MediaClient {
    transport::MediaClient::loopback(server.addr())
}

fn assert_request(headers: &str, expected_token: &str) {
    let first = headers.lines().next().unwrap();
    let ["POST", target, "HTTP/1.1"] = first.split_whitespace().collect::<Vec<_>>()[..] else {
        panic!("预期 HTTP/1.1 POST")
    };
    let url = reqwest::Url::parse(&format!("http://127.0.0.1{target}")).unwrap();
    assert_eq!(url.path(), "/wxa/media_check_async");
    assert_eq!(
        url.query_pairs().collect::<Vec<_>>(),
        [("access_token".into(), expected_token.into())]
    );
    assert!(
        headers
            .lines()
            .any(|line| line.eq_ignore_ascii_case("content-type: application/json"))
    );
}

#[tokio::test]
async fn fixed_request_accepts_only_exact_trace_not_a_verdict() {
    let server = Loopback::start().await;
    let client = client(&server);
    let url = review_url(id(1));
    for (scene, number) in [
        (MediaScene::Profile, 1),
        (MediaScene::Comment, 2),
        (MediaScene::Forum, 3),
    ] {
        let (outcome, ()) = tokio::join!(
            client.submit_with_feedback(
                TOKEN,
                OPEN_ID,
                scene,
                &url,
                Instant::now() + WAIT,
                || panic!("不应驱逐票据")
            ),
            async {
                let (stream, headers, body) = server.request().await;
                assert_request(&headers, TOKEN);
                assert_eq!(
                    body,
                    json!({"openid":OPEN_ID,"scene":number,"version":2,"media_type":2,"media_url":url.for_wechat_request()})
                );
                reply(
                    stream,
                    "200 OK",
                    &json!({"errcode":0,"errmsg":"fixture-upstream-diagnostic","trace_id":TRACE})
                        .to_string(),
                )
                .await;
            }
        );
        let Submission::Accepted(trace) = outcome else {
            panic!("未获得精确受理候选")
        };
        assert_eq!(trace.as_str(), TRACE);
        assert_eq!(&trace, receipt(SAMPLE).unwrap().key().1);
        assert!(!format!("{trace:?}").contains(TRACE));
    }
    server.quiet().await;
}

#[tokio::test]
async fn malformed_ambiguous_and_explicit_rejections_do_not_resend() {
    let server = Loopback::start().await;
    let client = client(&server);
    let url = review_url(id(1));
    for (status, body, expected) in [
        (
            "200 OK",
            r#"{"errcode":61010}"#,
            Submission::Rejected(Rejection::RecentVisit),
        ),
        (
            "200 OK",
            r#"{"errcode":43104}"#,
            Submission::Rejected(Rejection::Identity),
        ),
        (
            "200 OK",
            r#"{"errcode":44991}"#,
            Submission::Rejected(Rejection::Quota),
        ),
        (
            "200 OK",
            r#"{"errcode":40004}"#,
            Submission::Rejected(Rejection::MediaType),
        ),
        (
            "200 OK",
            r#"{"errcode":-1}"#,
            Submission::Unknown(Uncertainty::Upstream),
        ),
        (
            "200 OK",
            r#"{"errcode":999999}"#,
            Submission::Unknown(Uncertainty::Upstream),
        ),
        (
            "503 Service Unavailable",
            r#"{"errcode":40001}"#,
            Submission::Unknown(Uncertainty::HttpStatus),
        ),
        (
            "200 OK",
            r#"{"errcode":0}"#,
            Submission::Unknown(Uncertainty::Protocol),
        ),
        (
            "200 OK",
            r#"{"errcode":0,"trace_id":null}"#,
            Submission::Unknown(Uncertainty::Protocol),
        ),
        (
            "200 OK",
            r#"{"errcode":0,"trace_id":""}"#,
            Submission::Unknown(Uncertainty::Protocol),
        ),
        (
            "200 OK",
            r#"{"errcode":0,"trace_id":" case "}"#,
            Submission::Unknown(Uncertainty::Protocol),
        ),
        (
            "200 OK",
            r#"{"trace_id":"X"}"#,
            Submission::Unknown(Uncertainty::Protocol),
        ),
        (
            "200 OK",
            r#"{"errcode":40014,"trace_id":"X"}"#,
            Submission::Unknown(Uncertainty::Protocol),
        ),
        (
            "200 OK",
            r#"{"errcode":42001,"result":null}"#,
            Submission::Unknown(Uncertainty::Protocol),
        ),
        (
            "200 OK",
            r#"{"errcode":40001,"errcode":0,"trace_id":"X"}"#,
            Submission::Unknown(Uncertainty::Protocol),
        ),
        (
            "200 OK",
            r#"{"errcode":0,"trace_id":"X","trace_id":"Y"}"#,
            Submission::Unknown(Uncertainty::Protocol),
        ),
        (
            "200 OK",
            r#"[0,"X"]"#,
            Submission::Unknown(Uncertainty::Protocol),
        ),
        (
            "200 OK",
            r#"{"errcode":40001,"errmsg":"broken"#,
            Submission::Unknown(Uncertainty::Protocol),
        ),
    ] {
        let (result, ()) = tokio::join!(
            client.submit_with_feedback(
                TOKEN,
                OPEN_ID,
                MediaScene::Forum,
                &url,
                Instant::now() + WAIT,
                || panic!("没有明确拒绝当前票据")
            ),
            async {
                let (stream, headers, _) = server.request().await;
                assert_request(&headers, TOKEN);
                reply(stream, status, body).await;
            }
        );
        assert_eq!(result, expected);
    }
    server.quiet().await;
}

#[tokio::test]
async fn redirect_body_limits_disconnect_and_deadlines_fail_closed() {
    let server = Loopback::start().await;
    let client = client(&server);
    let url = review_url(id(1));
    let limit = 64 * 1024;
    for (wire, expected) in [
        (
            format!(
                "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{}/must-not-follow\r\nContent-Length: 0\r\n\r\n",
                server.addr()
            ),
            Uncertainty::HttpStatus,
        ),
        (
            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", limit + 1),
            Uncertainty::ResponseLimit,
        ),
        (
            format!(
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{limit:x}\r\n{}\r\n1\r\nx\r\n0\r\n\r\n",
                "x".repeat(limit)
            ),
            Uncertainty::ResponseLimit,
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Length: 99\r\n\r\n{\"errcode\":40001}".to_owned(),
            Uncertainty::Transport,
        ),
        (String::new(), Uncertainty::Transport),
    ] {
        let (result, ()) = tokio::join!(
            client.submit_with_feedback(
                TOKEN,
                OPEN_ID,
                MediaScene::Forum,
                &url,
                Instant::now() + WAIT,
                || panic!("没有明确拒绝当前票据")
            ),
            async {
                let (mut stream, headers, _) = server.request().await;
                assert_request(&headers, TOKEN);
                stream.write_all(wire.as_bytes()).await.unwrap();
            }
        );
        assert_eq!(result, Submission::Unknown(expected));
    }
    let (result, stream) = tokio::join!(
        client.submit_with_feedback(
            TOKEN,
            OPEN_ID,
            MediaScene::Forum,
            &url,
            Instant::now() + Duration::from_millis(150),
            || panic!("没有响应")
        ),
        async { server.request().await.0 }
    );
    assert_eq!(result, Submission::Unknown(Uncertainty::Deadline));
    drop(stream);
    assert_eq!(
        client
            .submit_with_feedback(
                TOKEN,
                OPEN_ID,
                MediaScene::Forum,
                &url,
                Instant::now(),
                || panic!("不应发送")
            )
            .await,
        Submission::NotSent(NotSent::Deadline)
    );
    server.quiet().await;
}

#[tokio::test]
async fn explicit_credential_rejection_only_retires_original_a1_lease() {
    let stable = Loopback::start().await;
    let media = Loopback::start().await;
    let client = client(&media);
    let (a, b) = (id(1), id(2));
    let tokens = AppAccessTokens::prepare(
        [(a, "m1-app-a"), (b, "m1-app-b")]
            .into_iter()
            .map(|(app, name)| {
                (
                    app,
                    WechatCredentials::new(name.into(), "fixture-secret".into()),
                )
            })
            .collect(),
        Some(stable.addr()),
        std::time::Duration::from_secs(5),
    )
    .unwrap();
    let mut leases = Vec::new();
    for (app, app_name, token) in [(a, "m1-app-a", TOKEN), (b, "m1-app-b", "fixture-token-b")] {
        let (lease, ()) = tokio::join!(tokens.get(app, Instant::now() + WAIT), async {
            let (stream, headers, body) = stable.request().await;
            assert!(headers.starts_with("POST /cgi-bin/stable_token HTTP/1.1\r\n"));
            assert_eq!(
                body,
                json!({"grant_type":"client_credential","appid":app_name,"secret":"fixture-secret","force_refresh":false})
            );
            reply(
                stream,
                "200 OK",
                &json!({"access_token":token,"expires_in":7200}).to_string(),
            )
            .await;
        });
        leases.push(lease.unwrap());
    }
    assert!(tokens.token_for_request(a, &leases[1]).is_err());
    assert!(tokens.token_for_request(b, &leases[0]).is_err());
    let token = tokens.token_for_request(a, &leases[0]).unwrap();
    let url = review_url(a);
    let (result, ()) = tokio::join!(
        client.submit_with_feedback(
            token,
            OPEN_ID,
            MediaScene::Forum,
            &url,
            Instant::now() + WAIT,
            || tokens.reject(a, &leases[0])
        ),
        async {
            let (stream, headers, _) = media.request().await;
            assert_request(&headers, TOKEN);
            reply(
                stream,
                "200 OK",
                r#"{"errcode":40001,"errmsg":"fixture-upstream-diagnostic"}"#,
            )
            .await;
        }
    );
    assert_eq!(result, Submission::Rejected(Rejection::Credential));
    assert!(tokens.token_for_request(a, &leases[0]).is_err());
    assert_eq!(
        tokens.token_for_request(b, &leases[1]).unwrap(),
        "fixture-token-b"
    );
    tokio::join!(stable.quiet(), media.quiet());
}
