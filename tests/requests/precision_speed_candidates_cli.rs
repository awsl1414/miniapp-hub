use std::{
    net::TcpListener,
    process::{Child, Command, Stdio},
    time::Duration,
};

use axum::http::Method;
use serde_json::json;
use tokio::time::{sleep, timeout};

use super::{Client, fixture};

struct Service(Child);

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[tokio::test]
#[serial_test::serial]
async fn standard_loco_start_keeps_closed_default_and_opens_configured_application() {
    crate::common::db::Scope::run(async |scope| {
        let config = tempfile::tempdir()?;
        let config_dir = config.path().join("config");
        std::fs::create_dir(&config_dir)?;
        let mut uri = reqwest::Url::parse(&std::env::var("TEST_DATABASE_URL").unwrap()).unwrap();
        uri.query_pairs_mut().append_pair("options[search_path]", scope.schema());
        let base_config = include_str!("../../config/test.yaml").split_once("\nsettings:").unwrap().0.replace("disabled://use-guarded-test-db", r#"<%= get_env(name="CANDIDATE_TEST_DATABASE") %>"#)
            .replace("enable: false\n  level: info", "enable: true\n  level: debug")
            .replace("format: compact", "format: json");
        for (enabled, ingress, proxies) in [(false, "unknown", vec![]), (true, "direct", vec![]), (true, "proxy", vec!["127.0.0.1"])] {
            let mut app = json!({"key": "candidate-a", "id": fixture::app(1).as_uuid(), "enabled": true,
                "wechat": {"app_id": "candidate-a", "secret_env": "CANDIDATE_TEST_SECRET"}});
            if enabled {
                app["capabilities"] = json!({"speed_test_candidates": true});
            }
            let settings = json!({"platform": {"apps": [app], "speed_test_candidates": {"ingress": ingress, "trusted_proxies": proxies}}});
            std::fs::write(config_dir.join("test.yaml"), format!("{base_config}\nsettings: {settings}\n"))?;
            let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
            let log = config.path().join("h3.jsonl");
            let mut child = Service(Command::new(env!("CARGO_BIN_EXE_miniapp_hub-cli"))
                .current_dir(config.path())
                .env_clear()
                .env("CANDIDATE_TEST_DATABASE", uri.as_str())
                .env("CANDIDATE_TEST_SECRET", "synthetic-candidate-secret")
                .args(["-e", "test", "start", "--no-banner", "--port", &port.to_string()])
                .stdout(std::fs::File::create(&log)?).stderr(Stdio::null()).spawn()?);
            let client = Client { base: format!("http://127.0.0.1:{port}"), http: reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(2)).build().unwrap() };
            timeout(Duration::from_secs(10), async {
                loop {
                    assert!(child.0.try_wait().unwrap().is_none(), "Loco start 提前退出");
                    if client.http.get(format!("{}/_readiness", client.base)).send().await.is_ok_and(|response| response.status().is_success()) { break; }
                    sleep(Duration::from_millis(30)).await;
                }
            }).await.unwrap();
            if enabled {
                if ingress == "direct" {
                    fixture::publish(scope.db(), "a").await?;
                    fixture::approve_nodes(scope.db(), [(1, "a")]).await?;
                }
                let (request_id, result) = client.expect(Method::GET, "candidate-a?use_ip_hint=true", 200, None).await;
                assert!(!request_id.is_empty());
                let anonymous = client.http.get(format!("{}/api/v1/apps/candidate-a/precision-speed/speed-tests/candidates", client.base)).send().await.unwrap();
                assert_eq!(anonymous.status(), 200);
                assert_eq!(serde_json::from_slice::<serde_json::Value>(&anonymous.bytes().await.unwrap()).unwrap(), result);
                let hinted = client.http.get(format!("{}/api/v1/apps/candidate-a/precision-speed/speed-tests/candidates?use_ip_hint=true", client.base))
                    .header("x-precision-speed-client-ip", "8.8.4.4")
                    .header("x-forwarded-for", "9.9.9.9")
                    .send().await.unwrap();
                assert_eq!(hinted.status(), 200);
                let hinted_id = hinted.headers()["x-request-id"].to_str().unwrap();
                let expected = if ingress == "proxy" { "region_unavailable" } else { "source_unavailable" };
                let logs = std::fs::read_to_string(&log)?;
                assert!(!logs.contains("8.8.4.4") && !logs.contains("9.9.9.9"));
                let safe_events = logs.lines().filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok());
                assert!(safe_events.into_iter().any(|event| event["span"]["request_id"] == hinted_id && event["fields"]["reason"] == expected), "标准启动未按 {ingress} 模式处理 TCP 对端");
            } else {
                client.expect(Method::GET, "candidate-a", 404, Some("not_found")).await;
            }
        }
        Ok(())
    }).await.unwrap();
}
