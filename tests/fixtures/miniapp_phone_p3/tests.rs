use std::{
    io,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, UNIX_EPOCH},
};

use sea_orm::{DatabaseConnection, DbBackend, MockDatabase, prelude::Uuid};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tracing::instrument::WithSubscriber;

mod transport_cases;

use super::*;
use crate::{
    integrations::wechat::{WechatCredentials, access_token::AppAccessTokens},
    platform::{applications::AppId, auth::phone_fixture::app_and_actor},
    telemetry::build_subscriber,
};

const A: &str = "p3-fixture-app-a";
const B: &str = "p3-fixture-app-b";
const CODE: &str = "p3-single-use-component-code";
const NEW_CODE: &str = "p3-new-code-after-user-action";
const OPEN_A: &str = "p3-fixture-open-a";
const OPEN_B: &str = "p3-fixture-open-b";
const SECRET_A: &str = "p3-fixture-secret-a";
const SECRET_B: &str = "p3-fixture-secret-b";
const TOKEN_A: &str = "p3-fixture-token+a";
const TOKEN_B: &str = "p3-fixture-token+b";
const TOKEN_NEXT: &str = "p3-fixture-token-next";
const UPSTREAM: &str = "p3-sensitive-provider-only";
const NATIONAL: &str = "2025550107";
const NUMBER: &str = "+12025550107";
const NOW: u64 = 1_800_000_000;
const WAIT: Duration = Duration::from_millis(45);
/// 夹具只需一个不会在本地检查途中到期的预算；真实值来自请求总预算。
const WINDOW: Duration = Duration::from_secs(5);

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(NOW)
}
fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(1)
}

pub(crate) async fn listener() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").await.unwrap()
}

fn verifier(addr: SocketAddr) -> WechatPhone {
    WechatPhone {
        client: PhoneClient::loopback(addr),
        now,
    }
}

fn dedicated() -> DedicatedPhoneCode {
    DedicatedPhoneCode::parse(CODE.into()).unwrap()
}

fn identity(open_id: &str) -> DatabaseConnection {
    MockDatabase::new(DbBackend::Postgres)
        .append_query_results((0..2).map(|_| {
            [std::collections::BTreeMap::from([(
                "open_id",
                open_id.to_owned().into(),
            )])]
        }))
        .into_connection()
}

fn app(which: u128, tokens: Option<Arc<AppAccessTokens>>) -> (EnabledApp, Authenticated) {
    let (appid, secret) = if which == 1 {
        (A, SECRET_A)
    } else {
        (B, SECRET_B)
    };
    app_and_actor(
        AppId::new(Uuid::from_u128(which)).unwrap(),
        appid,
        secret,
        tokens,
    )
}

