use std::{
    io,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::post,
};
use loco_rs::{
    app::{AppContext, Hooks},
    boot,
    config::Config,
    environment::Environment,
};
use migration::{Migrator, MigratorTrait};
use sea_orm::{ConnectOptions, ConnectionTrait, Database, prelude::Uuid};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::{mpsc, oneshot},
    task::JoinHandle,
    time::timeout,
};
use tracing::instrument::WithSubscriber;

use super::*;
use crate::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials, access_token::LoopbackFixture as StableTokenFixture,
    },
    platform::{
        auth::{Dependencies, Sessions},
        content_safety::text::TextReviewers,
    },
    telemetry::build_subscriber,
};

const WAIT: Duration = Duration::from_secs(2);
const SAME_OPEN_ID: &str = "t1-shared-synthetic-open-id";
const SECOND_OPEN_ID: &str = "t1-second-synthetic-open-id";
const TOKEN_A: &str = "t1-synthetic-token-a+/?&";
const TOKEN_B: &str = "t1-synthetic-token-b";
const SECRET_A: &str = "t1-synthetic-secret-a";
const SECRET_B: &str = "t1-synthetic-secret-b";
const TEXT: &str = "保留段落\n原样\t👩‍💻";
const SENSITIVE_UPSTREAM: &str = "t1-sensitive-upstream-marker";

struct Call {
    uri: Uri,
    headers: HeaderMap,
    body: Value,
    reply: oneshot::Sender<Response>,
}

impl Call {
    fn assert_text(&self, token: &str, open_id: &str, scene: u8, text: &str) {
        let url = reqwest::Url::parse(&format!("http://127.0.0.1{}", self.uri)).unwrap();
        assert_eq!(url.path(), "/wxa/msg_sec_check");
        assert_eq!(
            url.query_pairs().collect::<Vec<_>>(),
            [("access_token".into(), token.into())]
        );
        assert_eq!(self.headers[header::CONTENT_TYPE], "application/json");
        assert_eq!(
            self.body,
            json!({"version":2,"scene":scene,"openid":open_id,"content":text})
        );
    }

    fn respond(self, status: StatusCode, body: impl IntoResponse) {
        self.reply.send((status, body).into_response()).unwrap();
    }

    fn ok(self, body: Value) {
        self.respond(StatusCode::OK, axum::Json(body));
    }

    fn token(self, appid: &str, secret: &str, token: &str) {
        assert_eq!(self.uri, "/cgi-bin/stable_token");
        assert_eq!(
            self.body,
            json!({"appid":appid,"secret":secret,"grant_type":"client_credential","force_refresh":false})
        );
        self.ok(json!({"access_token":token,"expires_in":7200}));
    }
}

struct Server {
    addr: SocketAddr,
    calls: mpsc::UnboundedReceiver<Call>,
    task: JoinHandle<()>,
}

impl Server {
    async fn start() -> Self {
        let (tx, calls) = mpsc::unbounded_channel();
        let app = Router::new()
            .route("/wxa/msg_sec_check", post(Self::capture))
            .route("/cgi-bin/stable_token", post(Self::capture))
            .route("/must-not-follow", axum::routing::any(Self::capture))
            .with_state(tx);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { addr, calls, task }
    }

    async fn capture(
        State(tx): State<mpsc::UnboundedSender<Call>>,
        uri: Uri,
        headers: HeaderMap,
        body: Bytes,
    ) -> Response {
        let (reply, pending) = oneshot::channel();
        tx.send(Call {
            uri,
            headers,
            body: serde_json::from_slice(&body).unwrap_or(Value::Null),
            reply,
        })
        .unwrap();
        pending.await.unwrap()
    }

    async fn next(&mut self) -> Call {
        timeout(WAIT, self.calls.recv()).await.unwrap().unwrap()
    }

