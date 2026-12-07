mod common;

#[path = "fixtures/wechat_foundation_a2/app.rs"]
mod fixture;
#[path = "fixtures/wechat_foundation_a2/vectors.rs"]
mod vectors;

use std::time::Duration;

use aws_lc_rs::{
    cipher::{AES_256, EncryptingKey, EncryptionContext, UnboundCipherKey},
    digest::{Context, SHA1_FOR_LEGACY_USE_ONLY},
    iv::FixedLength,
};
use axum::{
    Router,
    body::{self, Body},
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use fixture::{DISABLED, Isolation, MAIN, OTHER, statement};
use miniapp_hub::integrations::wechat::callback::{CallbackHandlers, MAX_BODY_BYTES};
use sea_orm::{ConnectionTrait, TransactionTrait};
use serde_json::json;
use vectors::{OFFICIAL_APP, OFFICIAL_ENCRYPT, OFFICIAL_GET, OFFICIAL_POST};

fn uri(app: &str, query: &str) -> String {
    format!("/webhooks/wechat/apps/{app}?{query}")
}

fn official_body() -> Vec<u8> {
    serde_json::to_vec(&json!({"ToUserName":"gh_97417a04a28d", "Encrypt":OFFICIAL_ENCRYPT}))
        .unwrap()
}

async fn issue(router: Router, request: Request<Body>) -> Response {
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let (parts, body) = request.into_parts();
    let response = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .request(parts.method, format!("http://{address}{}", parts.uri))
        .headers(parts.headers)
        .body(
            axum::body::to_bytes(body, MAX_BODY_BYTES + 1)
                .await
                .unwrap(),
        )
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .unwrap();
    let mut result = Response::builder().status(response.status());
    *result.headers_mut().unwrap() = response.headers().clone();
    let response = result
        .body(Body::from(response.bytes().await.unwrap()))
        .unwrap();
    server.abort();
    response
}

async fn send(router: &Router, app: &str, query: &str, payload: Vec<u8>) -> Response {
    issue(
        router.clone(),
        Request::post(uri(app, query))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(payload))
            .unwrap(),
    )
    .await
}

async fn assert_wire(resp: Response, status: u16, bytes: &[u8]) {
    assert_eq!(resp.status().as_u16(), status);
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
    assert!(!resp.headers()["x-request-id"].is_empty());
    assert!(resp.headers().get(header::WWW_AUTHENTICATE).is_none());
    if status == 200 {
        assert_eq!(resp.headers()[header::CONTENT_TYPE], "text/plain");
    } else {
        assert!(resp.headers().get(header::CONTENT_TYPE).is_none());
    }
    assert_eq!(
        &body::to_bytes(resp.into_body(), 1024).await.unwrap()[..],
        bytes
    );
}

async fn chunked_request(router: Router, terminate: bool) {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let headers = format!(
        "POST {} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n",
        uri(MAIN, OFFICIAL_POST),
        MAX_BODY_BYTES
    );
    stream.write_all(headers.as_bytes()).await.unwrap();
    if terminate {
        stream.write_all(&vec![b' '; MAX_BODY_BYTES]).await.unwrap();
        stream.write_all(b"\r\n1\r\n \r\n0\r\n\r\n").await.unwrap();
    }
    let mut raw = Vec::new();
    tokio::time::timeout(Duration::from_secs(8), stream.read_to_end(&mut raw))
        .await
        .unwrap()
        .unwrap();
    server.abort();
    let raw = String::from_utf8(raw).unwrap();
    let (headers, body) = raw.split_once("\r\n\r\n").unwrap();
    if terminate {
        assert!(headers.starts_with("HTTP/1.1 413 "));
        assert!(headers.contains("\r\ncache-control: no-store"));
    } else {
        assert!(headers.starts_with("HTTP/1.1 408 "));
    }
    assert!(headers.contains("\r\nx-request-id: "));
    assert!(body.is_empty());
}

