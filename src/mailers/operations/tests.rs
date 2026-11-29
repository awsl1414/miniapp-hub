use std::{
    collections::HashMap,
    io::{self, Write},
    sync::{Arc, Mutex},
};

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::timeout,
};

use super::*;
use crate::{
    integrations::wechat::SecretReadError,
    platform::notifications::templates::{EnvironmentLabel, Event},
};

const FROM: &str = "ops-sender@example.invalid";
const TO: &str = "sink+smtp@example.invalid";
const USER: &str = "smtp-user-sentinel";
const PASSWORD: &str = "smtp-password-sentinel";
const RESPONSE_SENTINEL: &str = "smtp-response-sentinel";

fn fixture_message() -> Message {
    Message::render(Event::ConfigSmoke, &EnvironmentLabel::new("test").unwrap()).unwrap()
}

fn settings(port: u16, tls: &str) -> serde_json::Value {
    serde_json::json!({
        "host_env": "HOST", "port": port, "tls": tls, "user_env": "USER",
        "password_env": "PASSWORD", "from_env": "FROM", "to_env": "TO",
    })
}

struct Secrets(HashMap<&'static str, &'static str>);

impl Secrets {
    fn fixture(host: &'static str) -> Self {
        Self(HashMap::from([
            ("HOST", host),
            ("FROM", FROM),
            ("TO", TO),
            ("USER", USER),
            ("PASSWORD", PASSWORD),
        ]))
    }
}

impl SecretReader for Secrets {
    fn read(&self, name: &str) -> Result<String, SecretReadError> {
        self.0
            .get(name)
            .map(|v| (*v).to_string())
            .ok_or(SecretReadError)
    }
}

#[test]
fn settings_require_explicit_tls_port_and_secret_references() {
    for mode in ["implicit", "starttls"] {
        let settings: SmtpSettings = serde_json::from_value(settings(587, mode)).unwrap();
        assert!(Operations::prepare(&settings, &Secrets::fixture("smtp.example.invalid")).is_ok());
    }
    for value in [
        settings(0, "implicit"),
        settings(587, "none"),
        settings(587, "opportunistic"),
    ] {
        assert!(serde_json::from_value::<SmtpSettings>(value).is_err());
    }
    for (field, value) in [
        ("host_env", "not a reference"),
        ("secure", "true"),
        ("host", "smtp.example.invalid"),
    ] {
        let mut raw = settings(587, "starttls");
        raw[field] = serde_json::json!(value);
        assert!(serde_json::from_value::<SmtpSettings>(raw).is_err());
    }
}

#[test]
fn prepares_one_ascii_bare_mailbox_per_header_and_rejects_unusable_values() {
    let settings: SmtpSettings = serde_json::from_value(settings(465, "implicit")).unwrap();
    let cases = [
        ("TO", "one@example.invalid,two@example.invalid"),
        ("TO", "A <one@example.invalid>"),
        ("TO", "one@example.invalid\r\nBcc: bad@example.invalid"),
        ("TO", "收件人@example.invalid"),
        ("TO", "\"one\"@example.invalid"),
        ("TO", "one..two@example.invalid"),
        ("FROM", "one@example.invalid "),
        ("HOST", "smtp.example.invalid:465"),
        ("HOST", "https://relay.example.invalid"),
        ("PASSWORD", "secret\r\n"),
    ];
    for (field, value) in cases {
        let mut secrets = Secrets::fixture("smtp.example.invalid");
        secrets.0.insert(field, value);
        assert_eq!(
            Operations::prepare(&settings, &secrets).err(),
            Some(SetupError::InvalidValue)
        );
    }
    let mut secrets = Secrets::fixture("smtp.example.invalid");
    secrets.0.remove("FROM");
    assert_eq!(
        Operations::prepare(&settings, &secrets).err(),
        Some(SetupError::MissingValue)
    );
}

