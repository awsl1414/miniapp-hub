use std::{
    io::{self, Write},
    sync::{Arc, Mutex},
};

use loco_rs::TestServer;
use miniapp_hub::{platform::applications::Application, telemetry::record_event};
use serde_json::{Value, json};
use serial_test::serial;
use tracing::instrument::WithSubscriber;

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

#[tokio::test]
#[serial]
async fn platform_runtime_reports_health_and_records_safe_telemetry() {
    crate::common::db::Scope::run(async |scope| {
        let log_buffer = LogBuffer::default();
        let writer = log_buffer.clone();
        let subscriber = tracing_subscriber::fmt()
            .json()
            .with_writer(move || writer.clone())
            .finish();

        async {
            let routes = crate::common::boot(scope.db().clone())
                .await
                .unwrap()
                .router
                .unwrap();
            // 请求须在当前日志订阅器内执行，才能验证实际写入的 JSON 字段。
            let server = TestServer::builder()
                .mock_transport()
                .build(routes)
                .unwrap();

            let health = server
                .get("/_health?marker=never-log-this")
                .add_header("x-request-id", "runtime-test")
                .await;
            health.assert_status_ok();
            health.assert_json(&json!({"ok": true}));
            assert_eq!(health.header("x-request-id"), "runtime-test");

            let readiness = server.get("/_readiness").await;
            readiness.assert_status_ok();
            readiness.assert_json(&json!({"ok": true}));
            assert!(!readiness.header("x-request-id").is_empty());

            let missing = server.post("/api/auth/login").await;
            missing.assert_status_not_found();
            missing.assert_json(
                &json!({"code": "not_found", "message": "接口或资源不存在", "details": null}),
            );
            assert!(!missing.header("x-request-id").is_empty());

            record_event(Application::PrecisionSpeed, "telemetry.test");
        }
        .with_subscriber(subscriber)
        .await;

        let bytes = log_buffer.0.lock().unwrap();
        let logs = std::str::from_utf8(&bytes).unwrap();
        assert!(!logs.contains("never-log-this"));
        let events = logs
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        let access_log = events
            .iter()
            .find(|event| event["span"]["request_id"] == "runtime-test")
            .expect("健康检查应记录带请求 ID 的访问日志");
        assert_eq!(access_log["span"]["route"], "/_health");
        assert_eq!(access_log["span"]["method"], "GET");
        assert_eq!(access_log["fields"]["status"], 200);
        assert!(access_log["fields"]["duration_ms"].is_number());

        assert!(events.iter().any(|event| {
            event["fields"]["app"] == "precision-speed"
                && event["fields"]["event"] == "telemetry.test"
        }));
        Ok(())
    })
    .await
    .unwrap();
}
