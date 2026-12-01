use super::{Collector, assert_absent, request_log, root, string_attribute};
use reqwest::{Client, Method, header};
use sea_orm::ConnectionTrait;
use serde_json::{Value, json};
use std::{
    fs::File,
    net::{SocketAddr, TcpListener},
    process::{Child, Command, Stdio},
    time::Duration,
};
use tokio::{
    task::JoinHandle,
    time::{sleep, timeout},
};

use super::super::precision_speed_candidates::fixture as candidates;
#[path = "../fixtures/precision_speed/egress_relay.rs"]
mod relay;

const APP: &str = "candidate-a";
const B: &str = "candidate-b";
const PATH: &str = "/api/v1/apps/{app}/precision-speed/network-info/public-egress";
const V6: &str = "2606:4700:4700::1111";
const SOURCE_MARKER: &str = "1.0.0.1";
const QUERY: &str = "ps-query-sentinel";
const AGENT: &str = "ps-ua-sentinel";
const TOKEN: &str = "ps-bearer-sentinel";
const COOKIE: &str = "ps-cookie-sentinel";
const REQUEST_ID: &str = "ps-request-id-sentinel";
const TRACE: &str = "01010101010101010101010101010101";
const PARENT: &str = "0202020202020202";

struct Hub(Child);
impl Drop for Hub {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Edge(SocketAddr, JoinHandle<()>);
impl Edge {
    async fn new(hub: SocketAddr, source: &'static [&'static str]) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = relay::relay(hub, source);
        Self(
            addr,
            tokio::spawn(async move { axum::serve(listener, router).await.unwrap() }),
        )
    }
}
impl Drop for Edge {
    fn drop(&mut self) {
        self.1.abort();
    }
}