#[tokio::test]
async fn stub_verifies_alternative_parts_and_fixed_envelope() {
    assert_eq!(
        plain_html("<a>&\n会"),
        "<html><body><pre>&lt;a&gt;&amp;\n会</pre></body></html>"
    );
    let operations = Operations {
        sender: EmailSender::stub(),
        from: FROM.into(),
        to: TO.into(),
    };
    let message = fixture_message();
    let email = operations.email(&message);
    assert_eq!(email.from.as_deref(), Some(FROM));
    assert_eq!(email.to, TO);
    assert_eq!(email.subject, message.title());
    assert_eq!(email.text, message.body());
    assert!(email.html.contains(message.body()));
    assert!(email.bcc.is_none() && email.cc.is_none() && email.reply_to.is_none());
    assert_eq!(operations.send(&message).await, Delivery::Accepted);
    let deliveries = operations.sender.deliveries();
    assert_eq!(deliveries.count, 1);
    let wire = &deliveries.messages[0];
    assert!(wire.contains(&format!("From: {FROM}\r\n")));
    assert!(wire.contains(&format!("To: {TO}\r\n")));
    let wire = wire.to_ascii_lowercase();
    assert!(wire.contains("subject: [test][platform] =?utf-8?"));
    assert!(wire.contains("multipart/alternative"));
    assert!(wire.contains("text/plain; charset=utf-8"));
    assert!(wire.contains("text/html; charset=utf-8"));
}