    async fn no_more(&mut self) {
        assert!(
            timeout(Duration::from_millis(30), self.calls.recv())
                .await
                .is_err()
        );
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn id(value: u128) -> AppId {
    AppId::new(Uuid::from_u128(value)).unwrap()
}

struct SyntheticWechat;

impl SecretReader for SyntheticWechat {
    fn read(&self, name: &str) -> Result<String, SecretReadError> {
        match name {
            "T1_SYNTHETIC_A" => Ok(SECRET_A.into()),
            "T1_SYNTHETIC_B" => Ok(SECRET_B.into()),
            _ => Err(SecretReadError),
        }
    }
}

#[async_trait]
impl CodeSessionExchange for SyntheticWechat {
    async fn exchange(
        &self,
        credentials: &WechatCredentials,
        code: &str,
    ) -> Result<CodeSession, ExchangeError> {
        let open_id = match (credentials.app_id(), credentials.secret(), code) {
            ("t1-fixture-a", SECRET_A, "synthetic-login-a")
            | ("t1-fixture-b", SECRET_B, "synthetic-login-b") => SAME_OPEN_ID,
            ("t1-fixture-a", SECRET_A, "synthetic-login-a2") => SECOND_OPEN_ID,
            _ => return Err(ExchangeError::InvalidCode),
        };
        CodeSession::new(open_id.into())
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

fn success(suggest: &str) -> Value {
    json!({"errcode":0,"result":{"suggest":suggest,"label":100},"trace_id":SENSITIVE_UPSTREAM})
}

fn settings(stable_apps: &[&str]) -> Value {
    json!({
        "miniapp_sessions":{"apps":[
            {"key":"t1-a","id":id(101).as_uuid(),"wechat_app_id":"t1-fixture-a","secret_env":"T1_SYNTHETIC_A","enabled":true},
            {"key":"t1-b","id":id(102).as_uuid(),"wechat_app_id":"t1-fixture-b","secret_env":"T1_SYNTHETIC_B","enabled":true},
            {"key":"t1-off","id":id(103).as_uuid(),"wechat_app_id":"t1-fixture-off","secret_env":"T1_SYNTHETIC_OFF","enabled":false}
        ]},
        "wechat":{"stable_token_apps":stable_apps}
    })
}

async fn context(config: Config, db: &DatabaseConnection, addr: SocketAddr) -> AppContext {
    let mut ctx = boot::create_context::<App>(&Environment::Test, config)
        .await
        .unwrap();
    ctx.db = db.clone();
    ctx.shared_store.insert(Dependencies {
        secrets: Arc::new(SyntheticWechat),
        exchange: Arc::new(SyntheticWechat),
        unix_millis: Arc::new(|| 0),
    });
    ctx.shared_store.insert(StableTokenFixture(addr));
    ctx.shared_store.insert(LoopbackFixture(addr));
    ctx
}

#[tokio::test]
async fn miniapp_text_safety_t1_uses_real_a1_app_actor_and_lease_boundaries() {
    let uri = std::env::var("TEST_DATABASE_URL").expect("必须显式提供 T1 测试数据库");
    assert!(!uri.trim().is_empty());
    let mut config = App::load_config(&Environment::Test).await.unwrap();
    config.database.uri = uri.clone();
    let mut options = ConnectOptions::new(uri);
    options.sqlx_logging(false);
    let admin = Database::connect(options.clone())
        .await
        .expect("无法连接 T1 测试数据库");
    let schema = format!("wechat_t1_{}", Uuid::new_v4().simple());
    admin
        .execute_unprepared(&format!("CREATE SCHEMA {schema}"))
        .await
        .expect("无法创建 T1 测试 schema");
    options.set_schema_search_path(schema.clone());

    // 先回收本次专用 schema，再传播测试断言失败。
    let result = tokio::spawn(async move {
        let db = Database::connect(options)
            .await
            .expect("无法连接 T1 测试 schema");
        Migrator::up(&db, None).await.unwrap();
        verify_foundation(config, db).await;
    })
    .await;
    let cleanup = admin
        .execute_unprepared(&format!("DROP SCHEMA {schema} CASCADE"))
        .await;
    if let Err(error) = result {
        if error.is_panic() {
            std::panic::resume_unwind(error.into_panic());
        }
        panic!("T1 测试执行被取消");
    }
    cleanup.expect("无法回收 T1 测试 schema");
}

async fn verify_foundation(mut config: Config, db: DatabaseConnection) {
    let mut server = Server::start().await;
    config.settings = Some(settings(&["t1-a", "t1-b"]));
    config.logger.enable = true;
    config.logger.override_filter = Some("trace".into());
    let logs = LogBuffer::default();
    let writer = logs.clone();
    let (dispatch, _provider) = build_subscriber(&config, move || writer.clone()).unwrap();

    let sensitive = async {
        let default_ctx = context(config.clone(), &db, server.addr).await;
        App::before_run(&default_ctx).await.unwrap();
        assert!(TextReviewers::get(&default_ctx).is_none());

        for apps in [
            json!(["t1-a", "t1-a"]),
            json!(["t1-unknown"]),
            json!(["t1-off"]),
            json!(["t1-b"]),
            json!({"apps": ["t1-a"]}),
        ] {
            let mut invalid = config.clone();
            let mut values = settings(&["t1-a"]);
            values["wechat_text_safety"] = apps;
            invalid.settings = Some(values);
            let ctx = context(invalid, &db, server.addr).await;
            assert!(App::before_run(&ctx).await.is_err());
            assert!(Sessions::get(&ctx).is_some());
            assert!(TextReviewers::get(&ctx).is_none());
        }

        let mut partial = config.clone();
        partial.settings.as_mut().unwrap()["wechat_text_safety"] = json!(["t1-a"]);
        let partial_ctx = context(partial, &db, server.addr).await;
        App::before_run(&partial_ctx).await.unwrap();
        let disabled = TextReviewers::get(&partial_ctx).unwrap();

        config.settings.as_mut().unwrap()["wechat_text_safety"] = json!(["t1-a", "t1-b"]);
        let ctx = context(config, &db, server.addr).await;
        App::before_run(&ctx).await.unwrap();
        let reviewer = TextReviewers::get(&ctx).unwrap();
        assert!(Arc::ptr_eq(&reviewer, &TextReviewers::get(&ctx).unwrap()));
        server.no_more().await;
        let sessions = Sessions::get(&ctx).unwrap();
        let (a, b) = (
            sessions.resolve("t1-a").unwrap(),
            sessions.resolve_id(id(102)).unwrap(),
        );
        let (bearer_a, _) = sessions
            .login(&ctx.db, a, "synthetic-login-a")
            .await
            .unwrap();
        let (bearer_a2, _) = sessions
            .login(&ctx.db, a, "synthetic-login-a2")
            .await
            .unwrap();
        let (bearer_b, _) = sessions
            .login(&ctx.db, b, "synthetic-login-b")
            .await
            .unwrap();
        let actor_a = a.authenticate(&ctx.db, &bearer_a).await.unwrap();
        let actor_a2 = a.authenticate(&ctx.db, &bearer_a2).await.unwrap();
        let actor_b = b.authenticate(&ctx.db, &bearer_b).await.unwrap();
        assert_ne!(actor_a.user_id(), actor_b.user_id());
        assert_ne!(actor_a.user_id(), actor_a2.user_id());

        let partial_sessions = Sessions::get(&partial_ctx).unwrap();
        let partial_b = partial_sessions.resolve("t1-b").unwrap();
        assert!(partial_b.stable_token_enabled());
        let deadline = || Instant::now() + WAIT;
        for (app, actor) in [(a, &actor_b), (b, &actor_a)] {
            assert_eq!(
                reviewer
                    .check(&ctx.db, app, actor, TextScene::Profile, TEXT, deadline())
                    .await,
                TextVerdict::Unavailable
            );
        }
        assert_eq!(
            disabled
                .check(
                    &ctx.db,
                    partial_b,
                    &actor_b,
                    TextScene::Profile,
                    TEXT,
                    deadline()
                )
                .await,
            TextVerdict::Unavailable
        );
        let oversized = "审".repeat(MAX_CONTENT_CHARS + 1);
        for text in ["", oversized.as_str()] {
            assert_eq!(
                reviewer
                    .check(&ctx.db, a, &actor_a, TextScene::Profile, text, deadline())
                    .await,
                TextVerdict::Unavailable
            );
        }
        assert_eq!(
            reviewer
                .check(
                    &ctx.db,
                    a,
                    &actor_a,
                    TextScene::Profile,
                    TEXT,
                    Instant::now()
                )
                .await,
            TextVerdict::Unavailable
        );
        server.no_more().await;

        let (verdict, ()) = tokio::join!(
            reviewer.check(&ctx.db, a, &actor_a, TextScene::Profile, TEXT, deadline()),
            async {
                server.next().await.token("t1-fixture-a", SECRET_A, TOKEN_A);
                let call = server.next().await;
                call.assert_text(TOKEN_A, SAME_OPEN_ID, 1, TEXT);
                call.ok(success("pass"));
            }
        );
        assert_eq!(verdict, TextVerdict::Pass);

        let normalized_title = "é 原样\n标题";
        let (verdict, ()) = tokio::join!(
            reviewer.check(
                &ctx.db,
                b,
                &actor_b,
                TextScene::PostOrTopic,
                normalized_title,
                deadline()
            ),
            async {
                server.next().await.token("t1-fixture-b", SECRET_B, TOKEN_B);
                let call = server.next().await;
                call.assert_text(TOKEN_B, SAME_OPEN_ID, 3, normalized_title);
                call.ok(success("risky"));
            }
        );
        assert_eq!(verdict, TextVerdict::Rejected);

        let maximum = "审".repeat(MAX_CONTENT_CHARS);
        let (verdict, ()) = tokio::join!(
            reviewer.check(
                &ctx.db,
                a,
                &actor_a2,
                TextScene::Reply,
                &maximum,
                deadline()
            ),
            async {
                let call = server.next().await;
                call.assert_text(TOKEN_A, SECOND_OPEN_ID, 2, &maximum);
                call.ok(success("pass"));
            }
        );
        assert_eq!(verdict, TextVerdict::Pass);

        let lease = a.access_token(deadline()).await.unwrap();
        let b_lease = b.access_token(deadline()).await.unwrap();
        for (body, expected) in [
            (success("review"), TextVerdict::Rejected),
            (success("not-a-decision"), TextVerdict::Unavailable),
            (
                json!({"errcode":61010,"errmsg":SENSITIVE_UPSTREAM}),
                TextVerdict::Unavailable,
            ),
            (json!({"errcode":40003}), TextVerdict::Unavailable),
            (json!({"errcode":43104}), TextVerdict::Unavailable),
            (json!({"errcode":45009}), TextVerdict::Unavailable),
            (json!({"errcode":48001}), TextVerdict::Unavailable),
            (
                json!({"errcode":99999,"errmsg":"synthetic privacy denial"}),
                TextVerdict::Unavailable,
            ),
            (json!({"errcode":41001}), TextVerdict::Unavailable),
            (
                json!({"errcode":40001,"result":{"suggest":"pass"}}),
                TextVerdict::Unavailable,
            ),
        ] {
            let (verdict, ()) = tokio::join!(
                reviewer.check(&ctx.db, a, &actor_a2, TextScene::Reply, TEXT, deadline()),
                async {
                    let call = server.next().await;
                    call.assert_text(TOKEN_A, SECOND_OPEN_ID, 2, TEXT);
                    call.ok(body);
                }
            );
            assert_eq!(verdict, expected);
            assert!(a.token_for_request(&lease).is_ok());
        }

        let (verdict, ()) = tokio::join!(
            reviewer.check(&ctx.db, a, &actor_a2, TextScene::Reply, TEXT, deadline()),
            async {
                server
                    .next()
                    .await
                    .ok(json!({"errcode":40001,"errmsg":SENSITIVE_UPSTREAM}));
            }
        );
        assert_eq!(verdict, TextVerdict::Unavailable);
        assert!(a.token_for_request(&lease).is_err());
        assert!(b.token_for_request(&b_lease).is_ok());
        server.no_more().await;

        b.revoke(&ctx.db, &bearer_b).await.unwrap();
        assert_eq!(
            reviewer
                .check(&ctx.db, b, &actor_b, TextScene::Profile, TEXT, deadline())
                .await,
            TextVerdict::Unavailable
        );
        server.no_more().await;
        tracing::info!("t1_fixture_end");
        [bearer_a, bearer_a2, bearer_b]
    }
    .with_subscriber(dispatch)
    .await;

    let output = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
    assert!(output.contains("t1_fixture_end"));
    for value in [
        TOKEN_A,
        TOKEN_B,
        SECRET_A,
        SECRET_B,
        TEXT,
        "原样",
        SAME_OPEN_ID,
        SECOND_OPEN_ID,
        SENSITIVE_UPSTREAM,
        "synthetic privacy denial",
        "access_token=",
        "synthetic-login-a",
    ]
    .into_iter()
    .chain(sensitive.iter().map(String::as_str))
    {
        assert!(!output.contains(value));
    }
}

async fn check(client: &TextClient, deadline: Instant) -> Result<Reply, Failure> {
    client
        .check(TOKEN_A, SAME_OPEN_ID, TextScene::Profile, TEXT, deadline)
        .await
}

#[tokio::test]
async fn miniapp_text_safety_t1_fails_closed_on_wire_status_and_malformed_responses() {
    let mut server = Server::start().await;
    let client = TextClient::loopback(server.addr);
    for malformed in [
        "{",
        "[0,{\"suggest\":\"pass\"}]",
        r#"{"errcode":0,"result":["pass"]}"#,
        r#"{"result":{"suggest":"pass"}}"#,
        r#"{"errcode":0,"suggest":"pass"}"#,
        r#"{"errcode":0,"result":{"suggest":"PASS"}}"#,
        r#"{"errcode":0,"result":{"suggest":"pass","suggest":"risky"}}"#,
        r#"{"errcode":0,"errcode":40001,"result":{"suggest":"pass"}}"#,
    ] {
        let (result, ()) = tokio::join!(check(&client, Instant::now() + WAIT), async {
            server.next().await.respond(StatusCode::OK, malformed)
        });
        assert_eq!(result, Err(Failure::Protocol));
    }
    for (code, expected) in [
        (40001, Ok(Reply::InvalidToken)),
        (40014, Ok(Reply::InvalidToken)),
        (42001, Ok(Reply::InvalidToken)),
        (61010, Err(Failure::RecentVisit)),
        (44991, Err(Failure::Upstream)),
        (45009, Err(Failure::Upstream)),
        (-1, Err(Failure::Upstream)),
        (99999, Err(Failure::Upstream)),
    ] {
        let (result, ()) = tokio::join!(check(&client, Instant::now() + WAIT), async {
            server
                .next()
                .await
                .ok(json!({"errcode":code,"errmsg":SENSITIVE_UPSTREAM}));
        });
        assert_eq!(result, expected);
    }
    for status in [
        StatusCode::TEMPORARY_REDIRECT,
        StatusCode::UNAUTHORIZED,
        StatusCode::TOO_MANY_REQUESTS,
        StatusCode::SERVICE_UNAVAILABLE,
    ] {
        let (result, ()) = tokio::join!(check(&client, Instant::now() + WAIT), async {
            server.next().await.respond(
                status,
                (
                    [(header::LOCATION, "/must-not-follow")],
                    r#"{"errcode":40001}"#,
                ),
            );
        });
        assert_eq!(result, Err(Failure::Upstream));
    }
    let (result, ()) = tokio::join!(check(&client, Instant::now() + WAIT), async {
        server
            .next()
            .await
            .respond(StatusCode::OK, "x".repeat(64 * 1024 + 1));
    });
    assert_eq!(result, Err(Failure::Protocol));
    server.no_more().await;
}

#[tokio::test]
async fn miniapp_text_safety_t1_disconnect_and_partial_body_do_not_retry() {
    for (tail, budget, expected) in [
        (&b""[..], WAIT, Failure::Transport),
        (&b""[..], Duration::from_millis(300), Failure::Timeout),
        (
            &b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{"[..],
            WAIT,
            Failure::Transport,
        ),
        (
            &b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{"[..],
            Duration::from_millis(300),
            Failure::Timeout,
        ),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = TextClient::loopback(listener.local_addr().unwrap());
        let (done, wait_for_client) = oneshot::channel();
        let (result, ()) = tokio::join!(
            async {
                let result = check(&client, Instant::now() + budget).await;
                done.send(()).unwrap();
                result
            },
            async {
                let (mut socket, _) = timeout(WAIT, listener.accept()).await.unwrap().unwrap();
                let mut request = Vec::new();
                let end_of_request = serde_json::to_vec(TEXT).unwrap();
                timeout(WAIT, async {
                    while !request
                        .windows(end_of_request.len())
                        .any(|window| window == end_of_request)
                    {
                        assert!(socket.read_buf(&mut request).await.unwrap() > 0);
                    }
                })
                .await
                .unwrap();
                socket.write_all(tail).await.unwrap();
                if expected == Failure::Timeout {
                    timeout(WAIT, wait_for_client).await.unwrap().unwrap();
                }
                drop(socket);
                assert!(
                    timeout(Duration::from_millis(40), listener.accept())
                        .await
                        .is_err()
                );
            }
        );
        assert_eq!(result, Err(expected));
    }
}
