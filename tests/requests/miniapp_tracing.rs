use std::{
    io::{self, Write},
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use axum::{Router, body::Bytes, http::HeaderMap, routing::post};
use loco_rs::{
    TestServer,
    app::Hooks,
    boot::{self, StartMode},
    environment::Environment,
    logger::LogLevel,
    testing::prelude::boot_test,
};
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    platform::auth::Dependencies,
    telemetry::build_subscriber,
};
use opentelemetry::trace::{SpanId, TraceId};
use opentelemetry_proto::tonic::{
    collector::trace::v1::{ExportTraceServiceRequest, ExportTraceServiceResponse},
    common::v1::any_value,
    trace::v1::{Span, span::SpanKind, status::StatusCode},
};
use prost::Message;
use sea_orm::ConnectionTrait;
use serde_json::{Value, json};
use serial_test::serial;
use sha2::{Digest, Sha256};
use tokio::{net::TcpListener, sync::mpsc, task::JoinHandle, time::timeout};
use tracing::instrument::WithSubscriber;

const LOGIN: &str = "/api/v1/apps/trace-app/sessions";
const ME: &str = "/api/v1/apps/trace-app/me";
const REVOKE: &str = "/api/v1/apps/trace-app/sessions/current";
const APP_ID: &str = "acf10000-0000-4000-8000-000000000001";
const WX_APP: &str = "sensitive-wechat-app";
const SECRET: &str = "sensitive-wechat-secret";
const OPEN_ID: &str = "sensitive-wechat-open-id";
const CODE: &str = "sensitive-login-code";
const TIMEOUT_CODE: &str = "sensitive-timeout-code";
const QUERY: &str = "sensitive-query-value";
const EXTERNAL_TRACE: &str = "01010101010101010101010101010101";
const EXTERNAL_PARENT: &str = "0202020202020202";
const WAIT: Duration = Duration::from_secs(10);

struct FakeSecrets;
impl SecretReader for FakeSecrets {
    fn read(&self, name: &str) -> Result<String, SecretReadError> {
        (name == "TRACE_WX_SECRET")
            .then(|| SECRET.into())
            .ok_or(SecretReadError)
    }
}

struct FakeExchange;
#[async_trait]
impl CodeSessionExchange for FakeExchange {
    async fn exchange(
        &self,
        credentials: &WechatCredentials,
        code: &str,
    ) -> Result<CodeSession, ExchangeError> {
        assert_eq!(credentials.app_id(), WX_APP);
        assert_eq!(credentials.secret(), SECRET);
        tracing::trace!(target: "reqwest::connect", code, "模拟底层请求诊断");
        if code == TIMEOUT_CODE {
            return timeout(Duration::from_millis(10), std::future::pending())
                .await
                .map_err(|_| ExchangeError::Timeout)?;
        }
        assert_eq!(code, CODE);
        CodeSession::new(OPEN_ID.into())
    }
}

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl LogBuffer {
    fn read(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

struct Collector {
    address: std::net::SocketAddr,
    batches: mpsc::UnboundedReceiver<Bytes>,
    task: JoinHandle<()>,
}

impl Collector {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (send, batches) = mpsc::unbounded_channel();
        let router = Router::new().route(
            "/v1/traces",
            post(move |headers: HeaderMap, bytes: Bytes| {
                let send = send.clone();
                async move {
                    assert_eq!(headers["content-type"], "application/x-protobuf");
                    send.send(bytes).unwrap();
                    (
                        [("content-type", "application/x-protobuf")],
                        ExportTraceServiceResponse::default().encode_to_vec(),
                    )
                }
            }),
        );
        let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Self {
            address,
            batches,
            task,
        }
    }

    fn endpoint(&self) -> String {
        format!("http://{}/v1/traces", self.address)
    }

    async fn trace(&mut self, id: TraceId, count: usize) -> (Vec<Span>, Vec<Bytes>) {
        timeout(WAIT, async {
            let mut spans: Vec<Span> = Vec::new();
            let mut batches = Vec::new();
            while spans
                .iter()
                .filter(|span| span.trace_id == id.to_bytes())
                .count()
                < count
            {
                let batch = self.batches.recv().await.unwrap();
                spans.extend(
                    ExportTraceServiceRequest::decode(batch.clone())
                        .unwrap()
                        .resource_spans
                        .into_iter()
                        .flat_map(|resource| {
                            resource
                                .scope_spans
                                .into_iter()
                                .flat_map(|scope| scope.spans)
                        }),
                );
                batches.push(batch);
            }
            (spans, batches)
        })
        .await
        .expect("未收到预期 OTLP 链路")
    }

    async fn stop(&mut self) {
        self.task.abort();
        assert!((&mut self.task).await.unwrap_err().is_cancelled());
        assert!(tokio::net::TcpStream::connect(self.address).await.is_err());
    }
}

impl Drop for Collector {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn request_log(logs: &str, request_id: &str, expected_status: u16) -> (TraceId, SpanId) {
    let log: Value = logs
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|line| {
            line["span"]["request_id"] == request_id
                && line["fields"]["message"] == "http_request_completed"
        })
        .expect("未找到对应请求 ID 的请求完成日志");
    assert_eq!(log["fields"]["status"], expected_status);
    let trace = TraceId::from_hex(log["fields"]["trace_id"].as_str().unwrap()).unwrap();
    let span = SpanId::from_hex(log["fields"]["span_id"].as_str().unwrap()).unwrap();
    assert_ne!(trace, TraceId::INVALID);
    assert_ne!(span, SpanId::INVALID);
    (trace, span)
}

fn root(spans: &[Span], trace: TraceId, span: SpanId, request_id: &str) -> usize {
    assert!(spans.iter().all(|span| span.trace_id == trace.to_bytes()));
    spans
        .iter()
        .position(|entry| {
            entry.span_id == span.to_bytes()
                && entry.parent_span_id.is_empty()
                && entry.name == "http_request"
                && entry.kind == SpanKind::Server as i32
                && string_attribute(entry, "request_id") == request_id
        })
        .expect("找不到与日志关联的服务端根 span")
}

fn string_attribute<'a>(span: &'a Span, key: &str) -> &'a str {
    span.attributes
        .iter()
        .find_map(|attribute| {
            if attribute.key == key
                && let Some(any_value::Value::StringValue(value)) =
                    attribute.value.as_ref()?.value.as_ref()
            {
                return Some(value.as_str());
            }
            None
        })
        .unwrap_or_default()
}

