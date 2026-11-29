use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};

use async_trait::async_trait;
use axum::{body::Bytes, http::StatusCode};
use loco_rs::{
    TestServer,
    app::{AppContext, Hooks},
    boot::{self, StartMode},
    environment::Environment,
};
use miniapp_hub::platform::runtime::ControlledDependencies;
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    platform::auth::Dependencies,
};
use sea_orm::{ConnectionTrait, EntityTrait, PaginatorTrait};
use serde_json::{Value, json};
use serial_test::serial;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Semaphore;

use miniapp_hub::models::_entities::{miniapp_identities, miniapp_sessions};

struct Secrets;
impl SecretReader for Secrets {
    fn read(&self, name: &str) -> Result<String, SecretReadError> {
        match name {
            "WX_A" => Ok("alpha".into()),
            "WX_B" => Ok("beta".into()),
            "BLANK" => Ok("  ".into()),
            _ => Err(SecretReadError),
        }
    }
}

struct Fake {
    calls: Mutex<Vec<(String, String, String)>>,
    clock: Arc<AtomicU64>,
    entered: Semaphore,
    release: Semaphore,
}

impl Fake {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::default(),
            clock: Arc::new(AtomicU64::new(58_999)),
            entered: Semaphore::new(0),
            release: Semaphore::new(0),
        })
    }
}

#[async_trait]
impl CodeSessionExchange for Fake {
    async fn exchange(
        &self,
        credentials: &WechatCredentials,
        code: &str,
    ) -> Result<CodeSession, ExchangeError> {
        self.calls.lock().unwrap().push((
            credentials.app_id().into(),
            credentials.secret().into(),
            code.into(),
        ));
        match code {
            "invalid" => Err(ExchangeError::InvalidCode),
            "blocked" => Err(ExchangeError::Blocked),
            "throttled" => Err(ExchangeError::Throttled),
            "busy" => Err(ExchangeError::Busy),
            "timeout" => Err(ExchangeError::Timeout),
            "transport" => Err(ExchangeError::Transport),
            "malformed" => Err(ExchangeError::Malformed),
            "unexpected" => Err(ExchangeError::UnexpectedUpstream),
            "hold" => {
                self.entered.add_permits(1);
                self.release.acquire().await.unwrap().forget();
                Err(ExchangeError::Busy)
            }
            "other" => CodeSession::new("other-open-id".into()),
            _ => CodeSession::new("shared-open-id".into()),
        }
    }
}

fn settings() -> Value {
    json!({"platform": {"apps": [
        {"key":"a", "id":"00000000-0000-0000-0000-000000000001", "wechat":{"app_id":"wxA","secret_env":"WX_A"}, "enabled":true},
        {"key":"b", "id":"00000000-0000-0000-0000-000000000002", "wechat":{"app_id":"wxB","secret_env":"WX_B"}, "enabled":true},
        {"key":"off", "id":"00000000-0000-0000-0000-000000000003", "wechat":{"app_id":"wxOff","secret_env":"MISSING"}, "enabled":false}
    ]}})
}

async fn start(
    scope: &crate::common::db::Scope,
    settings: Value,
    fake: Arc<Fake>,
) -> loco_rs::Result<boot::BootResult> {
    let mut config = App::load_config(&Environment::Test).await?;
    config.settings = Some(settings);
    let ctx = crate::common::db::context::<App>(config, scope.db().clone()).await?;
    let clock = fake.clock.clone();
    ControlledDependencies::new(Dependencies {
        secrets: Arc::new(Secrets),
        exchange: fake,
        unix_millis: Arc::new(move || clock.load(Ordering::Relaxed)),
    })
    .stage(&ctx)?;
    boot::run_app::<App>(&StartMode::ServerOnly, ctx).await
}

fn server(boot: boot::BootResult) -> (TestServer, AppContext) {
    (
        TestServer::builder()
            .mock_transport()
            .build(boot.router.unwrap())
            .unwrap(),
        boot.app_context,
    )
}