fn encrypt(message: &[u8], app_id: &str, key: [u8; 32], token: &str) -> (String, Vec<u8>) {
    let mut data = b"0123456789012345".to_vec();
    data.extend_from_slice(&u32::try_from(message.len()).unwrap().to_be_bytes());
    data.extend_from_slice(message);
    data.extend_from_slice(app_id.as_bytes());
    let pad = 32 - data.len() % 32;
    data.resize(data.len() + pad, pad as u8);
    let cipher = EncryptingKey::cbc(UnboundCipherKey::new(&AES_256, &key).unwrap()).unwrap();
    let iv: [u8; 16] = key[..16].try_into().unwrap();
    cipher
        .less_safe_encrypt(&mut data, EncryptionContext::Iv128(FixedLength::from(iv)))
        .unwrap();
    let encrypt = STANDARD.encode(data);
    let mut values = ["1714112445", "415670741", token, &encrypt];
    values.sort_unstable();
    let mut context = Context::new(&SHA1_FOR_LEGACY_USE_ONLY);
    for value in values {
        context.update(value.as_bytes());
    }
    let signature = context
        .finish()
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let query = format!("msg_signature={signature}&timestamp=1714112445&nonce=415670741");
    (
        query,
        serde_json::to_vec(&json!({"Encrypt":encrypt})).unwrap(),
    )
}

fn event(event: &str, text: &str) -> Vec<u8> {
    serde_json::to_vec(
        &json!({"ToUserName":"gh_fixture","MsgType":"event","Event":event,"debug_str":text}),
    )
    .unwrap()
}

async fn counts(db: &impl ConnectionTrait) -> (i64, i64, i64) {
    let row = db.query_one_raw(statement("SELECT (SELECT count(*) FROM callback_receipts) AS receipts, (SELECT count(*) FROM callback_advances) AS advances, (SELECT count(*) FROM callback_conflicts) AS conflicts", [])).await.unwrap().unwrap();
    (
        row.try_get("", "receipts").unwrap(),
        row.try_get("", "advances").unwrap(),
        row.try_get("", "conflicts").unwrap(),
    )
}