fn assert_absent(bytes: &[u8], markers: &[&[u8]]) {
    assert!(
        markers
            .iter()
            .all(|marker| !bytes.windows(marker.len()).any(|part| part == *marker)),
        "发现不应采集的敏感字段"
    );
}

#[tokio::test]
#[serial]
async fn exports_correlated_root_and_real_dependencies_and_survives_collector_shutdown() {
    assert!(std::env::var("TEST_DATABASE_URL").is_ok_and(|url| !url.trim().is_empty()));
    let boot = boot_test::<App>().await.unwrap();
    boot.app_context
        .db
        .execute_unprepared("TRUNCATE precision_speed_admissions, miniapp_sessions, miniapp_identities, miniapp_applications")
        .await
        .unwrap();
    drop(boot);

    let mut collector = Collector::start().await;
    let mut config = App::load_config(&Environment::Test).await.unwrap();
    config.logger.enable = true;
    config.logger.level = LogLevel::Trace;
    config.logger.override_filter = Some("trace".into());
    config.database.enable_logging = true;
    config.settings = Some(json!({
        "telemetry": {"otlp_traces_endpoint": collector.endpoint()},
        "miniapp_sessions": {"apps": [
            {"key":"trace-app", "id":APP_ID, "wechat_app_id":WX_APP, "secret_env":"TRACE_WX_SECRET", "enabled":true},
        ]}
    }));
    let logs = LogBuffer::default();
    let writer = logs.clone();
    let (dispatch, provider) = build_subscriber(&config, move || writer.clone()).unwrap();
    let tracked_provider = provider.clone();

    async {
        let ctx = boot::create_context::<App>(&Environment::Test, config)
            .await
            .unwrap();
        ctx.shared_store.insert(tracked_provider);
        ctx.shared_store.insert(Dependencies {
            secrets: Arc::new(FakeSecrets),
            exchange: Arc::new(FakeExchange),
            unix_millis: Arc::new(|| 1),
        });
        let boot = boot::run_app::<App>(&StartMode::ServerOnly, ctx)
            .await
            .unwrap();
        let server = TestServer::builder()
            .mock_transport()
            .build(boot.router.unwrap())
            .unwrap();
        let external = format!("00-{EXTERNAL_TRACE}-{EXTERNAL_PARENT}-01");
        let successful = server
            .post(&format!("{LOGIN}?marker={QUERY}"))
            .add_header("traceparent", external.as_str())
            .json(&json!({"code":CODE}))
            .await;
        successful.assert_status(axum::http::StatusCode::CREATED);
        let first_id = successful.header("x-request-id");
        let first_body: Value = successful.json();
        let token = first_body["token"].as_str().unwrap();
        let user = first_body["user"]["id"].as_str().unwrap();
        let (trace_id, span_id) = request_log(&logs.read(), first_id.to_str().unwrap(), 201);
        assert_ne!(trace_id, TraceId::from_hex(EXTERNAL_TRACE).unwrap());
        assert_ne!(span_id, SpanId::from_hex(EXTERNAL_PARENT).unwrap());
        let (spans, mut wire) = collector.trace(trace_id, 3).await;
        assert_eq!(spans.len(), 3);
        let root_index = root(&spans, trace_id, span_id, first_id.to_str().unwrap());
        let mut operations = Vec::new();
        for (index, span) in spans.iter().enumerate() {
            if index == root_index {
                continue;
            }
            assert_eq!(span.parent_span_id, span_id.to_bytes());
            assert_eq!(span.kind, SpanKind::Client as i32);
            assert_eq!(string_attribute(span, "outcome"), "ok");
            operations.push(span.name.as_str());
        }
        operations.sort_unstable();
        assert_eq!(
            operations,
            ["postgresql.session.issue", "wechat.code2session"]
        );

        let failed = server.post(LOGIN).json(&json!({"code":TIMEOUT_CODE})).await;
        failed.assert_status(axum::http::StatusCode::GATEWAY_TIMEOUT);
        let timeout_id = failed.header("x-request-id");
        let (second_trace, second_span) =
            request_log(&logs.read(), timeout_id.to_str().unwrap(), 504);
        assert_ne!(second_trace, trace_id);
        let (spans, more_wire) = collector.trace(second_trace, 2).await;
        wire.extend(more_wire);
        assert_eq!(spans.len(), 2);
        let index = root(
            &spans,
            second_trace,
            second_span,
            timeout_id.to_str().unwrap(),
        );
        assert_eq!(
            spans[index].status.as_ref().unwrap().code,
            StatusCode::Error as i32
        );
        let child = &spans[1 - index];
        assert_eq!(child.name, "wechat.code2session");
        assert_eq!(child.parent_span_id, second_span.to_bytes());
        assert_eq!(child.kind, SpanKind::Client as i32);
        assert_eq!(
            child.status.as_ref().unwrap().code,
            StatusCode::Error as i32
        );
        assert_eq!(string_attribute(child, "outcome"), "timeout");

        collector.stop().await;
        let (new_token, new_user) = timeout(WAIT, async {
            let reply = server.post(LOGIN).json(&json!({"code":CODE})).await;
            reply.assert_status(axum::http::StatusCode::CREATED);
            request_log(
                &logs.read(),
                reply.header("x-request-id").to_str().unwrap(),
                201,
            );
            let value: Value = reply.json();
            let token = value["token"].as_str().unwrap();
            let bearer = format!("Bearer {token}");
            let me = server
                .get(ME)
                .add_header("authorization", bearer.as_str())
                .await;
            me.assert_status_ok();
            me.assert_json(&json!({"user":value["user"]}));
            request_log(
                &logs.read(),
                me.header("x-request-id").to_str().unwrap(),
                200,
            );
            let revoked = server
                .delete(REVOKE)
                .add_header("authorization", bearer.as_str())
                .await;
            revoked.assert_status(axum::http::StatusCode::NO_CONTENT);
            request_log(
                &logs.read(),
                revoked.header("x-request-id").to_str().unwrap(),
                204,
            );
            server
                .get(ME)
                .add_header("authorization", bearer.as_str())
                .await
                .assert_status_unauthorized();
            (
                token.to_owned(),
                value["user"]["id"].as_str().unwrap().to_owned(),
            )
        })
        .await
        .expect("Collector 停止时业务请求超时");
        timeout(WAIT, App::on_shutdown(&boot.app_context))
            .await
            .expect("Collector 停止后未能在预算内关闭追踪");
        let digest = Sha256::digest(token.as_bytes());
        let digest_hex = digest.iter().fold(String::new(), |mut hex, byte| {
            use std::fmt::Write as _;
            write!(hex, "{byte:02x}").unwrap();
            hex
        });
        let markers = [
            WX_APP,
            APP_ID,
            SECRET,
            OPEN_ID,
            CODE,
            TIMEOUT_CODE,
            QUERY,
            token,
            user,
            &new_token,
            &new_user,
            &digest_hex,
            EXTERNAL_TRACE,
            EXTERNAL_PARENT,
            "https://api.weixin.qq.com",
            "SELECT ",
            "INSERT INTO",
            "UPDATE ",
            "db.statement",
            "url.full",
            "exception.stacktrace",
        ]
        .map(str::as_bytes);
        assert_absent(logs.read().as_bytes(), &markers);
        for batch in wire {
            assert_absent(&batch, &markers);
            assert_absent(
                &batch,
                &[
                    digest.as_slice(),
                    &TraceId::from_hex(EXTERNAL_TRACE).unwrap().to_bytes(),
                    &SpanId::from_hex(EXTERNAL_PARENT).unwrap().to_bytes(),
                ],
            );
        }
        assert_absent(failed.text().as_bytes(), &markers);
    }
    .with_subscriber(dispatch)
    .await;
}

#[tokio::test]
#[serial]
async fn correlates_health_logs_without_configuring_an_exporter() {
    let mut config = App::load_config(&Environment::Test).await.unwrap();
    config.logger.enable = true;
    let logs = LogBuffer::default();
    let writer = logs.clone();
    let (dispatch, _provider) = build_subscriber(&config, move || writer.clone()).unwrap();
    async {
        let router = boot_test::<App>().await.unwrap().router.unwrap();
        let server = TestServer::builder()
            .mock_transport()
            .build(router)
            .unwrap();
        let health = server.get("/_health").await;
        health.assert_status_ok();
        request_log(
            &logs.read(),
            health.header("x-request-id").to_str().unwrap(),
            200,
        );
    }
    .with_subscriber(dispatch)
    .await;
}
