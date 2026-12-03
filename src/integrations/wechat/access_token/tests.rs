use std::sync::atomic::{AtomicU64, Ordering};

use axum::{
    Router,
    body::{Body, Bytes},
    extract::State as AxumState,
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use sea_orm::prelude::Uuid;

#[path = "foundation.rs"]
mod foundation;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::{mpsc, oneshot},
    task::JoinHandle,
    time::{sleep, timeout},
};

use super::{transport::send_once, *};

const A: u128 = 1;
const B: u128 = 2;
const SECRET_A: &str = "synthetic-secret-a";
const SECRET_B: &str = "synthetic-secret-b";
const TOKEN_A: &str = "synthetic-token-a";
const TOKEN_B: &str = "synthetic-token-b";
const BUDGET: Duration = Duration::from_secs(2);

struct Call {
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
    reply: oneshot::Sender<Response>,
}

impl Call {
    fn token(self, value: &str, ttl: u64) {
        self.respond(
            StatusCode::OK,
            json!({"access_token":value,"expires_in":ttl}).to_string(),
        );
    }

    fn respond(self, status: StatusCode, body: impl Into<Body>) {
        self.reply
            .send((status, body.into()).into_response())
            .unwrap();
    }

    fn assert_credentials(&self, appid: &str, secret: &str) {
        assert_eq!(self.uri, "/cgi-bin/stable_token");
        assert_eq!(self.headers["content-type"], "application/json");
        assert_eq!(
            serde_json::from_slice::<Value>(&self.body).unwrap(),
            json!({
                "grant_type":"client_credential", "appid":appid, "secret":secret, "force_refresh":false
            })
        );
    }

    /// 普通端点是 GET 查询：凭证与服务秘密都在查询串，没有请求体。
    fn assert_plain_credentials(&self, appid: &str, secret: &str) {
        assert_eq!(self.uri.path(), "/cgi-bin/token");
        let query: std::collections::HashMap<_, _> = self
            .uri
            .query()
            .unwrap()
            .split('&')
            .map(|pair| pair.split_once('=').unwrap())
            .collect();
        assert_eq!(query.get("grant_type"), Some(&"client_credential"));
        assert_eq!(query.get("appid"), Some(&appid));
        assert_eq!(query.get("secret"), Some(&secret));
        assert!(self.body.is_empty());
    }
}

struct Server {
    addr: std::net::SocketAddr,
    requests: mpsc::UnboundedReceiver<Call>,
    task: JoinHandle<()>,
}

