use std::{collections::BTreeMap, net::SocketAddr};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    task::JoinHandle,
    time::sleep,
};

use super::*;

const APP_A: &str = "app-a";
const APP_B: &str = "app-b";
const SECRET_A: &str = "secret-a+/%&";
const SECRET_B: &str = "secret-b#?=";
const CODE_A: &str = "code-a+/%&中文";
const CODE_B: &str = "code-b#?=";
const OPEN_ID: &str = "private-open-id";
const SESSION_KEY: &str = "private-session-key";
const UNION_ID: &str = "private-union-id";
const SUCCESS: &str = r#"{"openid":"private-open-id","session_key":"private-session-key","unionid":"private-union-id"}"#;

#[derive(Clone)]
struct Reply {
    parts: Vec<(Duration, Vec<u8>)>,
}

impl Reply {
    fn content(status: u16, body: impl AsRef<[u8]>) -> Self {
        let body = body.as_ref();
        let mut message = format!(
            "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        message.extend_from_slice(body);
        Self::raw(message)
    }

    fn raw(message: impl Into<Vec<u8>>) -> Self {
        Self {
            parts: vec![(Duration::ZERO, message.into())],
        }
    }

    fn delay(mut self, delay: Duration) -> Self {
        self.parts[0].0 = delay;
        self
    }
}

struct Stub {
    address: SocketAddr,
    requests: mpsc::UnboundedReceiver<String>,
    task: JoinHandle<()>,
}

impl Stub {
    async fn start(reply: Reply) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (sender, requests) = mpsc::unbounded_channel();
        let task = tokio::spawn(async move {
            let mut connections = tokio::task::JoinSet::new();
            loop {
                let (socket, _) = listener.accept().await.unwrap();
                connections.spawn(serve(socket, sender.clone(), reply.clone()));
            }
        });
        Self {
            address,
            requests,
            task,
        }
    }

    fn endpoint(&self) -> String {
        format!("http://{}/sns/jscode2session", self.address)
    }

    fn client(&self, budget: Duration) -> WechatClient {
        WechatClient::build(&self.endpoint(), budget, false).unwrap()
    }

    async fn next_request(&mut self) -> String {
        timeout(DEFAULT_EXCHANGE_TIMEOUT, self.requests.recv())
            .await
            .expect("未收到回环请求")
            .unwrap()
    }