async fn start(
    scope: &crate::common::db::Scope,
    client: &Client,
    settings: &Value,
    log: &std::path::Path,
) -> (Hub, SocketAddr) {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    std::fs::create_dir(&config).unwrap();
    let mut uri = reqwest::Url::parse(&std::env::var("TEST_DATABASE_URL").unwrap()).unwrap();
    uri.query_pairs_mut()
        .append_pair("options[search_path]", scope.schema());
    let base = include_str!("../../config/test.yaml")
        .split_once("\nsettings:")
        .unwrap()
        .0
        .replace(
            "disabled://use-guarded-test-db",
            r#"<%= get_env(name="EGRESS_TEST_DATABASE") %>"#,
        )
        .replace(
            "logger:\n  enable: false\n  level: info",
            "logger:\n  enable: true\n  level: trace\n  override_filter: trace",
        )
        .replace(
            "    logger:\n      enable: false",
            "    logger:\n      enable: true",
        );
    std::fs::write(
        config.join("test.yaml"),
        format!("{base}\nsettings: {settings}\n"),
    )
    .unwrap();
    let addr = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut child = Hub(Command::new(env!("CARGO_BIN_EXE_miniapp_hub-cli"))
        .current_dir(dir.path())
        .env_clear()
        .env("EGRESS_TEST_DATABASE", uri.as_str())
        .env(
            "CANDIDATE_TEST_SECRET",
            "synthetic-never-used-wechat-secret",
        )
        .env("CANDIDATE_CURSOR_KEY", candidates::CURSOR)
        .args([
            "-e",
            "test",
            "start",
            "--no-banner",
            "--port",
            &addr.port().to_string(),
        ])
        .stdout(File::create(log).unwrap())
        .stderr(Stdio::null())
        .spawn()
        .unwrap());
    for probe in ["_readiness", "_health"] {
        timeout(Duration::from_secs(10), async {
            loop {
                assert!(child.0.try_wait().unwrap().is_none(), "标准启动提前退出");
                if client
                    .get(format!("http://{addr}/{probe}"))
                    .send()
                    .await
                    .is_ok_and(|res| res.status().is_success())
                {
                    break;
                }
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap();
    }
    (child, addr)
}

struct Request<'a> {
    client: &'a Client,
    address: SocketAddr,
}

impl Request<'_> {
    async fn check(
        &self,
        method: Method,
        app: &str,
        query: &str,
        status: u16,
        expected: &str,
    ) -> String {
        let path = PATH.replace("{app}", app);
        let response = self
            .client
            .request(
                method.clone(),
                format!("http://{}{path}{query}", self.address),
            )
            .header(relay::SOURCE, SOURCE_MARKER)
            .header("forwarded", "for=9.9.9.9")
            .header("x-forwarded-for", "9.9.9.9")
            .header(header::USER_AGENT, AGENT)
            .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
            .header(header::COOKIE, format!("session={COOKIE}"))
            .header("x-request-id", REQUEST_ID)
            .header("traceparent", format!("00-{TRACE}-{PARENT}-01"))
            .header(header::IF_NONE_MATCH, "*")
            .header(header::IF_MODIFIED_SINCE, "Wed, 21 Oct 2099 07:28:00 GMT")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        let headers = response.headers();
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        let id = headers["x-request-id"].to_str().unwrap().to_owned();
        assert!(sea_orm::prelude::Uuid::parse_str(&id).is_ok());
        for forbidden in [
            "etag",
            "last-modified",
            "www-authenticate",
            "set-cookie",
            relay::SOURCE,
            "forwarded",
        ] {
            assert!(!headers.contains_key(forbidden));
        }
        if status == 429 {
            let seconds: u64 = headers[header::RETRY_AFTER]
                .to_str()
                .unwrap()
                .parse()
                .unwrap();
            assert!((1..=60).contains(&seconds));
        } else {
            assert!(!headers.contains_key(header::RETRY_AFTER));
        }
        if status == 405 {
            let methods: Vec<_> = headers[header::ALLOW]
                .to_str()
                .unwrap()
                .split(',')
                .map(str::trim)
                .collect();
            assert_eq!(methods, ["GET", "HEAD"]);
        }
        let body = response.bytes().await.unwrap();
        if method == Method::HEAD {
            assert!(body.is_empty());
        } else {
            let body: Value = serde_json::from_slice(&body).unwrap();
            if status == 200 {
                assert_eq!(body, json!({"ipAddress": expected}));
            } else {
                assert_eq!(body.as_object().unwrap().len(), 3);
                assert_eq!(body["code"], expected);
                assert!(
                    body["message"]
                        .as_str()
                        .is_some_and(|message| !message.is_empty())
                );
                if status == 422 {
                    // 自查拒绝任何查询键，422 必须回显键名才能定位。
                    let issues = body["details"]["issues"].as_array().unwrap();
                    assert!(!issues.is_empty());
                    for issue in issues {
                        assert_eq!(issue["field"], "query");
                        assert!(issue["key"].as_str().is_some_and(|key| key.len() <= 64));
                        assert!(matches!(
                            issue["reason"].as_str(),
                            Some("unknown" | "invalid")
                        ));
                    }
                } else {
                    assert_eq!(body.get("details"), Some(&Value::Null));
                }
                for marker in [
                    SOURCE_MARKER,
                    QUERY,
                    AGENT,
                    TOKEN,
                    COOKIE,
                    REQUEST_ID,
                    TRACE,
                    PARENT,
                ] {
                    assert!(!body.to_string().contains(marker));
                }
            }
        }
        id
    }

    async fn candidate(&self, app: &str, status: u16) {
        let path = format!("/api/v1/apps/{app}/precision-speed/speed-tests/candidates");
        let response = self
            .client
            .get(format!("http://{}{path}", self.address))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let body: Value = serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
        assert_eq!(
            body["code"],
            if status == 429 {
                "too_many_requests"
            } else {
                "service_unavailable"
            }
        );
    }
}

async fn raw_head_has_no_body(addr: SocketAddr) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let target = PATH.replace("{app}", APP);
    stream
        .write_all(
            format!("HEAD {target} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .unwrap();
    let mut wire = String::new();
    timeout(Duration::from_secs(3), stream.read_to_string(&mut wire))
        .await
        .unwrap()
        .unwrap();
    let (headers, body) = wire.split_once("\r\n\r\n").unwrap();
    assert!(headers.starts_with("HTTP/1.1 429 "));
    assert!(body.is_empty());
}

async fn database_snapshot(scope: &crate::common::db::Scope) -> loco_rs::Result<Vec<String>> {
    let db = scope.db();
    let tables = db.query_all_raw(sea_orm::Statement::from_string(sea_orm::DbBackend::Postgres,
        "SELECT quote_ident(tablename) AS name FROM pg_tables WHERE schemaname = current_schema() ORDER BY tablename".to_owned())).await?;
    let mut snapshot = Vec::new();
    for table in tables {
        let name = table.try_get::<String>("", "name")?;
        let row = db.query_one_raw(sea_orm::Statement::from_string(sea_orm::DbBackend::Postgres,
            format!("SELECT coalesce(jsonb_agg(to_jsonb(t) ORDER BY to_jsonb(t)), '[]'::jsonb)::text AS rows FROM {name} t"))).await?.unwrap();
        snapshot.push(row.try_get::<String>("", "rows")?);
    }
    Ok(snapshot)
}

#[tokio::test]
async fn standard_public_egress_closed_unknown_direct_and_wrong_peer() {
    crate::common::db::Scope::run(async |scope| {
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let dir = tempfile::tempdir()?;
        for (enabled, mode, proxies) in [
            (false, "proxy", vec!["127.0.0.1"]),
            (true, "unknown", vec![]),
            (true, "direct", vec![]),
            (true, "proxy", vec!["::1"]),
        ] {
            let mut settings = candidates::settings(2);
            let product = &mut settings["products"]["precision_speed"];
            product["candidates"]["ingress"] = json!(mode);
            product["candidates"]["trusted_proxies"] = json!(proxies);
            if enabled {
                product["public_egress"] = json!({"enabled": true, "requests_per_minute": 2});
            }
            let (_hub, addr) = start(scope, &client, &settings, &dir.path().join("stdout")).await;
            let edge = Edge::new(addr, &[relay::V4]).await;
            let direct = Request {
                client: &client,
                address: addr,
            };
            let via_edge = Request {
                client: &client,
                address: edge.0,
            };
            direct
                .check(Method::GET, APP, "", 503, "service_unavailable")
                .await;
            via_edge.check(Method::HEAD, APP, "", 503, "").await;
            if enabled {
                direct
                    .check(Method::GET, APP, "", 429, "too_many_requests")
                    .await;
            } else {
                via_edge
                    .check(Method::GET, APP, "", 503, "service_unavailable")
                    .await;
            }
        }
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn standard_public_egress_wire_and_telemetry() {
    crate::common::db::Scope::run(async |scope| {
        let mut collector = Collector::start().await;
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let dir = tempfile::tempdir()?;
        let log = dir.path().join("stdout");
        let mut settings = candidates::settings(2);
        settings["telemetry"] = json!({"otlp_traces_endpoint": collector.endpoint()});
        let product = &mut settings["products"]["precision_speed"];
        product["candidates"]["ingress"] = json!("proxy");
        product["candidates"]["trusted_proxies"] = json!(["127.0.0.1"]);
        product["candidates"]["xdb_directory"] = json!(dir.path().join("nonexistent-xdb"));
        product["public_egress"] = json!({"enabled": true, "requests_per_minute": 6});
        let (_hub, addr) = start(scope, &client, &settings, &log).await;
        let before = database_snapshot(scope).await?;
        let v4 = Edge::new(addr, &[relay::V4]).await;
        let request = Request {
            client: &client,
            address: v4.0,
        };
        for app in [
            "candidate-platform",
            "candidate-disabled",
            "candidate-unknown",
            "%FF",
        ] {
            request
                .check(Method::GET, app, "?x=%", 404, "not_found")
                .await;
        }
        for query in ["?x", "?x=%", "?x=%FF", "?x=y&"] {
            request
                .check(Method::GET, APP, query, 400, "bad_request")
                .await;
        }
        let invalid = request
            .check(
                Method::GET,
                APP,
                &format!("?ipAddress={QUERY}&use_ip_hint="),
                422,
                "invalid_input",
            )
            .await;
        request
            .check(Method::POST, APP, "", 405, "method_not_allowed")
            .await;
        request.candidate(APP, 503).await;
        request.candidate(APP, 503).await;
        request.candidate(APP, 429).await;
        let ok = request.check(Method::GET, APP, "?", 200, relay::V4).await;
        request.check(Method::HEAD, APP, "", 200, "").await;
        for sources in [
            &[][..],
            &["8.8.4.4,9.9.9.9"][..],
            &[relay::V4, relay::V4][..],
            &[relay::V4, "9.9.9.9"][..],
        ] {
            let edge = Edge::new(addr, sources).await;
            Request {
                client: &client,
                address: edge.0,
            }
            .check(Method::GET, APP, "", 503, "service_unavailable")
            .await;
        }
        let limited = request
            .check(Method::GET, APP, "", 429, "too_many_requests")
            .await;
        request.check(Method::HEAD, APP, "?x", 400, "").await;
        request
            .check(Method::GET, APP, "?x=", 422, "invalid_input")
            .await;
        let v6 = Edge::new(addr, &["2606:4700:4700:0:0:0:0:1111"]).await;
        let ipv6 = Request {
            client: &client,
            address: v6.0,
        }
        .check(Method::GET, B, "", 200, V6)
        .await;
        let mapped = Edge::new(addr, &["::ffff:8.8.4.4"]).await;
        Request {
            client: &client,
            address: mapped.0,
        }
        .check(Method::GET, B, "", 200, relay::V4)
        .await;
        for _ in 0..4 {
            request.check(Method::GET, B, "", 200, relay::V4).await;
        }
        request
            .check(Method::GET, B, "", 429, "too_many_requests")
            .await;
        request.candidate(B, 503).await;
        assert!(
            database_snapshot(scope).await? == before,
            "读请求不应改变业务表"
        );
        raw_head_has_no_body(addr).await;
        let logs = std::fs::read_to_string(&log)?;
        let markers = [
            relay::V4,
            V6,
            "2606:4700:4700:0:0:0:0:1111",
            "::ffff:8.8.4.4",
            SOURCE_MARKER,
            "9.9.9.9",
            QUERY,
            AGENT,
            TOKEN,
            COOKIE,
            REQUEST_ID,
            TRACE,
            PARENT,
            "candidate-a/precision-speed/network-info/public-egress",
            "candidate-b/precision-speed/network-info/public-egress",
        ]
        .map(str::as_bytes);
        assert_absent(logs.as_bytes(), &markers);
        let mut expected: std::collections::HashMap<_, _> =
            [(invalid, 422), (ok, 200), (limited, 429), (ipv6, 200)]
                .into_iter()
                .map(|(id, status)| {
                    let (trace, span) = request_log(&logs, &id, status);
                    assert_ne!(
                        trace,
                        opentelemetry::trace::TraceId::from_hex(TRACE).unwrap()
                    );
                    (trace.to_bytes(), (trace, span, id))
                })
                .collect();
        timeout(super::WAIT, async {
            use prost::Message;
            while !expected.is_empty() {
                let bytes = collector.batches.recv().await.unwrap();
                assert_absent(&bytes, &markers);
                for span in super::ExportTraceServiceRequest::decode(bytes)
                    .unwrap()
                    .resource_spans
                    .into_iter()
                    .flat_map(|resource| resource.scope_spans)
                    .flat_map(|scope| scope.spans)
                {
                    let trace_bytes: [u8; 16] = span.trace_id.as_slice().try_into().unwrap();
                    if let Some((trace, span_id, id)) = expected.remove(&trace_bytes) {
                        root(std::slice::from_ref(&span), trace, span_id, &id);
                        assert_eq!(string_attribute(&span, "route"), PATH);
                    }
                }
            }
        })
        .await
        .expect("未收到自查 OTLP 链路");
        Ok(())
    })
    .await
    .unwrap();
}