pub(crate) async fn read_request(
    listener: &TcpListener,
    path: &str,
) -> (TcpStream, reqwest::Url, Value) {
    let (mut stream, _) = timeout(Duration::from_secs(2), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let mut data = Vec::new();
    let mut buf = [0; 4096];
    let (head, len) = loop {
        let n = timeout(Duration::from_secs(1), stream.read(&mut buf))
            .await
            .unwrap()
            .unwrap();
        assert!(n > 0 && data.len() + n <= 8192);
        data.extend_from_slice(&buf[..n]);
        if let Some(i) = data.windows(4).position(|p| p == b"\r\n\r\n") {
            let headers = std::str::from_utf8(&data[..i]).unwrap();
            let len = headers
                .lines()
                .find_map(|line| {
                    let (name, val) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| val.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            break (i, len);
        }
    };
    let first = std::str::from_utf8(&data[..head])
        .unwrap()
        .lines()
        .next()
        .unwrap();
    let mut parts = first.split_whitespace();
    assert_eq!(parts.next(), Some("POST"));
    let url = reqwest::Url::parse(&format!("http://127.0.0.1{}", parts.next().unwrap())).unwrap();
    assert_eq!(url.path(), path);
    assert_eq!(parts.next(), Some("HTTP/1.1"));
    let start = head + 4;
    assert!(data.len() <= start + len && len <= 4096);
    let received = data.len();
    data.resize(start + len, 0);
    timeout(
        Duration::from_secs(1),
        stream.read_exact(&mut data[received..]),
    )
    .await
    .unwrap()
    .unwrap();
    (stream, url, serde_json::from_slice(&data[start..]).unwrap())
}

pub(crate) async fn response(mut stream: TcpStream, status: &str, headers: &str, bytes: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}\r\n",
        bytes.len()
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(bytes).await.unwrap();
}

async fn phone_request(listener: &TcpListener, token: &str, open_id: &str) -> TcpStream {
    phone_request_with_code(listener, token, open_id, CODE).await
}

async fn phone_request_with_code(
    listener: &TcpListener,
    token: &str,
    open_id: &str,
    code: &str,
) -> TcpStream {
    let (stream, url, body) = read_request(listener, "/wxa/business/getuserphonenumber").await;
    let pairs: Vec<_> = url.query_pairs().collect();
    assert!(pairs.len() == 1 && pairs[0].0 == "access_token" && pairs[0].1 == token);
    assert!(body == json!({"code": code, "openid": open_id}));
    stream
}

pub(crate) async fn stable_request(listener: &TcpListener, appid: &str, secret: &str, token: &str) {
    let (stream, url, body) = read_request(listener, "/cgi-bin/stable_token").await;
    assert!(url.query().is_none());
    assert!(
        body == json!({"grant_type":"client_credential", "appid":appid,"secret":secret,"force_refresh":false})
    );
    response(
        stream,
        "200 OK",
        "",
        json!({"access_token":token,"expires_in":7200})
            .to_string()
            .as_bytes(),
    )
    .await;
}

fn success(appid: &str, timestamp: u64) -> Value {
    json!({"errcode":0,"errmsg":UPSTREAM,"phone_info":{"phoneNumber":NUMBER,"purePhoneNumber":NATIONAL,"countryCode":"1","watermark":{"appid":appid,"timestamp":timestamp}}})
}

async fn at_most_once(listener: &TcpListener) {
    assert!(timeout(WAIT, listener.accept()).await.is_err());
}

pub(crate) fn with_tokens(addr: SocketAddr) -> Arc<AppAccessTokens> {
    Arc::new(
        AppAccessTokens::prepare(
            std::collections::HashMap::from([
                (
                    AppId::new(Uuid::from_u128(1)).unwrap(),
                    WechatCredentials::new(A.into(), SECRET_A.into()),
                ),
                (
                    AppId::new(Uuid::from_u128(2)).unwrap(),
                    WechatCredentials::new(B.into(), SECRET_B.into()),
                ),
            ]),
            Some(addr),
            WINDOW,
        )
        .unwrap(),
    )
}

#[test]
fn opaque_dedicated_code_is_bounded_and_redacted() {
    for invalid in [
        String::new(),
        " ".into(),
        "x\ny".into(),
        " x".into(),
        "x ".into(),
        "x\u{2003}y".into(),
        "中文".into(),
        "x\x7fy".into(),
        "z".repeat(257),
    ] {
        assert_eq!(
            DedicatedPhoneCode::parse(invalid).unwrap_err(),
            PhoneFailure::NotSent
        );
    }
    assert!(DedicatedPhoneCode::parse("x".repeat(256)).is_ok());
    assert!(DedicatedPhoneCode::parse("~".into()).is_ok());
    assert!(!format!("{:?}", dedicated()).contains(CODE));
}

#[tokio::test]
async fn two_apps_use_a1_identity_and_lease_and_reject_cross_app_watermarks() {
    let stable = listener().await;
    let wire = listener().await;
    let tokens = with_tokens(stable.local_addr().unwrap());
    let adapter = verifier(wire.local_addr().unwrap());
    let (a, actor_a) = app(1, Some(tokens.clone()));
    let (b, actor_b) = app(2, Some(tokens));
    let db = DatabaseConnection::default();
    assert_eq!(
        adapter
            .redeem(&db, &a, &actor_b, dedicated(), deadline())
            .await
            .unwrap_err(),
        PhoneFailure::NotSent
    );
    assert_eq!(
        adapter
            .redeem(&db, &a, &actor_a, dedicated(), deadline())
            .await
            .unwrap_err(),
        PhoneFailure::NotSent
    );
    assert_eq!(
        adapter
            .redeem(&db, &b, &actor_b, dedicated(), Instant::now())
            .await
            .unwrap_err(),
        PhoneFailure::NotSent
    );
    let (disabled, disabled_actor) = app(3, None);
    assert_eq!(
        adapter
            .redeem(&db, &disabled, &disabled_actor, dedicated(), deadline())
            .await
            .unwrap_err(),
        PhoneFailure::NotSent
    );
    tokio::join!(at_most_once(&wire), at_most_once(&stable));

    let upstream = async {
        stable_request(&stable, A, SECRET_A, TOKEN_A).await;
        response(
            phone_request(&wire, TOKEN_A, OPEN_A).await,
            "200 OK",
            "",
            success(A, NOW - 300).to_string().as_bytes(),
        )
        .await;
        stable_request(&stable, B, SECRET_B, TOKEN_B).await;
        response(
            phone_request(&wire, TOKEN_B, OPEN_B).await,
            "200 OK",
            "",
            success(B, NOW + 30).to_string().as_bytes(),
        )
        .await;
        response(
            phone_request(&wire, TOKEN_A, OPEN_A).await,
            "200 OK",
            "",
            success(B, NOW).to_string().as_bytes(),
        )
        .await;
        tokio::join!(at_most_once(&wire), at_most_once(&stable));
    };
    let app_side = async {
        for (app, actor, open, ts) in [
            (&a, &actor_a, OPEN_A, NOW - 300),
            (&b, &actor_b, OPEN_B, NOW + 30),
        ] {
            let db = identity(open);
            let result = adapter
                .redeem(&db, app, actor, dedicated(), deadline())
                .await
                .unwrap();
            let transactions = db.into_transaction_log();
            assert_eq!(transactions.len(), 2);
            assert_eq!(transactions[0], transactions[1]);
            let statements = transactions[0].statements();
            assert_eq!(statements.len(), 1);
            assert!(statements[0].sql.starts_with("SELECT identity.open_id"));
            assert!(statements[0].values.as_ref().is_some_and(|values| values.0
                == vec![
                    app.id().as_uuid().into(),
                    actor.user_id().into(),
                    vec![3_u8; 32].into(),
                ]));
            assert!(result.number_for_binding() == NUMBER);
            assert_eq!(result.watermark_at(), UNIX_EPOCH + Duration::from_secs(ts));
            assert!(!format!("{result:?}").contains(NATIONAL));
        }
        assert_eq!(
            adapter
                .redeem(&identity(OPEN_A), &a, &actor_a, dedicated(), deadline())
                .await
                .unwrap_err(),
            PhoneFailure::Rejected(PhoneRejection::Watermark)
        );
    };
    tokio::join!(upstream, app_side);
}

async fn transport_attempt(wire: &TcpListener, budget: Duration) -> Result<Reply, PhoneFailure> {
    PhoneClient::loopback(wire.local_addr().unwrap())
        .exchange(
            TOKEN_A,
            OPEN_A,
            dedicated(),
            transport::WatermarkCheck {
                app_id: A,
                started_at: now(),
                now,
            },
            Instant::now() + budget,
        )
        .await
}

#[tokio::test]
async fn rejects_outside_inclusive_utc_limits_and_inexact_app_id() {
    let wire = listener().await;
    let mut before_epoch = success(A, NOW);
    before_epoch["phone_info"]["watermark"]["timestamp"] = json!(-1);
    for body in [
        success(A, NOW - 301),
        success(A, NOW + 31),
        success("p3-fixture-app-A", NOW),
        success(A, u64::MAX),
        before_epoch,
    ] {
        let upstream = async {
            response(
                phone_request(&wire, TOKEN_A, OPEN_A).await,
                "200 OK",
                "",
                body.to_string().as_bytes(),
            )
            .await;
            at_most_once(&wire).await;
        };
        let (_, result) = tokio::join!(upstream, transport_attempt(&wire, Duration::from_secs(1)));
        assert!(matches!(
            result,
            Err(PhoneFailure::Rejected(PhoneRejection::Watermark))
        ));
    }
}

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);
impl io::Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        io::Write::write(&mut *self.0.lock().unwrap(), bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn only_documented_credential_rejection_rotates_used_lease_and_nothing_replays() {
    let stable = listener().await;
    let wire = listener().await;
    let tokens = with_tokens(stable.local_addr().unwrap());
    let mut config = loco_rs::environment::Environment::Test.load().unwrap();
    config.logger.enable = true;
    config.logger.override_filter = Some("trace".into());
    let logs = LogBuffer::default();
    let writer = logs.clone();
    let (dispatch, _) = build_subscriber(&config, move || writer.clone()).unwrap();
    let adapter = verifier(wire.local_addr().unwrap());
    let (a, actor_a) = app(1, Some(tokens.clone()));
    let (b, actor_b) = app(2, Some(tokens));
    let cases = [
        (
            "200 OK",
            json!({"errcode":40029, "errmsg":UPSTREAM}),
            PhoneFailure::Rejected(PhoneRejection::CodeOrBinding),
        ),
        (
            "200 OK",
            json!({"errcode":40013}),
            PhoneFailure::Rejected(PhoneRejection::CodeOrBinding),
        ),
        (
            "200 OK",
            json!({"errcode":40003}),
            PhoneFailure::Rejected(PhoneRejection::CodeOrBinding),
        ),
        ("200 OK", json!({"errcode":45011}), PhoneFailure::Unknown),
        ("200 OK", json!({"errcode":-1}), PhoneFailure::Unknown),
        ("200 OK", json!({"errcode":41001}), PhoneFailure::Unknown),
        ("200 OK", json!({"errcode":923432}), PhoneFailure::Unknown),
        (
            "401 Unauthorized",
            json!({"errcode":40014}),
            PhoneFailure::Unknown,
        ),
        (
            "200 OK",
            json!({"errcode":40014,"phone_info":null}),
            PhoneFailure::Unknown,
        ),
        (
            "200 OK",
            json!({"errcode":40001,"phone_info":success(A,NOW)["phone_info"]}),
            PhoneFailure::Unknown,
        ),
        (
            "200 OK",
            json!({"errcode":42001, "errmsg":UPSTREAM}),
            PhoneFailure::Rejected(PhoneRejection::Credential),
        ),
    ];
    let upstream = async {
        stable_request(&stable, B, SECRET_B, TOKEN_B).await;
        response(
            phone_request(&wire, TOKEN_B, OPEN_B).await,
            "200 OK",
            "",
            success(B, NOW).to_string().as_bytes(),
        )
        .await;
        stable_request(&stable, A, SECRET_A, TOKEN_A).await;
        for (status, body, _) in &cases {
            response(
                phone_request(&wire, TOKEN_A, OPEN_A).await,
                status,
                "",
                body.to_string().as_bytes(),
            )
            .await;
        }
        tokio::join!(at_most_once(&wire), at_most_once(&stable));
        response(
            phone_request(&wire, TOKEN_B, OPEN_B).await,
            "200 OK",
            "",
            success(B, NOW).to_string().as_bytes(),
        )
        .await;
        stable_request(&stable, A, SECRET_A, TOKEN_NEXT).await;
        response(
            phone_request_with_code(&wire, TOKEN_NEXT, OPEN_A, NEW_CODE).await,
            "200 OK",
            "",
            success(A, NOW).to_string().as_bytes(),
        )
        .await;
        tokio::join!(at_most_once(&wire), at_most_once(&stable));
    };
    let client = async {
        assert!(
            adapter
                .redeem(&identity(OPEN_B), &b, &actor_b, dedicated(), deadline())
                .await
                .is_ok()
        );
        let original = a.access_token(deadline()).await.unwrap();
        for (_, _, expect) in &cases {
            assert_eq!(
                adapter
                    .redeem(&identity(OPEN_A), &a, &actor_a, dedicated(), deadline())
                    .await
                    .unwrap_err(),
                *expect
            );
            if *expect != PhoneFailure::Rejected(PhoneRejection::Credential) {
                assert!(a.token_for_request(&original).is_ok());
            }
        }
        assert!(a.token_for_request(&original).is_err());
        tokio::time::sleep(WAIT * 2).await;
        assert!(
            adapter
                .redeem(&identity(OPEN_B), &b, &actor_b, dedicated(), deadline())
                .await
                .is_ok()
        );
        assert!(
            adapter
                .redeem(
                    &identity(OPEN_A),
                    &a,
                    &actor_a,
                    DedicatedPhoneCode::parse(NEW_CODE.into()).unwrap(),
                    deadline()
                )
                .await
                .is_ok()
        );
        tracing::info!("p3_fixture_log_capture");
    };
    async {
        tokio::join!(upstream, client);
    }
    .with_subscriber(dispatch)
    .await;
    let captured = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
    assert!(captured.contains("p3_fixture_log_capture"));
    for sensitive in [
        CODE, NEW_CODE, OPEN_A, OPEN_B, SECRET_A, SECRET_B, TOKEN_A, TOKEN_B, TOKEN_NEXT, NATIONAL,
        UPSTREAM,
    ] {
        assert!(!captured.contains(sensitive));
    }
}