fn login_path(app: &str) -> String {
    format!("/api/v1/apps/{app}/sessions")
}
fn me_path(app: &str) -> String {
    format!("/api/v1/apps/{app}/me")
}
fn revoke_path(app: &str) -> String {
    format!("/api/v1/apps/{app}/sessions/current")
}

fn assert_error<S: AsRef<str>>(
    status: StatusCode,
    headers: &axum::http::HeaderMap,
    body: Value,
    expected: u16,
    code: S,
) {
    assert_eq!(status.as_u16(), expected, "{body}");
    assert_eq!(headers["cache-control"], "no-store");
    assert!(!headers["x-request-id"].is_empty());
    assert_eq!(
        headers.get("www-authenticate").map(|v| v.to_str().unwrap()),
        (expected == 401).then_some("Bearer")
    );
    assert_eq!(body.as_object().unwrap().len(), 3);
    assert_eq!(body["code"], code.as_ref());
    assert!(body["details"].is_null());
    assert!(body["message"].is_string());
}

macro_rules! api_error {
    ($response:expr, $status:expr, $code:expr) => {{
        let response = $response;
        assert_eq!(
            response.status_code().as_u16(),
            $status,
            "{}",
            response.text()
        );
        assert_error(
            response.status_code(),
            response.headers(),
            response.json(),
            $status,
            $code,
        );
        response
    }};
}

async fn login(server: &TestServer, app: &str, code: &str) -> Value {
    let response = server
        .post(&login_path(app))
        .json(&json!({"code": code}))
        .await;
    response.assert_status(StatusCode::CREATED);
    assert_eq!(response.header("cache-control"), "no-store");
    assert!(!response.header("x-request-id").is_empty());
    assert!(!response.headers().contains_key("www-authenticate"));
    let value: Value = response.json();
    let token = value["token"].as_str().unwrap();
    assert_eq!(token.len(), 43);
    use base64::Engine;
    assert_eq!(
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(token)
            .unwrap()
            .len(),
        32
    );
    assert_eq!(value["token_type"], "Bearer");
    assert_eq!(value.as_object().unwrap().len(), 4);
    assert_eq!(value["user"].as_object().unwrap().len(), 1);
    assert!(value["expires_at"].as_str().unwrap().ends_with("+00:00"));
    value
}

fn auth(value: &Value) -> String {
    format!("bEaReR {}", value["token"].as_str().unwrap())
}

