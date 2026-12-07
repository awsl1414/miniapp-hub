use super::fixture;
use std::{
    net::TcpListener,
    process::{Child, Command, Stdio},
    time::Duration,
};
use tokio::time::{sleep, timeout};

struct Service(Child);
impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[tokio::test]
async fn cli_standard_app_routes_and_scheduler_retire_old_entrypoints() {
    crate::common::db::Scope::run(async |scope| {
        let dir = tempfile::tempdir()?;
        let config = dir.path().join("config");
        std::fs::create_dir(&config)?;
        std::fs::write(
            config.join("scheduler.yaml"),
            include_str!("../../config/scheduler.yaml"),
        )?;
        let mut uri = reqwest::Url::parse(&std::env::var("TEST_DATABASE_URL").unwrap()).unwrap();
        uri.query_pairs_mut()
            .append_pair("options[search_path]", scope.schema());
        let base = include_str!("../../config/test.yaml")
            .split_once("\nsettings:")
            .unwrap()
            .0
            .replace(
                "disabled://use-guarded-test-db",
                r#"<%= get_env(name="CANDIDATE_TEST_DATABASE") %>"#,
            );
        let binary = |args: &[&str]| {
            let mut command = Command::new(env!("CARGO_BIN_EXE_miniapp_hub-cli"));
            command
                .current_dir(dir.path())
                .env_clear()
                .env("CANDIDATE_TEST_DATABASE", uri.as_str())
                .env("CANDIDATE_TEST_SECRET", "synthetic-candidate-secret")
                .args(["-e", "test"])
                .args(args);
            command
        };
        for bound in [false, true] {
            let settings = if bound {
                fixture::settings(20)
            } else {
                serde_json::json!({})
            };
            std::fs::write(
                config.join("test.yaml"),
                format!("{base}\nsettings: {settings}\n"),
            )?;
            assert!(binary(&["config-check"]).output()?.status.success());
            if !bound {
                let tasks = binary(&["task"]).output()?;
                assert!(tasks.status.success());
                let task_list = String::from_utf8_lossy(&tasks.stdout);
                assert!(task_list.contains("precision_speed_health_measure"));
                assert!(task_list.contains("precision_speed_domain_sync"));
                for name in [
                    "precision_speed_import",
                    "precision_speed_sync",
                    "precision_speed_rollback",
                    "precision_speed_catalog_batch",
                ] {
                    assert!(!task_list.contains(name));
                    let removed = binary(&["task", name]).output()?;
                    assert!(!removed.status.success());
                    assert!(String::from_utf8_lossy(&removed.stderr).contains("TaskNotFound"));
                }
                // 采集、目录桥接与健康测量是保留的定时入口：旧同步、导入、回退和健康作业都不在调度里。
                let schedule =
                    binary(&["scheduler", "--config", "config/scheduler.yaml", "--list"])
                        .output()?;
                assert!(schedule.status.success());
                let listed = String::from_utf8_lossy(&schedule.stdout);
                assert!(listed.contains("precision_speed_web_job"));
                assert!(listed.contains("precision_speed_catalog_bridge"));
                assert!(listed.contains("precision_speed_domain_sync"));
                // 健康测量条目默认关闭：列出时 `run_on_start` 必须是 false。
                let health_line = listed
                    .lines()
                    .find(|line| line.contains("precision_speed_health_measure"))
                    .expect("健康测量作业应登记在调度里");
                assert!(health_line.contains("false"), "{health_line}");
                // 双栏同步同样默认关闭。
                let domain_line = listed
                    .lines()
                    .find(|line| line.contains("precision_speed_domain_sync"))
                    .expect("双栏同步作业应登记在调度里");
                assert!(domain_line.contains("false"), "{domain_line}");
                // 启动预热只能落在一个有序链作业上。四个单环节作业一旦重新打开
                // `run_on_start`，调度器会并发起四个子进程，把采集 → 桥接 → 双栏 → 健康的顺序打乱。
                let startup_jobs = listed
                    .lines()
                    .filter_map(|line| {
                        let mut fields = line.split_whitespace();
                        fields.next()?;
                        let name = fields.next()?;
                        (fields.next() == Some("true")).then_some(name)
                    })
                    .collect::<Vec<_>>();
                assert_eq!(startup_jobs, ["precision_speed_evidence_chain"]);
                for name in [
                    "precision_speed_import",
                    "precision_speed_sync",
                    "precision_speed_rollback",
                ] {
                    assert!(!listed.contains(name));
                }
            }
            let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
            let mut child = Service(
                binary(&["start", "--no-banner", "--port", &port.to_string()])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()?,
            );
            let http = reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(2))
                .build()
                .unwrap();
            let base = format!("http://127.0.0.1:{port}");
            timeout(Duration::from_secs(10), async {
                loop {
                    assert!(child.0.try_wait().unwrap().is_none(), "标准启动提前退出");
                    if http
                        .get(format!("{base}/_readiness"))
                        .send()
                        .await
                        .is_ok_and(|r| r.status().is_success())
                    {
                        break;
                    }
                    sleep(Duration::from_millis(30)).await;
                }
            })
            .await
            .unwrap();
            assert_eq!(
                http.get(format!("{base}/_health"))
                    .send()
                    .await
                    .unwrap()
                    .status(),
                200
            );
            for (suffix, status) in [
                ("precision-speed/candidates", if bound { 503 } else { 404 }),
                ("speed-test-candidates", 404),
                ("precision-speed/speed-tests/candidates", 404),
                ("precision-speed/network-info/public-egress", 404),
                (
                    "precision-speed/community/posts",
                    if bound { 200 } else { 404 },
                ),
            ] {
                let response = http
                    .get(format!("{base}/api/v1/apps/candidate-a/{suffix}"))
                    .send()
                    .await
                    .unwrap();
                assert_eq!(response.status(), status, "{suffix}");
            }
        }
        Ok(())
    })
    .await
    .unwrap();
}