#[tokio::test]
async fn official_handshake_no_writes_and_disabled_routes_stay_registered() {
    common::db::Scope::run(async |scope| {
        let fixture = Isolation::open(scope).await.unwrap();
        let default = fixture.router(None, None).await.unwrap();
        let active = fixture
            .router(Some(fixture::settings()), Some(fixture.handlers().unwrap()))
            .await
            .unwrap();
        for (router, app, expected) in [
            (&default, MAIN, 404),
            (&active, DISABLED, 404),
            (&active, "unregistered", 404),
            (&active, OTHER, 403),
            (&active, MAIN, 200),
        ] {
            let resp = issue(
                router.clone(),
                Request::get(uri(app, OFFICIAL_GET))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_wire(
                resp,
                expected,
                if expected == 200 {
                    b"4375120948345356249"
                } else {
                    b""
                },
            )
            .await;
        }
        assert_wire(
            send(&default, MAIN, OFFICIAL_POST, official_body()).await,
            404,
            b"",
        )
        .await;
        assert_wire(
            send(&active, DISABLED, OFFICIAL_POST, official_body()).await,
            404,
            b"",
        )
        .await;
        assert_eq!(counts(&fixture.db).await, (0, 0, 0));
        for invalid_method in [Method::HEAD, Method::PUT] {
            let resp = issue(
                active.clone(),
                Request::builder()
                    .method(invalid_method)
                    .uri(uri(MAIN, OFFICIAL_GET))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
            assert_eq!(resp.status(), StatusCode::METHOD_NOT_ALLOWED);
        }
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn rejects_bad_wire_before_dispatch_and_does_not_ack_unknown_customer_service() {
    common::db::Scope::run(async |scope| {
        let fixture = Isolation::open(scope).await.unwrap();
        let router = fixture
            .router(Some(fixture::settings()), Some(fixture.handlers().unwrap()))
            .await
            .unwrap();
        let bad_signature = OFFICIAL_POST.replace("046e", "146e");
        assert_wire(
            send(&router, MAIN, &bad_signature, official_body()).await,
            403,
            b"",
        )
        .await;
        assert_wire(
            send(&router, OTHER, OFFICIAL_POST, official_body()).await,
            403,
            b"",
        )
        .await;
        let (cross, payload) = encrypt(
            &event("debug_demo", "cross"),
            "wxA2FixtureOther",
            [0; 32],
            "AAAAA",
        );
        assert_wire(send(&router, MAIN, &cross, payload).await, 403, b"").await;
        assert_wire(
            send(
                &router,
                MAIN,
                &format!("{OFFICIAL_POST}&nonce=1"),
                official_body(),
            )
            .await,
            400,
            b"",
        )
        .await;
        for (body, kind, encoding) in [
            (official_body(), "application/json", "gzip"),
            (official_body(), "application/xml", "identity"),
            (b"<xml/>".to_vec(), "application/json", "identity"),
            (event("debug_demo", "plain"), "application/json", "identity"),
        ] {
            let resp = issue(
                router.clone(),
                Request::post(uri(MAIN, OFFICIAL_POST))
                    .header(header::CONTENT_TYPE, kind)
                    .header(header::CONTENT_ENCODING, encoding)
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await;
            assert_wire(resp, 400, b"").await;
        }
        let resp = issue(
            router.clone(),
            Request::post(uri(MAIN, OFFICIAL_POST))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::CONTENT_LENGTH, MAX_BODY_BYTES + 1)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_wire(resp, 413, b"").await;
        chunked_request(router.clone(), true).await;
        let resp = issue(
            router.clone(),
            Request::get(uri(MAIN, &"q".repeat(4097)))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_wire(resp, 413, b"").await;
        let customer =
            br#"{"ToUserName":"gh_fixture","MsgType":"text","Content":"unknown customer flow"}"#;
        let (query, payload) = encrypt(customer, OFFICIAL_APP, [0; 32], "AAAAA");
        // 文本消费者已登记，`parse_text` 会判这条缺 FromUserName/MsgId/CreateTime 的
        // 伪客服文本为 Malformed → 400（微信侧不视为协议确认）；只有未登记的事件类别
        // 才落到 `DispatchOutcome::Unknown` → 503，不确认收件。
        assert_wire(send(&router, MAIN, &query, payload).await, 400, b"").await;
        for kind in ["synthetic_ignore", "synthetic_other"] {
            let message = event(kind, "按应用和事件类别分流");
            let (query, payload) = encrypt(
                &message,
                "wxA2FixtureOther",
                [0x11; 32],
                "FixtureTokenOther",
            );
            assert_wire(send(&router, OTHER, &query, payload).await, 503, b"").await;
            assert_eq!(counts(&fixture.db).await, (0, 0, 0));
            let (query, payload) = encrypt(&message, OFFICIAL_APP, [0; 32], "AAAAA");
            assert_wire(send(&router, MAIN, &query, payload).await, 200, b"success").await;
            if kind == "synthetic_ignore" {
                assert_eq!(counts(&fixture.db).await, (0, 0, 0));
            }
        }
        chunked_request(router.clone(), false).await;
        assert_eq!(counts(&fixture.db).await, (1, 1, 0));
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn concurrent_retry_waits_for_commit_and_preserves_app_scoped_conflicts() {
    common::db::Scope::run(async |scope| {
        let fixture = Isolation::open(scope).await.unwrap();
    let router = fixture
        .router(Some(fixture::settings()), Some(fixture.handlers().unwrap()))
        .await
        .unwrap();
    let lock = fixture.db.begin().await.unwrap();
    lock.execute_unprepared("LOCK TABLE callback_advances IN ACCESS EXCLUSIVE MODE")
        .await
        .unwrap();
    let first = router.clone();
    let second = router.clone();
    let mut first =
        tokio::spawn(async move { send(&first, MAIN, OFFICIAL_POST, official_body()).await });
    let mut second =
        tokio::spawn(async move { send(&second, MAIN, OFFICIAL_POST, official_body()).await });
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let row = fixture.db.query_one_raw(statement("SELECT EXISTS (SELECT 1 FROM pg_locks WHERE relation = 'callback_advances'::regclass AND NOT granted) AS waiting", [])).await.unwrap().unwrap();
            if row.try_get::<bool>("", "waiting").unwrap() { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.unwrap();
    for task in [&mut first, &mut second] {
        assert!(
            tokio::time::timeout(Duration::from_millis(50), task)
                .await
                .is_err()
        );
    }
    let visible = fixture
        .db
        .query_one_raw(statement("SELECT count(*) AS n FROM callback_receipts", []))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(visible.try_get::<i64>("", "n").unwrap(), 0);
    lock.commit().await.unwrap();
    assert_wire(first.await.unwrap(), 200, b"success").await;
    assert_wire(second.await.unwrap(), 200, b"success").await;
    assert_eq!(counts(&fixture.db).await, (1, 1, 0));
    let (query, payload) = encrypt(
        &event("debug_demo", "changed"),
        OFFICIAL_APP,
        [0; 32],
        "AAAAA",
    );
    for _ in 0..2 {
        assert_wire(
            send(&router, MAIN, &query, payload.clone()).await,
            400,
            b"",
        )
        .await;
    }
    assert_eq!(counts(&fixture.db).await, (1, 1, 1));
    let (query, payload) = encrypt(
        vectors::OFFICIAL_MESSAGE,
        "wxA2FixtureOther",
        [0x11; 32],
        "FixtureTokenOther",
    );
    assert_wire(send(&router, OTHER, &query, payload).await, 200, b"success").await;
    assert_eq!(counts(&fixture.db).await, (2, 2, 1));
    let row = fixture
        .db
        .query_one_raw(statement(
            "SELECT encode(fingerprint, 'hex') AS digest FROM callback_receipts WHERE app = $1",
            [fixture::app_id().as_uuid().into()],
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        row.try_get::<String>("", "digest").unwrap(),
        "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
    );
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn commit_failure_does_not_ack_and_retry_can_commit() {
    common::db::Scope::run(async |scope| {
        let fixture = Isolation::open(scope).await.unwrap();
    let router = fixture
        .router(Some(fixture::settings()), Some(fixture.handlers().unwrap()))
        .await
        .unwrap();
    fixture.db.execute_unprepared("CREATE TRIGGER inject_commit_failure AFTER INSERT ON callback_advances FOR EACH ROW EXECUTE FUNCTION fail_callback_commit()").await.unwrap();
    assert_wire(
        send(&router, MAIN, OFFICIAL_POST, official_body()).await,
        503,
        b"",
    )
    .await;
    assert_eq!(counts(&fixture.db).await, (0, 0, 0));
    fixture
        .db
        .execute_unprepared("DROP TRIGGER inject_commit_failure ON callback_advances")
        .await
        .unwrap();
    assert_wire(
        send(&router, MAIN, OFFICIAL_POST, official_body()).await,
        200,
        b"success",
    )
    .await;
    assert_eq!(counts(&fixture.db).await, (1, 1, 0));
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn access_logs_only_public_route_and_never_callback_material() {
    #[derive(Clone, Default)]
    struct Log(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Log {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let log = Log::default();
    let writer = log.clone();
    tracing::subscriber::set_global_default(
        tracing_subscriber::fmt()
            .json()
            .with_writer(move || writer.clone())
            .finish(),
    )
    .unwrap();
    common::db::Scope::run(async |scope| {
        let fixture = Isolation::open(scope).await.unwrap();
        let router = fixture
            .router(Some(fixture::settings()), Some(fixture.handlers().unwrap()))
            .await
            .unwrap();
        let (query, payload) = encrypt(
            &event("debug_demo", "SensitiveA2Plaintext"),
            OFFICIAL_APP,
            [0; 32],
            "AAAAA",
        );
        let query = format!("{query}&openid=SensitiveA2Query");
        let envelope: serde_json::Value = serde_json::from_slice(&payload).unwrap();
        assert_wire(send(&router, MAIN, &query, payload).await, 200, b"success").await;
        let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        assert!(log.contains("http_request_completed"));
        assert!(log.contains("/webhooks/wechat/apps/{app}"));
        for secret in [
            "SensitiveA2Query",
            "SensitiveA2Plaintext",
            "msg_signature=",
            envelope["Encrypt"].as_str().unwrap(),
            vectors::OFFICIAL_KEY,
        ] {
            assert!(!log.contains(secret), "回调日志含敏感内容");
        }
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn enabled_bad_settings_fail_closed() {
    common::db::Scope::run(async |scope| {
        let fixture = Isolation::open(scope).await.unwrap();
        let good = fixture::settings();
        // 仍然真实的 fail-closed：回调应用引用的 EncodingAESKey 读不到就不启动。
        let mut missing_key = good.clone();
        missing_key["platform"]["apps"][0]["wechat"]["callback"]["encoding_aes_key_env"] =
            json!("A2_KEY_MISSING");
        assert!(fixture.router(Some(missing_key), None).await.is_err());
        // 客服域默认启用，启动时自动登记文本消费者：「没显式给消费者」不再是坏设置。
        // 只留第一个应用，末段的 key 改名仍发生在该应用首次登记之前。
        let mut program_consumers_only = good.clone();
        program_consumers_only["platform"]["apps"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
        assert!(
            fixture
                .router(Some(program_consumers_only), None)
                .await
                .is_ok()
        );
        let cases = [
            (1, "/key", json!(MAIN)),
            (1, "/enabled", json!(false)),
            (1, "/wechat/callback/token_env", json!("A2_TOKEN_MAIN")),
            (
                1,
                "/wechat/callback/encoding_aes_key_env",
                json!("A2_KEY_MAIN"),
            ),
            (
                1,
                "/wechat/callback/encoding_aes_key_env",
                json!("A2_KEY_MISSING"),
            ),
        ];
        for (index, field, value) in cases {
            let mut invalid = good.clone();
            *invalid["platform"]["apps"][index]
                .pointer_mut(field)
                .unwrap() = value;
            assert!(
                fixture
                    .router(Some(invalid), Some(fixture.handlers().unwrap()))
                    .await
                    .is_err(),
                "{field}"
            );
        }
        let mut orphan = fixture.handlers().unwrap();
        orphan
            .ignore(
                miniapp_hub::platform::applications::AppId::new(sea_orm::prelude::Uuid::from_u128(
                    3,
                ))
                .unwrap(),
                "event",
                Some("synthetic_ignore"),
            )
            .unwrap();
        assert!(
            fixture
                .router(Some(good.clone()), Some(orphan))
                .await
                .is_err()
        );
        let mut ignore_only = CallbackHandlers::default();
        ignore_only
            .ignore(fixture::app_id(), "event", Some("debug_demo"))
            .unwrap();
        let mut single = good.clone();
        single["platform"]["apps"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
        // 只剩显式 Ignore 的处理器时，程序消费者必须补位；这里把客服域关掉，
        // 让「已启用的回调应用没有任何消费者」仍然成立，继续守住拒启分支。
        single["platform"]["apps"][0]["platform"]["customer_service"]["enabled"] = json!(false);
        assert!(
            fixture
                .router(Some(single), Some(ignore_only))
                .await
                .is_err()
        );
        let mut conflicting = fixture.handlers().unwrap();
        assert!(
            conflicting
                .ignore(fixture::app_id(), "event", Some("debug_demo"))
                .is_err()
        );
        assert!(
            fixture
                .router(Some(good.clone()), Some(conflicting))
                .await
                .is_err()
        );
        let mut key_renamed = good;
        key_renamed["platform"]["apps"][1]["key"] = json!("a2-renamed-before-start");
        assert!(
            fixture
                .router(Some(key_renamed), Some(fixture.handlers().unwrap()))
                .await
                .is_ok()
        );
        Ok(())
    })
    .await
    .unwrap();
}
