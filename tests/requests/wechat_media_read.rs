use std::{
    io::{self, Write},
    sync::{Arc, Mutex},
};

use loco_rs::TestServer;
use miniapp_hub::{controllers::webhooks::wechat_media_read::PATH, telemetry::build_subscriber};
use tracing::instrument::WithSubscriber;

#[derive(Clone, Default)]
struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl Write for LogBuffer {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(data)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn media_route_is_closed_by_default_and_never_logs_ticket_like_markers() {
    let boot = crate::common::boot(sea_orm::DatabaseConnection::default())
        .await
        .unwrap();
    let logs = LogBuffer::default();
    let writer = logs.clone();
    let mut config = boot.app_context.config.clone();
    config.logger.enable = true;
    let (subscriber, _) = build_subscriber(&config, move || writer.clone()).unwrap();
    let http = TestServer::builder()
        .mock_transport()
        .build(boot.router.unwrap())
        .unwrap();
    let ticket = "syntheticNeverLogged00";
    let uri = PATH.replace("{ticket}", ticket);
    async {
        for path in [
            &uri,
            &format!("{uri}?secret-query={ticket}"),
            &format!("{uri}/extra"),
            &format!("{uri}%41"),
        ] {
            let response = http.get(path).add_header("x-request-id", ticket).await;
            assert_eq!(response.status_code(), 404);
            assert_eq!(response.header("cache-control"), "private, no-store");
            assert_ne!(response.header("x-request-id"), ticket);
            assert!(response.text().is_empty());
        }
        let response = http.post(&uri).add_header("x-request-id", ticket).await;
        assert_eq!(response.status_code(), 405);
        assert_eq!(response.header("allow"), "GET");
        assert!(response.text().is_empty());
    }
    .with_subscriber(subscriber)
    .await;
    let bytes = logs.0.lock().unwrap();
    let logs = std::str::from_utf8(&bytes).unwrap();
    assert!(logs.contains(PATH));
    assert!(!logs.contains(ticket));
    assert!(!logs.contains("secret-query"));
}
