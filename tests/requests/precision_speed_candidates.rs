use std::{
    io::{self, Write},
    net::{Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::http::{Method, header};
use miniapp_hub::miniapps::precision_speed::catalog::{Catalog, Suspension};
use sea_orm::{ConnectionTrait, TransactionTrait};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tracing::instrument::WithSubscriber;

#[path = "precision_speed_candidates_cli.rs"]
mod cli;
#[path = "../fixtures/precision_speed/candidates.rs"]
mod fixture;

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Client {
    base: String,
    http: reqwest::Client,
}

impl Client {
    async fn raw(&self, method: Method, path: &str) -> reqwest::Response {
        self.http
            .request(method, format!("{}{path}", self.base))
            .header("x-request-id", "caller-request-id-with-secret")
            .header("authorization", "Bearer sentinel-private-token")
            .header("forwarded", "for=198.51.100.91")
            .header("x-precision-speed-client-ip", "198.51.100.92")
            .header(header::IF_NONE_MATCH, "\"candidate-cache-marker\"")
            .send()
            .await
            .unwrap()
    }

    async fn request(&self, method: Method, app_and_query: &str) -> reqwest::Response {
        let (app, query) = app_and_query.split_once('?').unwrap_or((app_and_query, ""));
        let path = format!("/api/v1/apps/{app}/precision-speed/speed-tests/candidates?{query}");
        self.raw(method, &path).await
    }

    async fn expect(
        &self,
        method: Method,
        app: &str,
        status: u16,
        code: Option<&str>,
    ) -> (String, Value) {
        let response = self.request(method.clone(), app).await;
        assert_eq!(response.status().as_u16(), status);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        assert!(!response.headers().contains_key(header::ETAG));
        assert!(!response.headers().contains_key(header::WWW_AUTHENTICATE));
        let id = response.headers()["x-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        assert!(!id.is_empty() && !id.contains("caller-request-id"));
        if status == 429 {
            let mut retries = response.headers().get_all(header::RETRY_AFTER).iter();
            assert!(
                (1..=60).contains(
                    &retries
                        .next()
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .parse::<u64>()
                        .unwrap()
                )
            );
            assert!(retries.next().is_none());
        } else {
            assert!(!response.headers().contains_key(header::RETRY_AFTER));
        }
        if status == 405 {
            assert!(
                response.headers()[header::ALLOW]
                    .to_str()
                    .unwrap()
                    .contains("GET")
            );
        }
        let body = response.bytes().await.unwrap();
        if method == Method::HEAD {
            assert!(body.is_empty());
            return (id, Value::Null);
        }
        assert!(body.len() < 16 * 1024);
        let value: Value = serde_json::from_slice(&body).unwrap();
        if let Some(code) = code {
            assert_eq!(value.as_object().unwrap().len(), 3);
            assert_eq!(value["code"], code);
            assert!(
                value["message"]
                    .as_str()
                    .is_some_and(|text| !text.is_empty())
            );
            assert_eq!(value["details"], Value::Null);
            assert!(value.get("details").is_some());
        }
        assert!(!String::from_utf8_lossy(&body).contains("sentinel-"));
        (id, value)
    }
}

async fn over_socket(router: axum::Router, body: impl AsyncFnOnce(Client)) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    tokio::select! {
        result = axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()) => panic!("候选夹具提前退出：{result:?}"),
        () = body(Client { base, http }) => (),
    }
}

#[tokio::test]
#[serial_test::serial]
async fn anonymous_requests_share_only_the_approved_projection_and_safe_metadata() {
    crate::common::db::Scope::run(async |scope| {
        let db = scope.db();
        let (closed, wechat) = fixture::router(db.clone(), false, 1, 1000).await?;
        over_socket(closed, async |client| {
            client.expect(Method::GET, "candidate-a?ip=sentinel-source", 404, Some("not_found")).await;
        }).await;
        assert_eq!(wechat.exchanges(), 0);
        let (open, wechat) = fixture::router(db.clone(), true, 6, 1000).await?;
        let capture = Capture::default();
        let writer = capture.clone();
        use loco_rs::{app::Hooks, environment::Environment};
        let mut config = miniapp_hub::app::App::load_config(&Environment::Test).await?;
        config.logger.enable = true;
        config.logger.level = loco_rs::logger::LogLevel::Debug;
        config.logger.format = loco_rs::logger::Format::Json;
        let (subscriber, _provider) = miniapp_hub::telemetry::build_subscriber(&config, move || writer.clone())?;
        let open = open.layer(axum::middleware::from_fn(move |request: axum::extract::Request, next: axum::middleware::Next| {
            next.run(request).with_subscriber(subscriber.clone())
        }));
        let found = Arc::new(Mutex::new(String::new()));
        let version = fixture::seed(db).await?;
        let version_a = version.parse().unwrap();
        over_socket(open, async |client| {
            for app in ["absent", "candidate-disabled", "candidate-off", "NOT-VALID"] {
                client.expect(Method::GET, app, 404, Some("not_found")).await;
            }
            for invalid in ["ip=sentinel-source", "network_type=sentinel-invalid", "use_ip_hint=true&use%5fip_hint=true", "has_system_proxy=%GG"] {
                let (id, _) = client.expect(Method::GET, &format!("candidate-a?{invalid}"), 422, Some("invalid_input")).await;
                *found.lock().unwrap() = id;
            }
            let (_, a) = client.expect(Method::GET, "candidate-a?network_type=wifi&use_ip_hint=true", 200, None).await;
            assert_eq!(a, json!({"snapshot_version": version, "candidates": [{
                "id": "speedtest-cn/CN.csv:a", "city":null, "province":"广东", "operator":"电信",
                "ping_url":fixture::urls("a").ping_url, "download_url":fixture::urls("a").download_url, "upload_url":fixture::urls("a").upload_url
            }]}));
            let (_, b) = client.expect(Method::GET, "candidate-b?has_system_proxy=true&use_ip_hint=true", 200, None).await;
            assert_eq!(b["snapshot_version"], a["snapshot_version"]);
            assert_eq!(b["candidates"].as_array().unwrap().len(), 1);
            assert_eq!(b["candidates"][0]["ping_url"], fixture::urls("b").ping_url);
            assert!(b["candidates"][0]["operator"].is_null());
            client.expect(Method::HEAD, "candidate-a", 200, None).await;
            client.expect(Method::HEAD, "candidate-off", 404, None).await;
            client.expect(Method::HEAD, "candidate-a?ip=sentinel-source", 422, None).await;
            client.expect(Method::HEAD, "candidate-empty", 503, None).await;
            client.expect(Method::POST, "candidate-a", 405, Some("method_not_allowed")).await;
            client.expect(Method::GET, "candidate-empty", 503, Some("service_unavailable")).await;
            client.expect(Method::GET, "candidate-limited", 200, None).await;
            for _ in 0..5 { client.expect(Method::HEAD, "candidate-limited", 200, None).await; }
            client.expect(Method::HEAD, "candidate-limited", 429, None).await;
            client.expect(Method::GET, "candidate-limited", 429, Some("too_many_requests")).await;
            let second = fixture::publish(db, "new-a").await.unwrap();
            client.expect(Method::GET, "candidate-a", 503, Some("service_unavailable")).await;
            let (_, b) = client.expect(Method::GET, "candidate-b", 200, None).await;
            assert_eq!(b["snapshot_version"], second);
            let head = Catalog::head(db).await.unwrap();
            Catalog::rollback(db, head.revision, version_a).await.unwrap();
            assert_eq!(client.expect(Method::GET, "candidate-a", 200, None).await.1, a);
            Catalog::suspend(db, fixture::app(1), "a", &fixture::urls("a"), Suspension::Revoked).await.unwrap();
            client.expect(Method::GET, "candidate-a", 503, Some("service_unavailable")).await;
        }).await;
        assert_eq!(wechat.exchanges(), 0);
        let logs = String::from_utf8(capture.0.lock().unwrap().clone()).unwrap();
        for private in ["sentinel-", "caller-request-id", "198.51.100.91", "198.51.100.92", "127.0.0.1", "example.invalid", "authorization"] {
            assert!(!logs.contains(private), "日志不得含 {private}");
        }
        assert!(logs.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()).any(|event| {
            event["span"]["request_id"] == *found.lock().unwrap()
                && event["span"]["route"] == "/api/v1/apps/{app}/precision-speed/speed-tests/candidates"
                && event["fields"]["status"] == 422
        }));
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
#[serial_test::serial]
async fn legacy_route_is_not_mounted_and_reads_nothing() {
    crate::common::db::Scope::run(async |scope| {
        let db = scope.db();
        // 配额设为 2，随后新路径恰要两次：旧路径一旦被受理，它们就会 429。
        let (router, wechat) = fixture::router(db.clone(), true, 2, 100).await?;
        let version = fixture::seed(db).await?;
        over_socket(router, async |client| {
            for legacy in [
                "/api/v1/apps/candidate-a/speed-test-candidates",
                "/api/v1/apps/candidate-a/speed-test-candidates?network_type=wifi",
            ] {
                for _ in 0..3 {
                    let response = client.raw(Method::GET, legacy).await;
                    assert_eq!(response.status().as_u16(), 404, "旧路径不得挂载：{legacy}");
                    assert!(!response.headers().contains_key(header::LOCATION));
                    assert!(!response.headers().contains_key(header::RETRY_AFTER));
                    let body: Value =
                        serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
                    assert_eq!(body["code"], "not_found");
                }
            }
            // 旧路径未消耗配额。
            let (_, a) = client.expect(Method::GET, "candidate-a", 200, None).await;
            assert_eq!(a["snapshot_version"], version);
            db.execute_unprepared(
                "ALTER TABLE precision_speed_catalogs RENAME TO fixture_unavailable_catalogs",
            )
            .await
            .unwrap();
            // 目录不可读时新路径降为 503，旧路径仍 404：旧路径不读候选。
            client
                .expect(Method::GET, "candidate-a", 503, Some("service_unavailable"))
                .await;
            let legacy = client
                .raw(
                    Method::GET,
                    "/api/v1/apps/candidate-a/speed-test-candidates",
                )
                .await;
            assert_eq!(legacy.status().as_u16(), 404);
        })
        .await;
        assert_eq!(wechat.exchanges(), 0);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
#[serial_test::serial]
async fn no_head_locked_catalog_and_missing_catalog_fail_closed() {
    crate::common::db::Scope::run(async |scope| {
        let db = scope.db();
        let (router, wechat) = fixture::router(db.clone(), true, 10, 100).await?;
        over_socket(router, async |client| {
            client
                .expect(Method::GET, "candidate-a", 503, Some("service_unavailable"))
                .await;
            fixture::seed(db).await.unwrap();
            let txn = db.begin().await.unwrap();
            txn.execute_unprepared("LOCK TABLE precision_speed_catalogs IN ACCESS EXCLUSIVE MODE")
                .await
                .unwrap();
            let start = std::time::Instant::now();
            client
                .expect(Method::GET, "candidate-a", 503, Some("service_unavailable"))
                .await;
            assert!((Duration::from_millis(80)..Duration::from_secs(2)).contains(&start.elapsed()));
            txn.rollback().await.unwrap();
            client.expect(Method::GET, "candidate-a", 200, None).await;
            db.execute_unprepared(
                "ALTER TABLE precision_speed_catalogs RENAME TO fixture_unavailable_catalogs",
            )
            .await
            .unwrap();
            client
                .expect(Method::GET, "candidate-a", 503, Some("service_unavailable"))
                .await;
        })
        .await;
        assert_eq!(wechat.exchanges(), 0);
        Ok(())
    })
    .await
    .unwrap();
}