impl Server {
    async fn start() -> Self {
        let (send, requests) = mpsc::unbounded_channel();
        let route = Router::new()
            .route("/cgi-bin/stable_token", post(Self::capture))
            .route("/cgi-bin/token", get(Self::capture))
            .with_state(send);
        let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(socket, route).await.unwrap() });
        Self {
            addr,
            requests,
            task,
        }
    }

    async fn capture(
        AxumState(send): AxumState<mpsc::UnboundedSender<Call>>,
        uri: Uri,
        headers: HeaderMap,
        body: Bytes,
    ) -> Response {
        let (reply, response) = oneshot::channel();
        send.send(Call {
            uri,
            headers,
            body,
            reply,
        })
        .unwrap();
        response
            .await
            .unwrap_or_else(|_| StatusCode::SERVICE_UNAVAILABLE.into_response())
    }

    async fn next(&mut self) -> Call {
        timeout(BUDGET, self.requests.recv())
            .await
            .unwrap()
            .unwrap()
    }

    async fn no_more(&mut self) {
        assert!(
            timeout(Duration::from_millis(30), self.requests.recv())
                .await
                .is_err()
        );
    }

    fn client(&self) -> StableTokenClient {
        StableTokenClient::loopback(self.addr)
    }

    fn clients(&self) -> (StableTokenClient, PlainTokenClient) {
        (self.client(), PlainTokenClient::loopback(self.addr))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Fixture {
    tokens: Arc<AppAccessTokens>,
    clock: Arc<AtomicU64>,
    server: Server,
}

impl Fixture {
    async fn new(concurrency: usize) -> Self {
        Self::with_budget(concurrency, BUDGET).await
    }

    async fn with_budget(concurrency: usize, budget: Duration) -> Self {
        Self::with_secret(concurrency, budget, SECRET_A).await
    }

    async fn with_secret(concurrency: usize, budget: Duration, secret_a: &str) -> Self {
        let now = Instant::now();
        let server = Server::start().await;
        let clock = Arc::new(AtomicU64::new(0));
        let ticks = Arc::clone(&clock);
        let (stable, plain) = server.clients();
        let tokens = Arc::new(AppAccessTokens::with_client(
            stable,
            plain,
            HashMap::from([
                (id(A), credentials("synthetic-app-a", secret_a)),
                (id(B), credentials("synthetic-app-b", SECRET_B)),
            ]),
            budget,
            concurrency,
            move || now + Duration::from_secs(ticks.load(Ordering::Relaxed)),
        ));
        Self {
            tokens,
            clock,
            server,
        }
    }

    fn at(&self, elapsed_seconds: u64) {
        self.clock.store(elapsed_seconds, Ordering::Relaxed);
    }

    fn get(&self, app: u128) -> JoinHandle<Result<AccessTokenLease, TokenError>> {
        self.wait(app, BUDGET)
    }

    fn wait(
        &self,
        app: u128,
        budget: Duration,
    ) -> JoinHandle<Result<AccessTokenLease, TokenError>> {
        let tokens = Arc::clone(&self.tokens);
        let deadline = Instant::now() + budget;
        tokio::spawn(async move { tokens.get(id(app), deadline).await })
    }

    async fn issue(&mut self, app: u128, value: &str, ttl: u64) -> AccessTokenLease {
        let pending = self.get(app);
        self.server.next().await.token(value, ttl);
        pending.await.unwrap().unwrap()
    }

    async fn settled(&self, app: u128) {
        let slot = self.tokens.slot(id(app)).unwrap();
        let mut updates = slot.changed.subscribe();
        timeout(BUDGET, async {
            while slot.state.lock().unwrap().in_flight {
                updates.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
    }
}

fn id(app: u128) -> AppId {
    AppId::new(Uuid::from_u128(app)).unwrap()
}

fn credentials(app: &str, secret: &str) -> WechatCredentials {
    WechatCredentials::new(app.into(), secret.into())
}

#[tokio::test]
async fn cold_waiters_merge_per_app_but_other_app_is_independent() {
    let mut f = Fixture::new(2).await;
    f.server.no_more().await;
    let waiters: Vec<_> = (0..16).map(|_| f.get(A)).collect();
    let a = f.server.next().await;
    a.assert_credentials("synthetic-app-a", SECRET_A);
    let b = f.get(B);
    let call = f.server.next().await;
    call.assert_credentials("synthetic-app-b", SECRET_B);
    call.token(TOKEN_B, 7200);
    let lease_b = b.await.unwrap().unwrap();
    assert_eq!(f.tokens.token_for_request(id(B), &lease_b), Ok(TOKEN_B));
    assert_eq!(
        f.tokens.token_for_request(id(A), &lease_b),
        Err(TokenError::UnusableLease)
    );
    f.tokens.reject(id(A), &lease_b);
    assert_eq!(f.tokens.token_for_request(id(B), &lease_b), Ok(TOKEN_B));
    f.server.no_more().await;
    a.token(TOKEN_A, 7200);
    for waiter in waiters {
        assert_eq!(
            f.tokens
                .token_for_request(id(A), &waiter.await.unwrap().unwrap()),
            Ok(TOKEN_A)
        );
    }
    f.server.no_more().await;
}

#[tokio::test]
async fn fresh_processes_resolve_only_their_current_secret_for_login_and_token() {
    use axum::{extract::Query, routing::get};
    use std::collections::BTreeMap;
    use std::process::{Command, Stdio};

    let (tx, mut observed) = mpsc::unbounded_channel();
    let login = get(move |Query(params): Query<BTreeMap<String, String>>| {
        let tx = tx.clone();
        async move {
            assert!(
                tx.send((params["appid"].clone(), params["secret"].clone()))
                    .is_ok()
            );
            axum::Json(json!({"openid":"synthetic-openid","session_key":"synthetic-key"}))
        }
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let login_addr = listener.local_addr().unwrap();
    let login_server = tokio::spawn(async move {
        axum::serve(listener, Router::new().route("/sns/jscode2session", login))
            .await
            .unwrap();
    });
    let mut token_server = Server::start().await;
    for secret in ["synthetic-before-restart", "synthetic-after-restart"] {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "integrations::wechat::access_token::tests::controlled_exchange_child",
                "--ignored",
            ])
            .env_clear()
            .env("R1_CONTROLLED_LOGIN_ADDR", login_addr.to_string())
            .env("R1_CONTROLLED_TOKEN_ADDR", token_server.addr.to_string())
            .env("R1_CONTROLLED_ROTATING_SECRET", secret)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let check = async {
            let (app, observed_secret) = observed.recv().await.unwrap();
            assert!(app == "r1-process-app" && observed_secret == secret);
            let call = token_server.next().await;
            call.assert_credentials("r1-process-app", secret);
            call.token(TOKEN_A, 7200);
            loop {
                if let Some(status) = child.try_wait().unwrap() {
                    return status.success();
                }
                sleep(Duration::from_millis(10)).await;
            }
        };
        let sent_once = timeout(Duration::from_secs(6), check).await;
        if sent_once.is_err() {
            let _ = child.kill();
        }
        child.wait().unwrap();
        assert!(sent_once.unwrap());
        assert!(
            timeout(Duration::from_millis(30), observed.recv())
                .await
                .is_err()
        );
        token_server.no_more().await;
    }
    login_server.abort();
}

#[tokio::test]
#[ignore = "由换秘密的父进程测试注入独立回环端点"]
async fn controlled_exchange_child() {
    use crate::integrations::wechat::{
        CodeSessionExchange as _, EnvSecretReader, SecretReader as _, WechatClient,
    };
    let login: std::net::SocketAddr = std::env::var("R1_CONTROLLED_LOGIN_ADDR")
        .unwrap()
        .parse()
        .unwrap();
    let token: std::net::SocketAddr = std::env::var("R1_CONTROLLED_TOKEN_ADDR")
        .unwrap()
        .parse()
        .unwrap();
    assert!(login.ip().is_loopback() && token.ip().is_loopback());
    let credentials = credentials(
        "r1-process-app",
        &EnvSecretReader
            .read("R1_CONTROLLED_ROTATING_SECRET")
            .unwrap(),
    );
    let client =
        WechatClient::build(&format!("http://{login}/sns/jscode2session"), BUDGET, false).unwrap();
    assert!(
        client
            .exchange(&credentials, "synthetic-code")
            .await
            .is_ok()
    );
    let tokens =
        AppAccessTokens::prepare(HashMap::from([(id(A), credentials)]), Some(token), BUDGET)
            .unwrap();
    let lease = tokens.get(id(A), Instant::now() + BUDGET).await.unwrap();
    assert!(
        tokens
            .token_for_request(id(A), &lease)
            .is_ok_and(|value| value == TOKEN_A)
    );
}

#[tokio::test]
async fn waiter_timeout_and_cancellation_do_not_cancel_shared_refresh() {
    let mut f = Fixture::new(1).await;
    let cancelled = f.get(A);
    let upstream = f.server.next().await;
    let short = f.wait(A, Duration::from_millis(30));
    let long = f.get(A);
    cancelled.abort();
    assert!(cancelled.await.unwrap_err().is_cancelled());
    assert_eq!(short.await.unwrap().unwrap_err(), TokenError::Timeout);
    upstream.token(TOKEN_A, 7200);
    assert_eq!(
        f.tokens
            .token_for_request(id(A), &long.await.unwrap().unwrap()),
        Ok(TOKEN_A)
    );
    let elapsed = f.tokens.get(id(A), Instant::now()).await;
    assert_eq!(elapsed.unwrap_err(), TokenError::Timeout);
    f.server.no_more().await;
}

#[tokio::test]
async fn restarted_binding_rejects_old_lease_even_when_upstream_returns_same_token() {
    let mut old_runtime = Fixture::new(2).await;
    let old_lease = old_runtime.issue(A, TOKEN_A, 200).await;
    old_runtime.at(50);
    old_runtime.get(A).await.unwrap().unwrap();
    let delayed_old_refresh = old_runtime.server.next().await;

    let mut new_runtime = Fixture::with_secret(2, BUDGET, "rotated-secret").await;
    let pending = new_runtime.get(A);
    let upstream = new_runtime.server.next().await;
    upstream.assert_credentials("synthetic-app-a", "rotated-secret");
    upstream.token(TOKEN_A, 7200);
    let new_lease = pending.await.unwrap().unwrap();
    delayed_old_refresh.token("late-old-binding", 7200);
    old_runtime.settled(A).await;
    assert_eq!(
        new_runtime.tokens.token_for_request(id(A), &old_lease),
        Err(TokenError::UnusableLease)
    );
    new_runtime.tokens.reject(id(A), &old_lease);
    assert_eq!(
        new_runtime.tokens.token_for_request(id(A), &new_lease),
        Ok(TOKEN_A)
    );
    assert_eq!(
        new_runtime.get(3).await.unwrap().unwrap_err(),
        TokenError::Disabled
    );
    new_runtime.server.no_more().await;
}

#[tokio::test]
async fn refresh_window_fallback_and_expiry_use_request_start_and_safety_margin() {
    let mut f = Fixture::new(2).await;
    let first = f.get(A);
    let call = f.server.next().await;
    f.at(5);
    call.token(TOKEN_A, 200);
    let old = first.await.unwrap().unwrap();
    f.at(49);
    f.get(A).await.unwrap().unwrap();
    f.server.no_more().await;
    f.at(50);
    let fallback = f.get(A).await.unwrap().unwrap();
    let refresh = f.server.next().await;
    assert_eq!(f.tokens.token_for_request(id(A), &fallback), Ok(TOKEN_A));
    refresh.respond(StatusCode::TOO_MANY_REQUESTS, "synthetic-sensitive-error");
    f.settled(A).await;
    f.at(109);
    assert_eq!(
        f.tokens
            .token_for_request(id(A), &f.get(A).await.unwrap().unwrap()),
        Ok(TOKEN_A)
    );
    f.server.no_more().await;
    f.at(169);
    assert_eq!(f.tokens.token_for_request(id(A), &old), Ok(TOKEN_A));
    f.at(170);
    assert_eq!(
        f.tokens.token_for_request(id(A), &old),
        Err(TokenError::UnusableLease)
    );
    let pending = f.get(A);
    f.server.next().await.token(TOKEN_B, 30);
    assert_eq!(
        pending.await.unwrap().unwrap_err(),
        TokenError::ShortLifetime
    );
    assert_eq!(
        f.get(A).await.unwrap().unwrap_err(),
        TokenError::ShortLifetime
    );
    f.server.no_more().await;
}

#[tokio::test]
async fn short_positive_lifetime_never_gets_extended_by_the_refresh_cooldown() {
    let mut f = Fixture::new(1).await;
    let old = f.issue(A, TOKEN_A, 32).await;
    f.at(1);
    assert_eq!(f.tokens.token_for_request(id(A), &old), Ok(TOKEN_A));
    f.at(2);
    assert_eq!(
        f.get(A).await.unwrap().unwrap_err(),
        TokenError::ShortLifetime
    );
    assert_eq!(
        f.tokens.token_for_request(id(A), &old),
        Err(TokenError::UnusableLease)
    );
    f.server.no_more().await;
    f.at(10);
    let pending = f.get(A);
    let call = f.server.next().await;
    f.at(12);
    call.token(TOKEN_A, 32);
    assert_eq!(
        pending.await.unwrap().unwrap_err(),
        TokenError::ShortLifetime
    );
}

#[tokio::test]
async fn same_value_rejection_is_fenced_but_late_other_value_does_not_evict_current() {
    let mut f = Fixture::new(1).await;
    let first = f.issue(A, TOKEN_A, 150).await;
    f.at(10);
    f.get(A).await.unwrap().unwrap();
    let refresh = f.server.next().await;
    f.tokens.reject(id(A), &first);
    assert_eq!(
        f.tokens.token_for_request(id(A), &first),
        Err(TokenError::UnusableLease)
    );
    let waiting = f.get(A);
    refresh.token(TOKEN_A, 130);
    assert_eq!(
        waiting.await.unwrap().unwrap_err(),
        TokenError::RejectedToken
    );
    assert_eq!(
        f.get(A).await.unwrap().unwrap_err(),
        TokenError::RejectedToken
    );
    f.server.no_more().await;
    f.at(20);
    let second = f.issue(A, TOKEN_B, 150).await;
    f.tokens.reject(id(A), &first);
    assert_eq!(f.tokens.token_for_request(id(A), &second), Ok(TOKEN_B));
    f.at(30);
    f.get(A).await.unwrap().unwrap();
    f.server.next().await.token(TOKEN_B, 140);
    f.settled(A).await;
    assert_eq!(f.tokens.token_for_request(id(A), &second), Ok(TOKEN_B));
    f.tokens.reject(id(B), &second);
    assert_eq!(f.tokens.token_for_request(id(A), &second), Ok(TOKEN_B));
    f.tokens.reject(id(A), &second);
    assert_eq!(
        f.tokens.token_for_request(id(A), &second),
        Err(TokenError::UnusableLease)
    );
}

#[tokio::test]
async fn refresh_concurrency_limit_and_upstream_timeout_have_separate_backoffs() {
    let mut f = Fixture::with_budget(1, Duration::from_millis(150)).await;
    let a = f.get(A);
    let held = f.server.next().await;
    assert_eq!(f.get(B).await.unwrap().unwrap_err(), TokenError::Saturated);
    assert_eq!(a.await.unwrap().unwrap_err(), TokenError::Timeout);
    drop(held);
    assert_eq!(f.get(A).await.unwrap().unwrap_err(), TokenError::Timeout);
    assert_eq!(f.get(B).await.unwrap().unwrap_err(), TokenError::Saturated);
    f.server.no_more().await;
    f.at(1);
    f.issue(B, TOKEN_B, 7200).await;
    assert_eq!(f.get(A).await.unwrap().unwrap_err(), TokenError::Timeout);
    f.at(2);
    f.issue(A, TOKEN_A, 7200).await;
    f.server.no_more().await;
}

#[tokio::test]
async fn daily_limit_blocks_refresh_for_the_app_until_the_backoff_boundary() {
    let mut f = Fixture::new(2).await;
    let a = f.get(A);
    f.server
        .next()
        .await
        .respond(StatusCode::OK, r#"{"errcode":45009}"#);
    assert_eq!(a.await.unwrap().unwrap_err(), TokenError::DailyQuota);
    f.at(86399);
    assert_eq!(f.get(A).await.unwrap().unwrap_err(), TokenError::DailyQuota);
    f.issue(B, TOKEN_B, 7200).await;
    f.at(86400);
    f.issue(A, TOKEN_A, 7200).await;
}

#[tokio::test]
async fn stable_protocol_rejects_http_and_invalid_json_without_echoing_details() {
    let mut server = Server::start().await;
    let client = server.client();
    let creds = credentials("synthetic-app-a", SECRET_A);
    let secret_error = format!(r#"{{"errcode":40125,"errmsg":"{SECRET_A} {TOKEN_A}"}}"#);
    for (status, body, expected) in [
        (429, "untrusted".to_owned(), TokenError::Throttled),
        (503, "untrusted".to_owned(), TokenError::Busy),
        (403, "untrusted".to_owned(), TokenError::UnexpectedUpstream),
        (200, secret_error, TokenError::Configuration),
        (200, r#"{"errcode":-1}"#.into(), TokenError::Busy),
        (200, r#"{"errcode":45011}"#.into(), TokenError::Throttled),
        (
            200,
            r#"{"errcode":66666,"access_token":"x","expires_in":100}"#.into(),
            TokenError::UnexpectedUpstream,
        ),
        (200, r#"[0,"x",60]"#.into(), TokenError::Malformed),
        (
            200,
            r#"{"access_token":"x","expires_in":0}"#.into(),
            TokenError::Malformed,
        ),
        (
            200,
            r#"{"access_token":"x","expires_in":1.5}"#.into(),
            TokenError::Malformed,
        ),
        (
            200,
            r#"{"access_token":"x","expires_in":-1}"#.into(),
            TokenError::Malformed,
        ),
        (
            200,
            r#"{"access_token":"bad token","expires_in":7200}"#.into(),
            TokenError::Malformed,
        ),
        (
            200,
            r#"{"access_token":"x","access_token":"y","expires_in":7200}"#.into(),
            TokenError::Malformed,
        ),
        (200, "x".repeat(8193), TokenError::Malformed),
    ] {
        let (result, ()) = tokio::join!(client.fetch(&creds, Instant::now() + BUDGET), async {
            server
                .next()
                .await
                .respond(StatusCode::from_u16(status).unwrap(), body);
        });
        let Err(error) = result else {
            panic!("坏响应被接受")
        };
        assert_eq!(error, expected);
        let output = format!("{error:?} {error}");
        assert!(
            !output.contains(SECRET_A)
                && !output.contains(TOKEN_A)
                && !output.contains("untrusted")
        );
    }
    let production = AppAccessTokens::new(HashMap::new(), BUDGET).unwrap();
    let (_, url) = production.refresh.stable.outbound_fixture();
    assert_eq!(
        url.as_str(),
        "https://api.weixin.qq.com/cgi-bin/stable_token"
    );
    let (_, plain_url) = production.refresh.plain.outbound_fixture();
    assert_eq!(
        plain_url.as_str(),
        "https://api.weixin.qq.com/cgi-bin/token"
    );
}

#[tokio::test]
async fn stable_response_stream_is_bounded_without_a_content_length() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = StableTokenClient::loopback(listener.local_addr().unwrap());
    let creds = credentials("synthetic-app-a", SECRET_A);
    let (result, ()) = tokio::join!(client.fetch(&creds, Instant::now() + BUDGET), async {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0; 1024];
        assert!(stream.read(&mut request).await.unwrap() > 0);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2001\r\n")
            .await
            .unwrap();
        stream.write_all(&[b'x'; 8193]).await.unwrap();
        let _ = stream.write_all(b"\r\n0\r\n\r\n").await;
    });
    assert!(matches!(result, Err(TokenError::Malformed)));
}

#[tokio::test]
async fn stable_token_never_follows_a_redirect_and_lease_debug_is_redacted() {
    let mut f = Fixture::new(1).await;
    let pending = f.get(A);
    f.server
        .next()
        .await
        .reply
        .send(
            (
                StatusCode::TEMPORARY_REDIRECT,
                [(
                    "location",
                    format!("http://{}/cgi-bin/stable_token", f.server.addr),
                )],
                "",
            )
                .into_response(),
        )
        .unwrap();
    // 重定向按 `UnexpectedUpstream` 处理，随后同样换普通端点；这里直接
    // 返回普通端点凭证，证明发现端点不可用时仍在同一轮内回退。
    let fallback = f.server.next().await;
    fallback.assert_plain_credentials("synthetic-app-a", SECRET_A);
    fallback.token(TOKEN_A, 7200);
    let lease = pending.await.unwrap().unwrap();
    assert_eq!(f.tokens.token_for_request(id(A), &lease), Ok(TOKEN_A));
    f.server.no_more().await;
    assert_eq!(format!("{lease:?}"), "AccessTokenLease { .. }");
}

#[tokio::test]
async fn outbound_once_distinguishes_no_send_rejection_and_unknown_after_receipt() {
    let server = Server::start().await;
    let transport = server.client();
    let (client, _) = transport.outbound_fixture();
    for (wire, expected) in [
        (
            Some(
                "HTTP/1.1 200 OK\r\nContent-Length: 17\r\nConnection: close\r\n\r\n{\"errcode\":40014}",
            ),
            OutboundFailure::Rejected,
        ),
        (
            Some(
                "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            ),
            OutboundFailure::Unknown,
        ),
        (None, OutboundFailure::Unknown),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!(
            "http://{}/synthetic-side-effect",
            listener.local_addr().unwrap()
        );
        let build = || client.post(&endpoint).build().unwrap();
        assert_eq!(
            send_once(client, build(), Instant::now())
                .await
                .unwrap_err(),
            OutboundFailure::NotSent
        );
        assert!(
            timeout(Duration::from_millis(20), listener.accept())
                .await
                .is_err()
        );
        let (result, ()) = tokio::join!(
            async {
                match send_once(client, build(), Instant::now() + BUDGET).await {
                    Ok(response) if response.status().is_success() => {
                        let bytes = response.bytes().await.unwrap();
                        let body: Value = serde_json::from_slice(&bytes).unwrap();
                        assert_eq!(body["errcode"], 40014);
                        OutboundFailure::Rejected
                    }
                    Ok(_) => OutboundFailure::Unknown,
                    Err(error) => error,
                }
            },
            async {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(stream.read_u8().await.unwrap());
                }
                assert!(request.starts_with(b"POST /synthetic-side-effect HTTP/1.1\r\n"));
                if let Some(wire) = wire {
                    stream.write_all(wire.as_bytes()).await.unwrap();
                }
                drop(stream);
                assert!(
                    timeout(Duration::from_millis(30), listener.accept())
                        .await
                        .is_err()
                );
            }
        );
        assert_eq!(result, expected);
    }
}

#[tokio::test]
async fn non_idempotent_request_timeout_after_receipt_is_unknown_and_not_retried() {
    let mut server = Server::start().await;
    let transport = server.client();
    let (client, url) = transport.outbound_fixture();
    let request = client.post(url).build().unwrap();
    let (result, ()) = tokio::join!(
        send_once(client, request, Instant::now() + Duration::from_millis(150)),
        async {
            let request = server.next().await;
            sleep(Duration::from_millis(170)).await;
            drop(request);
            server.no_more().await;
        }
    );
    assert_eq!(result.unwrap_err(), OutboundFailure::UnknownTimeout);
}

#[tokio::test]
async fn stable_endpoint_success_never_touches_the_plain_endpoint() {
    let mut f = Fixture::new(1).await;
    let pending = f.get(A);
    let call = f.server.next().await;
    call.assert_credentials("synthetic-app-a", SECRET_A);
    call.token(TOKEN_A, 7200);
    assert_eq!(
        f.tokens
            .token_for_request(id(A), &pending.await.unwrap().unwrap()),
        Ok(TOKEN_A)
    );
    f.server.no_more().await;
}

#[tokio::test]
async fn stable_configuration_rejection_falls_back_to_plain_and_stays_there() {
    let mut f = Fixture::new(1).await;
    let pending = f.get(A);
    // 真实环境里部分 AppID 对 stable_token 返回 40125，但同一 secret 的
    // 普通端点可用；缓存应回退而不是把整个应用判成无凭证。
    f.server.next().await.respond(
        StatusCode::OK,
        r#"{"errcode":40125,"errmsg":"invalid appsecret"}"#,
    );
    let fallback = f.server.next().await;
    fallback.assert_plain_credentials("synthetic-app-a", SECRET_A);
    // 短 TTL 让第二轮确实触发刷新，同时仍越过安全余量。
    fallback.token(TOKEN_A, 200);
    assert_eq!(
        f.tokens
            .token_for_request(id(A), &pending.await.unwrap().unwrap()),
        Ok(TOKEN_A)
    );

    // 已确认稳定端点不可用：到期刷新直接走普通端点，不再重试稳定端点。
    // 越过安全余量与到期点，此时 `get` 必须等待新凭证而不是返回旧租约。
    f.at(176);
    let refreshed = f.get(A);
    let plain = f.server.next().await;
    plain.assert_plain_credentials("synthetic-app-a", SECRET_A);
    plain.token(TOKEN_B, 7200);
    assert_eq!(
        f.tokens
            .token_for_request(id(A), &refreshed.await.unwrap().unwrap()),
        Ok(TOKEN_B)
    );
    f.server.no_more().await;
}

#[tokio::test]
async fn transient_plain_failure_does_not_pin_the_app_to_the_plain_endpoint() {
    let mut f = Fixture::new(1).await;
    let pending = f.get(A);
    // 稳定端点未知上游时同轮回退；普通端点瞬时失败不应把应用永久钉住，
    // 只有 `Configuration` 才构成「该 AppID 不支持稳定端点」。
    f.server
        .next()
        .await
        .respond(StatusCode::OK, r#"{"errcode":66666}"#);
    f.server
        .next()
        .await
        .respond(StatusCode::TOO_MANY_REQUESTS, "synthetic-sensitive-error");
    assert_eq!(pending.await.unwrap().unwrap_err(), TokenError::Throttled);

    f.at(60);
    let retried = f.get(A);
    let stable = f.server.next().await;
    stable.assert_credentials("synthetic-app-a", SECRET_A);
    stable.token(TOKEN_A, 7200);
    assert_eq!(
        f.tokens
            .token_for_request(id(A), &retried.await.unwrap().unwrap()),
        Ok(TOKEN_A)
    );
    f.server.no_more().await;
}

#[tokio::test]
async fn both_endpoints_failing_surfaces_the_plain_error_and_recovers() {
    let mut f = Fixture::new(1).await;
    let pending = f.get(A);
    f.server
        .next()
        .await
        .respond(StatusCode::OK, r#"{"errcode":40125}"#);
    f.server.next().await.respond(
        StatusCode::OK,
        r#"{"errcode":40125,"errmsg":"invalid appsecret"}"#,
    );
    assert_eq!(
        pending.await.unwrap().unwrap_err(),
        TokenError::Configuration
    );

    // 退避结束后仍从普通端点恢复，说明回退决定在失败后保留。
    f.at(60);
    let recovered = f.get(A);
    let plain = f.server.next().await;
    plain.assert_plain_credentials("synthetic-app-a", SECRET_A);
    plain.token(TOKEN_A, 7200);
    assert_eq!(
        f.tokens
            .token_for_request(id(A), &recovered.await.unwrap().unwrap()),
        Ok(TOKEN_A)
    );
    f.server.no_more().await;
}

#[tokio::test]
async fn transient_stable_failure_does_not_switch_away_from_the_stable_endpoint() {
    let mut f = Fixture::new(1).await;
    let pending = f.get(A);
    // 429 属于同一主机的共同条件，换端点只会放大请求量；仍用稳定端点。
    f.server
        .next()
        .await
        .respond(StatusCode::TOO_MANY_REQUESTS, "synthetic-sensitive-error");
    assert_eq!(pending.await.unwrap().unwrap_err(), TokenError::Throttled);
    f.server.no_more().await;

    f.at(60);
    let retried = f.get(A);
    let stable = f.server.next().await;
    stable.assert_credentials("synthetic-app-a", SECRET_A);
    stable.token(TOKEN_A, 7200);
    assert_eq!(
        f.tokens
            .token_for_request(id(A), &retried.await.unwrap().unwrap()),
        Ok(TOKEN_A)
    );
    f.server.no_more().await;
}