    async fn assert_no_more_requests(&mut self) {
        assert!(
            timeout(Duration::from_millis(25), self.requests.recv())
                .await
                .is_err(),
            "替身收到额外请求"
        );
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn serve(mut socket: TcpStream, requests: mpsc::UnboundedSender<String>, reply: Reply) {
    let mut request = Vec::new();
    let mut read = [0; 1024];
    while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
        let Ok(size) = socket.read(&mut read).await else {
            return;
        };
        if size == 0 {
            return;
        }
        request.extend_from_slice(&read[..size]);
        assert!(request.len() <= 4096);
    }
    if requests.send(String::from_utf8(request).unwrap()).is_err() {
        return;
    }
    for (delay, part) in reply.parts {
        if !delay.is_zero() {
            sleep(delay).await;
        }
        if socket.write_all(&part).await.is_err() {
            return;
        }
    }
}

fn credentials() -> WechatCredentials {
    WechatCredentials::new(APP_A.to_owned(), SECRET_A.to_owned())
}

struct FakeSecrets;

impl SecretReader for FakeSecrets {
    fn read(&self, name: &str) -> Result<String, SecretReadError> {
        match name {
            "APP_A_SECRET" => Ok(SECRET_A.into()),
            "APP_B_SECRET" => Ok(SECRET_B.into()),
            _ => Err(SecretReadError),
        }
    }
}

#[tokio::test]
async fn sends_only_each_apps_own_credentials_and_code() {
    let mut stub = Stub::start(Reply::content(200, SUCCESS)).await;
    let client = stub.client(DEFAULT_EXCHANGE_TIMEOUT);
    let exchange: &dyn CodeSessionExchange = &client;
    let secrets: &dyn SecretReader = &FakeSecrets;

    for (app_id, name, secret, code) in [
        (APP_A, "APP_A_SECRET", SECRET_A, CODE_A),
        (APP_B, "APP_B_SECRET", SECRET_B, CODE_B),
    ] {
        let credentials = WechatCredentials::new(app_id.into(), secrets.read(name).unwrap());
        let session = exchange.exchange(&credentials, code).await.unwrap();
        assert_eq!(session.open_id(), OPEN_ID);
        assert_redacted(&format!("{credentials:#?} {session:#?}"));

        let request = stub.next_request().await;
        let mut parts = request.lines().next().unwrap().split_ascii_whitespace();
        assert_eq!(parts.next(), Some("GET"));
        let url = Url::parse(&format!("http://{}{}", stub.address, parts.next().unwrap())).unwrap();
        assert_eq!(url.path(), "/sns/jscode2session");
        let query: Vec<_> = url.query_pairs().collect();
        assert_eq!(query.len(), 4);
        assert_eq!(
            query
                .iter()
                .map(|(key, val)| (key.as_ref(), val.as_ref()))
                .collect::<BTreeMap<_, _>>(),
            BTreeMap::from([
                ("appid", app_id),
                ("secret", secret),
                ("js_code", code),
                ("grant_type", "authorization_code"),
            ])
        );
        assert_eq!(parts.next(), Some("HTTP/1.1"));
        assert!(parts.next().is_none());
    }
    stub.assert_no_more_requests().await;
}

#[test]
fn production_endpoint_is_fixed_and_errors_have_no_sources() {
    let client = WechatClient::new(DEFAULT_EXCHANGE_TIMEOUT).unwrap();
    assert_eq!(
        client.endpoint.as_str(),
        "https://api.weixin.qq.com/sns/jscode2session"
    );
    assert_eq!(client.budget, Duration::from_secs(2));
    let error = EnvSecretReader.read("invalid=secret-name").unwrap_err();
    assert!(error.source().is_none());
    assert!(!format!("{error:?} {error}").contains("invalid=secret-name"));
    let Err(error) =
        WechatClient::build("not-a-url?secret=secret-a", DEFAULT_EXCHANGE_TIMEOUT, true)
    else {
        panic!("非法 URL 已通过验证");
    };
    assert!(error.source().is_none());
    assert_redacted(&format!("{error:?} {error}"));
}

fn assert_redacted(output: &str) {
    for sensitive in [
        APP_A,
        APP_B,
        "secret-a",
        "secret-b",
        "code-a",
        "code-b",
        OPEN_ID,
        SESSION_KEY,
        UNION_ID,
        "/sns/jscode2session",
        "http://",
        "https://",
        "40029",
    ] {
        assert!(!output.contains(sensitive), "调试或错误输出含敏感字段");
    }
}

async fn expect_error(reply: Reply, budget: Duration, expected: ExchangeError) {
    let mut stub = Stub::start(reply).await;
    let error = stub
        .client(budget)
        .exchange(&credentials(), CODE_A)
        .await
        .unwrap_err();
    assert_eq!(error, expected);
    assert!(error.source().is_none());
    assert_redacted(&format!("{error:?} {error}"));
    assert!(
        stub.next_request()
            .await
            .starts_with("GET /sns/jscode2session?")
    );
    stub.assert_no_more_requests().await;
}

#[tokio::test]
async fn classifies_wechat_codes_without_retrying() {
    use ExchangeError::*;
    for (code, expected) in [
        (40029, InvalidCode),
        (40226, Blocked),
        (45011, Throttled),
        (-1, Busy),
        (49999, UnexpectedUpstream),
    ] {
        let body = format!(
            r#"{{"errcode":{code},"errmsg":"{OPEN_ID} {SESSION_KEY} {UNION_ID} {CODE_A} {SECRET_A}"}}"#
        );
        expect_error(
            Reply::content(200, body),
            DEFAULT_EXCHANGE_TIMEOUT,
            expected,
        )
        .await;
    }
}

#[tokio::test]
async fn http_status_takes_precedence_over_body() {
    use ExchangeError::*;
    for (status, expected) in [
        (429, Throttled),
        (500, Busy),
        (503, Busy),
        (400, UnexpectedUpstream),
        (408, UnexpectedUpstream),
    ] {
        expect_error(
            Reply::content(status, r#"{"errcode":40029}"#),
            DEFAULT_EXCHANGE_TIMEOUT,
            expected,
        )
        .await;
    }
    expect_error(Reply::content(204, ""), DEFAULT_EXCHANGE_TIMEOUT, Malformed).await;
}

#[tokio::test]
async fn redirect_does_not_send_credentials_to_another_endpoint() {
    let mut destination = Stub::start(Reply::content(200, SUCCESS)).await;
    let redirect = Reply::raw(format!(
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: {}?secret={SECRET_A}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        destination.endpoint()
    ));
    expect_error(
        redirect,
        DEFAULT_EXCHANGE_TIMEOUT,
        ExchangeError::UnexpectedUpstream,
    )
    .await;
    destination.assert_no_more_requests().await;
}

#[tokio::test]
async fn times_out_before_headers_or_during_body_without_resending() {
    let budget = Duration::from_millis(150);
    let delay = Duration::from_secs(3);
    expect_error(
        Reply::content(200, SUCCESS).delay(delay),
        budget,
        ExchangeError::Timeout,
    )
    .await;
    let partial_body = Reply {
        parts: vec![
            (
                Duration::ZERO,
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{{",
                    SUCCESS.len()
                )
                .into_bytes(),
            ),
            (delay, SUCCESS.as_bytes()[1..].to_vec()),
        ],
    };
    expect_error(partial_body, budget, ExchangeError::Timeout).await;
}

#[tokio::test]
async fn uncertain_transport_does_not_resend() {
    expect_error(
        Reply { parts: vec![] },
        DEFAULT_EXCHANGE_TIMEOUT,
        ExchangeError::Transport,
    )
    .await;
    expect_error(
        Reply::raw("HTTP/1.1 200 OK\r\nContent-Length: 1024\r\nConnection: close\r\n\r\n{"),
        DEFAULT_EXCHANGE_TIMEOUT,
        ExchangeError::Transport,
    )
    .await;
}

#[tokio::test]
async fn rejects_malformed_response_and_does_not_resend() {
    for body in [
        "{",
        r#"[0,"id","key"]"#,
        r#"{"errcode":null,"openid":"id","session_key":"key"}"#,
        r#"{"errcode":"40029"}"#,
        r#"{"errcode":0.0,"openid":"id","session_key":"key"}"#,
        r#"{"errcode":0,"errcode":40029,"openid":"id","session_key":"key"}"#,
        r#"{"openid":"","session_key":"key"}"#,
        r#"{"openid":"id\tid","session_key":"key"}"#,
        r#"{"openid":"id\u0007","session_key":"key"}"#,
        r#"{"openid":123,"session_key":"key"}"#,
        r#"{"session_key":"key"}"#,
        r#"{"openid":"id"}"#,
        r#"{"openid":"id","session_key":null}"#,
        r#"{"openid":"id","session_key":{}}"#,
        r#"{"openid":"id","session_key":" "}"#,
        r#"{"openid":"id","session_key":"k\u0000"}"#,
    ] {
        expect_error(
            Reply::content(200, body),
            DEFAULT_EXCHANGE_TIMEOUT,
            ExchangeError::Malformed,
        )
        .await;
    }
}

#[tokio::test]
async fn caps_fixed_length_and_chunked_bodies() {
    let mut body = Vec::from(SUCCESS.as_bytes());
    body.resize(MAX_RESPONSE_BYTES, b' ');
    let mut stub = Stub::start(Reply::content(200, &body)).await;
    let session = stub
        .client(DEFAULT_EXCHANGE_TIMEOUT)
        .exchange(&credentials(), CODE_A)
        .await
        .unwrap();
    assert_eq!(session.open_id(), OPEN_ID);
    stub.next_request().await;
    stub.assert_no_more_requests().await;

    body.push(b' ');
    expect_error(
        Reply::content(200, &body),
        DEFAULT_EXCHANGE_TIMEOUT,
        ExchangeError::Malformed,
    )
    .await;
    let mut chunked = format!(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n",
        body.len() - 1,
    )
    .into_bytes();
    chunked.extend_from_slice(&body[..MAX_RESPONSE_BYTES]);
    chunked.extend_from_slice(b"\r\n1\r\n \r\n0\r\n\r\n");
    expect_error(
        Reply::raw(chunked),
        DEFAULT_EXCHANGE_TIMEOUT,
        ExchangeError::Malformed,
    )
    .await;
}

#[test]
fn integer_zero_and_omitted_unused_fields_are_allowed() {
    assert_eq!(
        decode_response(
            br#"{"errcode":0,"openid":"id","session_key":"key","unionid":123,"errmsg":null}"#
        )
        .unwrap()
        .open_id(),
        "id"
    );
    assert_eq!(
        CodeSession::new("id\u{a0}".to_owned()),
        Err(ExchangeError::Malformed)
    );
}