#[tokio::test]
#[serial]
async fn startup_validation_and_disabled_restart_use_real_loco_lifecycle() {
    crate::common::db::Scope::run(async |scope| {
        let fake = Fake::new();
        let valid = settings();
        let mut production_boot = App::load_config(&Environment::Test).await.unwrap();
        production_boot.settings = Some({
            let mut enabled = settings();
            enabled["platform"]["code_exchange_timeout_ms"] = json!(0);
            enabled
        });
        let ctx = crate::common::db::context::<App>(production_boot, scope.db().clone())
            .await
            .unwrap();
        let error = boot::run_app::<App>(&StartMode::ServerOnly, ctx)
            .await
            .err()
            .expect("Loco 路由启动必须校验预算");
        assert!(error.to_string().contains("请求总预算"));
        for (field, value) in [
            ("key", json!("b")),
            ("key", json!("B")),
            ("id", json!("00000000-0000-0000-0000-000000000000")),
            ("id", valid["platform"]["apps"][1]["id"].clone()),
            ("/wechat/app_id", json!("wxB")),
            ("/wechat/secret_env", json!("BLANK")),
            ("/wechat/secret_env", json!("MISSING")),
            ("/wechat/secret_env", json!("WX=A")),
            ("/wechat/secret", json!("must-not-leak")),
        ] {
            let mut bad = settings();
            if let Some(field) = field.strip_prefix("/wechat/") {
                bad["platform"]["apps"][0]["wechat"][field] = value;
            } else {
                bad["platform"]["apps"][0][field] = value;
            }
            let err = start(scope, bad, fake.clone())
                .await
                .err()
                .expect("启动必须失败");
            assert!(!err.to_string().contains("must-not-leak"));
        }
        for timeout in [0, 5000, 5001] {
            let mut bad = settings();
            bad["platform"]["code_exchange_timeout_ms"] = json!(timeout);
            assert!(start(scope, bad, fake.clone()).await.is_err());
        }
        let (enabled, _) = server(start(scope, settings(), fake.clone()).await.unwrap());
        let token = login(&enabled, "a", "new").await;
        let mut conflict = settings();
        conflict["platform"]["apps"][0]["wechat"]["app_id"] = json!("wxChanged");
        assert!(start(scope, conflict, fake.clone()).await.is_err());
        let mut disabled = settings();
        disabled["platform"]["apps"][0]["enabled"] = json!(false);
        disabled["platform"]["apps"][0]["wechat"]["secret_env"] = json!("MISSING");
        let (disabled, _) = server(start(scope, disabled, fake.clone()).await.unwrap());
        api_error!(
            disabled
                .get(&me_path("a"))
                .add_header("authorization", auth(&token))
                .await,
            404,
            "not_found"
        );
        let (enabled, _) = server(start(scope, settings(), fake.clone()).await.unwrap());
        enabled
            .get(&me_path("a"))
            .add_header("authorization", auth(&token))
            .await
            .assert_status_ok();
        assert_eq!(fake.calls.lock().unwrap().len(), 1);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
#[serial]
async fn resolves_application_before_input_and_never_exchanges_invalid_requests() {
    crate::common::db::Scope::run(async |scope| {
        let fake = Fake::new();
        let (server, ctx) = server(start(scope, settings(), fake.clone()).await.unwrap());
        for app in ["off", "unknown", "A", "%FF", "a--b"] {
            api_error!(
                server.post(&login_path(app)).text("not json").await,
                404,
                "not_found"
            );
            api_error!(server.get(&me_path(app)).await, 404, "not_found");
            api_error!(server.delete(&revoke_path(app)).await, 404, "not_found");
        }
        for body in [
            "{}",
            r#"{"code":5}"#,
            r#"{"code":1e1000}"#,
            r#"{"code":"x","code":"x"}"#,
            r#"{"code":"x","app":"a"}"#,
            r#"["x"]"#,
            r#"{"code":""}"#,
            r#"{"code":"x\u2003"}"#,
            r#"{"code":"x\u0000"}"#,
        ] {
            api_error!(
                server
                    .post(&login_path("a"))
                    .bytes(Bytes::from_static(body.as_bytes()))
                    .content_type("application/json")
                    .await,
                422,
                "invalid_input"
            );
        }
        for body in ["", "{", r#"{"code":"x","extra":}"#] {
            api_error!(
                server
                    .post(&login_path("a"))
                    .bytes(Bytes::from_static(body.as_bytes()))
                    .content_type("application/json")
                    .await,
                400,
                "bad_request"
            );
        }
        for media in [
            "text/plain",
            "application/vnd.app+json",
            "application/jsonx",
            "application/json, text/plain",
            "application/json; charset",
        ] {
            api_error!(
                server
                    .post(&login_path("a"))
                    .bytes(Bytes::from_static(br#"{"code":"x"}"#))
                    .content_type(media)
                    .await,
                415,
                "unsupported_media_type"
            );
        }
        api_error!(
            server.post(&login_path("a")).await,
            415,
            "unsupported_media_type"
        );
        api_error!(
            server
                .post(&login_path("a"))
                .json(&json!({"code":"é".repeat(129)}))
                .await,
            422,
            "invalid_input"
        );
        assert!(fake.calls.lock().unwrap().is_empty());
        assert_eq!(
            miniapp_sessions::Entity::find()
                .count(&ctx.db)
                .await
                .unwrap(),
            0
        );
        server
            .post(&login_path("a"))
            .bytes(Bytes::from(
                serde_json::to_vec(&json!({"code":"é".repeat(128)})).unwrap(),
            ))
            .content_type("Application/JSON; charset=utf-8")
            .await
            .assert_status(StatusCode::CREATED);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
#[serial]
async fn end_to_end_identity_application_and_revocation_isolation() {
    crate::common::db::Scope::run(async |scope| {
        let fake = Fake::new();
        let (server, ctx) = server(start(scope, settings(), fake.clone()).await.unwrap());
        let (a, a2) = tokio::join!(login(&server, "a", "first"), login(&server, "a", "second"));
        let b = login(&server, "b", "third").await;
        let other = login(&server, "a", "other").await;
        assert_eq!(a["user"], a2["user"]);
        assert_ne!(a["token"], a2["token"]);
        assert_ne!(a["user"], b["user"]);
        assert_ne!(a["user"], other["user"]);
        assert_ne!(b["user"], other["user"]);
        assert_eq!(
            miniapp_identities::Entity::find()
                .count(&ctx.db)
                .await
                .unwrap(),
            3
        );
        use sha2::{Digest, Sha256};
        let stored = miniapp_sessions::Entity::find().all(&ctx.db).await.unwrap();
        assert_eq!(stored.len(), 4);
        for value in [&a, &a2, &b, &other] {
            let digest = Sha256::digest(value["token"].as_str().unwrap().as_bytes());
            let row = stored.iter().find(|row| row.digest == digest[..]).unwrap();
            assert_eq!(row.user_id.to_string(), value["user"]["id"]);
            assert_eq!(row.expires_at.to_utc().to_rfc3339(), value["expires_at"]);
            assert_eq!((row.expires_at - row.issued_at).num_hours(), 168);
        }
        for (appid, secret, code) in fake.calls.lock().unwrap().iter() {
            if code == "third" {
                assert_eq!((appid.as_str(), secret.as_str()), ("wxB", "beta"));
            } else {
                assert_eq!((appid.as_str(), secret.as_str()), ("wxA", "alpha"));
            }
        }
        for (wrong, value) in [("a", &b), ("b", &a)] {
            api_error!(
                server
                    .get(&me_path(wrong))
                    .add_header("authorization", auth(value))
                    .await,
                401,
                "unauthorized"
            );
            api_error!(
                server
                    .delete(&revoke_path(wrong))
                    .add_header("authorization", auth(value))
                    .await,
                401,
                "unauthorized"
            );
        }
        let token = a["token"].as_str().unwrap();
        api_error!(
            server
                .get(&format!("{}?token={token}", me_path("a")))
                .add_header("cookie", format!("token={token}"))
                .await,
            401,
            "unauthorized"
        );
        api_error!(
            server
                .delete(&revoke_path("a"))
                .json(&json!({"token":token}))
                .await,
            401,
            "unauthorized"
        );
        api_error!(
            server
                .get(&me_path("a"))
                .add_header("authorization", auth(&a))
                .add_header("authorization", auth(&a))
                .await,
            401,
            "unauthorized"
        );
        for invalid in ["Bearer", "Bearer invalid", "Basic fake", "Bearer a,b"] {
            api_error!(
                server
                    .get(&me_path("a"))
                    .add_header("authorization", invalid)
                    .await,
                401,
                "unauthorized"
            );
        }
        for (app, value) in [("a", &a), ("a", &a2), ("a", &other), ("b", &b)] {
            let me = server
                .get(&me_path(app))
                .add_header("authorization", auth(value))
                .await;
            me.assert_json(&json!({"user":value["user"]}));
            assert_eq!(me.header("cache-control"), "no-store");
        }
        let revoked = server
            .delete(&revoke_path("a"))
            .add_header("authorization", auth(&a))
            .await;
        revoked.assert_status(StatusCode::NO_CONTENT);
        assert_eq!(revoked.header("cache-control"), "no-store");
        assert!(revoked.text().is_empty());
        api_error!(
            server
                .get(&me_path("a"))
                .add_header("authorization", auth(&a))
                .await,
            401,
            "unauthorized"
        );
        api_error!(
            server
                .delete(&revoke_path("a"))
                .add_header("authorization", auth(&a))
                .await,
            401,
            "unauthorized"
        );
        for (app, value) in [("a", &a2), ("a", &other), ("b", &b)] {
            server
                .get(&me_path(app))
                .add_header("authorization", auth(value))
                .await
                .assert_status_ok();
        }
        ctx.db
            .execute_unprepared("UPDATE miniapp_sessions SET expires_at = statement_timestamp()")
            .await
            .unwrap();
        api_error!(
            server
                .get(&me_path("a"))
                .add_header("authorization", auth(&a2))
                .await,
            401,
            "unauthorized"
        );
        api_error!(
            server
                .delete(&revoke_path("a"))
                .add_header("authorization", auth(&a2))
                .await,
            401,
            "unauthorized"
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
#[serial]
async fn upstream_errors_do_not_persist_and_minute_quota_ignores_forwarded_headers() {
    crate::common::db::Scope::run(async |scope| {
        let fake = Fake::new();
        let (server, ctx) = server(start(scope, settings(), fake.clone()).await.unwrap());
        for (input, status, code, retry) in [
            ("invalid", 400, "invalid_login_code", None),
            ("blocked", 403, "login_blocked", None),
            ("throttled", 503, "service_unavailable", Some("60")),
            ("busy", 503, "service_unavailable", None),
            ("timeout", 504, "gateway_timeout", None),
            ("transport", 502, "bad_gateway", None),
            ("malformed", 502, "bad_gateway", None),
            ("unexpected", 502, "bad_gateway", None),
        ] {
            let res = api_error!(
                server
                    .post(&login_path("a"))
                    .json(&json!({"code":input}))
                    .await,
                status,
                code
            );
            assert_eq!(
                res.headers()
                    .get("retry-after")
                    .map(|v| v.to_str().unwrap()),
                retry
            );
        }
        assert_eq!(fake.calls.lock().unwrap().len(), 8);
        for _ in 8..60 {
            server
                .post(&login_path("a"))
                .json(&json!({"code":"invalid"}))
                .await
                .assert_status(StatusCode::BAD_REQUEST);
        }
        let limited = api_error!(
            server
                .post(&login_path("a"))
                .add_header("x-forwarded-for", "192.0.2.4")
                .json(&json!({"code":"good"}))
                .await,
            429,
            "too_many_requests"
        );
        assert_eq!(limited.header("retry-after"), "2");
        assert_eq!(fake.calls.lock().unwrap().len(), 60);
        assert_eq!(
            miniapp_identities::Entity::find()
                .count(&ctx.db)
                .await
                .unwrap(),
            0
        );
        assert_eq!(
            miniapp_sessions::Entity::find()
                .count(&ctx.db)
                .await
                .unwrap(),
            0
        );
        login(&server, "b", "good").await;
        fake.clock.store(60_000, Ordering::Relaxed);
        login(&server, "a", "good").await;
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
#[serial]
async fn process_concurrency_limit_is_non_waiting_and_after_release_can_login() {
    crate::common::db::Scope::run(async |scope| {
        let fake = Fake::new();
        let (server, _) = server(start(scope, settings(), fake.clone()).await.unwrap());
        let local = tokio::task::LocalSet::new();
        local
            .run_until(async {
                let server = Arc::new(server);
                let mut holds = tokio::task::JoinSet::new();
                for i in 0..16 {
                    let server = server.clone();
                    holds.spawn_local(async move {
                        server
                            .post(&login_path(if i % 2 == 0 { "a" } else { "b" }))
                            .json(&json!({"code":"hold"}))
                            .await
                            .status_code()
                    });
                }
                tokio::time::timeout(
                    std::time::Duration::from_secs(2),
                    fake.entered.acquire_many(16),
                )
                .await
                .unwrap()
                .unwrap()
                .forget();
                let limited = api_error!(
                    server
                        .post(&login_path("a"))
                        .json(&json!({"code":"good"}))
                        .await,
                    429,
                    "too_many_requests"
                );
                assert_eq!(limited.header("retry-after"), "1");
                fake.release.add_permits(16);
                while let Some(status) = holds.join_next().await {
                    assert_eq!(status.unwrap(), StatusCode::SERVICE_UNAVAILABLE);
                }
                login(&server, "a", "good").await;
            })
            .await;
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
#[serial]
async fn framework_rejections_and_database_failure_keep_cache_and_request_headers() {
    crate::common::db::Scope::run(async |scope| {
    let fake = Fake::new();
    let mut config = App::load_config(&Environment::Test).await.unwrap();
    config.settings = Some(settings());
    config.settings.as_mut().unwrap()["platform"]["code_exchange_timeout_ms"] = json!(10);
    config
        .server
        .middlewares
        .timeout_request
        .as_mut()
        .unwrap()
        .timeout = 40;
    let mut ctx = crate::common::db::context::<App>(config, scope.db().clone())
        .await
        .unwrap();
    ctx.config
        .server
        .middlewares
        .limit_payload
        .as_mut()
        .unwrap()
        .body_limit =
        loco_rs::controller::middleware::limit_payload::DefaultBodyLimitKind::Limit(512);
    ControlledDependencies::new(Dependencies {
        secrets: Arc::new(Secrets),
        exchange: fake.clone(),
        unix_millis: Arc::new(|| 0),
     }).stage(&ctx).unwrap();
    let boot = boot::run_app::<App>(&StartMode::ServerOnly, ctx).await.unwrap();
    let router = boot.router.as_ref().unwrap().clone();
    let (limited_server, _) = server(boot);
    let too_large = api_error!(
        limited_server
            .post(&login_path("a"))
            .add_header("x-request-id", "body-limit-test")
            .json(&json!({"code":"a".repeat(600)}))
            .await,
        413,
        "payload_too_large"
    );
    assert_eq!(too_large.header("x-request-id"), "body-limit-test");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let serve = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let mut connection = tokio::net::TcpStream::connect(addr).await.unwrap();
    connection.write_all(b"POST /api/v1/apps/a/sessions HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 20\r\nx-request-id: timeout-test\r\nConnection: close\r\n\r\n{").await.unwrap();
    let mut response = Vec::new();
    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        connection.read_to_end(&mut response),
    )
    .await
    .unwrap()
    .unwrap();
    let response = String::from_utf8(response).unwrap();
    assert!(response.starts_with("HTTP/1.1 408"), "{response}");
    assert!(response.contains("cache-control: no-store"));
    assert!(response.contains("x-request-id: timeout-test"));
    assert!(response.contains("\"code\":\"request_timeout\""));
    assert!(!response.contains("www-authenticate"));
    assert!(fake.calls.lock().unwrap().is_empty());
    serve.abort();
    let (server, ctx) = server(start(scope, settings(), fake).await.unwrap());
    ctx.db
        .execute_unprepared(
            "ALTER TABLE miniapp_sessions ADD CONSTRAINT test_reject_issue CHECK (false)",
        )
        .await
        .unwrap();
    let failed = server
        .post(&login_path("a"))
        .json(&json!({"code":"good"}))
        .await;
    ctx.db
        .execute_unprepared("ALTER TABLE miniapp_sessions DROP CONSTRAINT test_reject_issue")
        .await
        .unwrap();
    api_error!(failed, 500, "internal_error");
    assert_eq!(
        miniapp_identities::Entity::find()
            .count(&ctx.db)
            .await
            .unwrap(),
        0
    );
        Ok(())
    }).await.unwrap();
}