#[derive(Clone, Copy)]
enum Ack {
    Reply(&'static str),
    Disconnect,
    Stall,
}

async fn read_line(stream: &mut BufReader<TcpStream>) -> Option<String> {
    let mut line = String::new();
    (stream.read_line(&mut line).await.unwrap() != 0).then_some(line)
}

async fn reply(stream: &mut BufReader<TcpStream>, response: &str) {
    stream.write_all(response.as_bytes()).await.unwrap();
}

async fn serve_message(listener: TcpListener, ack: Ack) {
    let (stream, _) = listener.accept().await.unwrap();
    let mut stream = BufReader::new(stream);
    reply(&mut stream, "220 relay.example.invalid ESMTP\r\n").await;
    assert!(read_line(&mut stream).await.unwrap().starts_with("EHLO "));
    reply(
        &mut stream,
        "250-relay.example.invalid\r\n250 AUTH PLAIN\r\n",
    )
    .await;
    let auth = read_line(&mut stream).await.unwrap();
    assert!(auth.starts_with("AUTH PLAIN "));
    reply(&mut stream, "235 synthetic auth accepted\r\n").await;
    assert_eq!(
        read_line(&mut stream).await.unwrap(),
        format!("MAIL FROM:<{FROM}>\r\n")
    );
    reply(&mut stream, "250 sender accepted\r\n").await;
    assert_eq!(
        read_line(&mut stream).await.unwrap(),
        format!("RCPT TO:<{TO}>\r\n")
    );
    reply(&mut stream, "250 recipient accepted\r\n").await;
    assert_eq!(read_line(&mut stream).await.as_deref(), Some("DATA\r\n"));
    reply(&mut stream, "354 finish with dot\r\n").await;
    let mut data = String::new();
    loop {
        let line = read_line(&mut stream).await.unwrap();
        if line == ".\r\n" {
            break;
        }
        data.push_str(&line);
    }
    assert!(data.contains("multipart/alternative"));
    match ack {
        Ack::Reply(response) => {
            reply(&mut stream, response).await;
            if let Some(command) = read_line(&mut stream).await {
                assert_eq!(command, "QUIT\r\n");
                reply(&mut stream, "221 closing\r\n").await;
            }
        }
        Ack::Stall => assert!(read_line(&mut stream).await.is_none()),
        Ack::Disconnect => (),
    }
    assert!(
        timeout(Duration::from_millis(25), listener.accept())
            .await
            .is_err()
    );
}

async fn loopback_delivery(ack: Ack) -> Delivery {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = SmtpMailer {
        enable: true,
        host: "127.0.0.1".into(),
        port,
        secure: false,
        tls: Some(MailerTls::None),
        auth: Some(MailerAuth {
            user: USER.into(),
            password: PASSWORD.into(),
        }),
        hello_name: Some("fixture.example.invalid".into()),
    };
    let operations = Operations {
        sender: smtp_sender(&config).unwrap(),
        from: FROM.into(),
        to: TO.into(),
    };
    let message = fixture_message();
    let (delivery, ()) = timeout(Duration::from_secs(3), async {
        tokio::join!(
            operations.send_with_budget(&message, Duration::from_millis(300)),
            serve_message(listener, ack)
        )
    })
    .await
    .unwrap();
    delivery
}

#[tokio::test]
async fn maps_smtp_final_ack_rejections_and_incomplete_post_data_results() {
    for (ack, expected) in [
        (
            Ack::Reply("250 smtp-response-sentinel\r\n"),
            Delivery::Accepted,
        ),
        (
            Ack::Reply("450 smtp-response-sentinel\r\n"),
            Delivery::TemporaryRejected,
        ),
        (
            Ack::Reply("550 smtp-response-sentinel\r\n"),
            Delivery::PermanentFailure,
        ),
        (
            Ack::Reply("354 smtp-response-sentinel\r\n"),
            Delivery::Unknown,
        ),
        (Ack::Disconnect, Delivery::Unknown),
        (Ack::Stall, Delivery::Unknown),
    ] {
        assert_eq!(loopback_delivery(ack).await, expected);
    }
}

#[tokio::test]
async fn starttls_never_falls_back_to_plain_auth_or_envelope() {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let settings =
        serde_json::from_value(settings(listener.local_addr().unwrap().port(), "starttls"))
            .unwrap();
    let operations = Operations::prepare(&settings, &Secrets::fixture("127.0.0.1")).unwrap();
    let server = async {
        let (stream, _) = listener.accept().await.unwrap();
        let mut stream = BufReader::new(stream);
        reply(&mut stream, "220 relay.example.invalid ESMTP\r\n").await;
        assert!(read_line(&mut stream).await.unwrap().starts_with("EHLO "));
        reply(
            &mut stream,
            "250-relay.example.invalid\r\n250 AUTH PLAIN\r\n",
        )
        .await;
        if let Some(command) = read_line(&mut stream).await {
            assert_eq!(command, "QUIT\r\n");
            reply(&mut stream, "221 closing\r\n").await;
            assert!(read_line(&mut stream).await.is_none());
        }
    };
    let message = fixture_message();
    let (outcome, ()) = timeout(Duration::from_secs(2), async {
        tokio::join!(operations.send(&message), server)
    })
    .await
    .unwrap();
    assert_eq!(outcome, Delivery::Unknown);
}

#[tokio::test]
async fn implicit_tls_sends_a_client_hello_before_any_smtp_command() {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let settings =
        serde_json::from_value(settings(listener.local_addr().unwrap().port(), "implicit"))
            .unwrap();
    let operations = Operations::prepare(&settings, &Secrets::fixture("127.0.0.1")).unwrap();
    let server = async {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut header = [0; 6];
        stream.read_exact(&mut header).await.unwrap();
        assert_eq!(&header[..2], &[0x16, 0x03]);
        assert_eq!(header[5], 0x01);
    };
    let message = fixture_message();
    let (outcome, ()) = timeout(Duration::from_secs(2), async {
        tokio::join!(operations.send(&message), server)
    })
    .await
    .unwrap();
    assert_eq!(outcome, Delivery::Unknown);
}

#[derive(Clone, Default)]
struct Logs(Arc<Mutex<Vec<u8>>>);

impl Write for Logs {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Write::write(&mut *self.0.lock().unwrap(), buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn smtp_diagnostics_do_not_escape_or_disable_other_async_logs() {
    let logs = Logs::default();
    let writer = logs.clone();
    let capture = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    async {
        let (failure, ()) = tokio::join!(
            loopback_delivery(Ack::Reply("550 smtp-response-sentinel\r\n")),
            async {
                tokio::task::yield_now().await;
                tracing::info!("sibling_event");
            }
        );
        assert_eq!(failure, Delivery::PermanentFailure);
        tracing::info!(?failure);
    }
    .with_subscriber(capture)
    .await;
    let raw = logs.0.lock().unwrap();
    let output = std::str::from_utf8(&raw).unwrap();
    assert!(output.contains("sibling_event"));
    assert!(output.contains("PermanentFailure"));
    let auth = format!("\0{USER}\0{PASSWORD}");
    let auth = base64::prelude::Engine::encode(&base64::prelude::BASE64_STANDARD, auth);
    let message = fixture_message();
    for sentinel in [
        FROM,
        TO,
        PASSWORD,
        USER,
        RESPONSE_SENTINEL,
        &auth,
        message.title(),
        message.body(),
    ] {
        assert!(!output.contains(sentinel));
    }
}
