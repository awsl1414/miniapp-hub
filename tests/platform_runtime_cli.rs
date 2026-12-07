mod common;

#[allow(dead_code, reason = "此处只使用 K1 的合成签名夹具")]
#[path = "fixtures/miniapp_customer_service_k1/inbox.rs"]
mod k1;
#[path = "fixtures/miniapp_private_files_f1/wire.rs"]
mod wire;

use std::{
    net::TcpListener,
    path::Path,
    process::{Child, Command, Output, Stdio},
    time::Duration,
};

use axum::{body::Body, extract::Request, http::header};
use loco_rs::Result;
use miniapp_hub::{
    models::miniapp_sessions::Model,
    platform::{
        auth::Sessions,
        storage::{PrivateFiles, Purpose},
    },
};
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::time::{sleep, timeout};
use tower::ServiceExt;

#[path = "fixtures/redis.rs"]
mod redis;

const CLI: &str = env!("CARGO_BIN_EXE_miniapp_hub-cli");
const SECRET: &str = "r1-synthetic-fixture-secret";
const SESSION: &str = "abcdefghijklmnopqrstuvwxyz1234567890abcdefg";

struct Cli {
    cwd: tempfile::TempDir,
    db_url: reqwest::Url,
    environment: &'static str,
    redis_uri: Option<String>,
    /// 交付配置（development/production）都开着 stdout 日志；测试配置默认关闭，
    /// 要断言 CLI 输出的用例必须显式打开，否则日志根本没进 subprocess 的 stdout。
    logging: bool,
}

impl Cli {
    fn new(scope: &common::db::Scope) -> Result<Self> {
        let cwd = tempfile::tempdir()?;
        std::fs::create_dir(cwd.path().join("config"))?;
        // Scope 已核实专库身份和 schema 归属；只让子进程搜索该随机 schema。
        let mut db_url = reqwest::Url::parse(&std::env::var("TEST_DATABASE_URL").unwrap()).unwrap();
        db_url
            .query_pairs_mut()
            .append_pair("options[search_path]", scope.schema());
        Ok(Self {
            cwd,
            db_url,
            environment: "r1",
            redis_uri: None,
            logging: false,
        })
    }

    fn configure(
        &self,
        settings: &str,
        request_timeout: bool,
        storage: Option<&Path>,
    ) -> Result<()> {
        let path = self
            .cwd
            .path()
            .join("config")
            .join(format!("{}.yaml", self.environment));
        let mut config = include_str!("../config/test.yaml")
            .split_once("\nsettings:")
            .unwrap()
            .0
            .replace(
                "disabled://use-guarded-test-db",
                "<%= get_env(name=\"R1_DATABASE_URL\") %>",
            );
        if !request_timeout {
            config = config.replace(
                "timeout_request:\n      enable: true",
                "timeout_request:\n      enable: false",
            );
        }
        if let Some(root) = storage {
            config.push_str(&format!(
                "\nstorage:\n  kind: Local\n  path: {}\n",
                json!(root)
            ));
        }
        if self.logging {
            config = config.replace(
                "logger:\n  enable: false\n  level: info",
                "logger:\n  enable: true\n  level: info",
            );
        }
        if self.redis_uri.is_some() {
            config = config.replace(
                "enable: false\n  level: info",
                "enable: true\n  level: debug",
            );
        }
        config.push_str(&format!("\nsettings: {settings}\n"));
        std::fs::write(path, config)?;
        Ok(())
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(CLI);
        cmd.current_dir(self.cwd.path())
            .env_clear()
            .env("R1_DATABASE_URL", self.db_url.as_str())
            .env("R1_SYNTH_SECRET", SECRET)
            .env("R1_SYNTH_TOKEN", "SyntheticK1Token2")
            .env(
                "R1_SYNTH_AES",
                base64::Engine::encode(&base64::engine::general_purpose::STANDARD_NO_PAD, [2; 32]),
            )
            .args(["-e", self.environment])
            .args(args);
        if let Some(uri) = &self.redis_uri {
            cmd.env("SYNTH_REDIS_URI", uri);
        }
        cmd
    }

    async fn run(&self, args: &[&str]) -> Output {
        let mut child = self.spawn(args);
        timeout(Duration::from_secs(10), async {
            while child
                .0
                .as_mut()
                .unwrap()
                .try_wait()
                .expect("无法查询 CLI 状态")
                .is_none()
            {
                sleep(Duration::from_millis(15)).await;
            }
        })
        .await
        .expect("CLI 命令未在时限内退出");
        let output = child
            .0
            .take()
            .unwrap()
            .wait_with_output()
            .expect("无法读取 CLI 结果");
        self.assert_redacted(&output);
        output
    }

    fn assert_redacted(&self, output: &Output) {
        for part in [&output.stdout, &output.stderr] {
            let text = String::from_utf8_lossy(part);
            assert!(!text.contains(SECRET));
            assert!(!text.contains("R1_SYNTH_SECRET"));
            assert!(!text.contains(self.db_url.password().unwrap()));
            assert!(!text.contains("SYNTH_REDIS_URI"));
            assert!(!text.contains("redis-fixture-"));
            assert!(!text.contains("redis://"));
            assert!(!text.contains("rediss://"));
            if let Some((_, endpoint)) = self
                .redis_uri
                .as_deref()
                .and_then(|uri| uri.rsplit_once('@'))
            {
                assert!(!text.contains(endpoint));
            }
        }
    }

    fn spawn(&self, args: &[&str]) -> CliChild {
        CliChild(Some(
            self.command(args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("无法执行 CLI"),
        ))
    }

    async fn start(&self) -> (CliChild, String) {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let port = port.to_string();
        let mut child = self.spawn(&["start", "--no-banner", "--port", &port]);
        let url = format!("http://127.0.0.1:{port}");
        timeout(Duration::from_secs(10), async {
            loop {
                assert!(
                    child.0.as_mut().unwrap().try_wait().unwrap().is_none(),
                    "标准 start 提前退出"
                );
                if http()
                    .get(format!("{url}/_readiness"))
                    .send()
                    .await
                    .is_ok_and(|res| res.status().is_success())
                {
                    break;
                }
                sleep(Duration::from_millis(30)).await;
            }
        })
        .await
        .expect("标准 start 未就绪");
        (child, url)
    }
}

struct CliChild(Option<Child>);

impl CliChild {
    fn stop_with_output(mut self) -> std::io::Result<Output> {
        self.0.as_mut().unwrap().kill()?;
        self.0.take().unwrap().wait_with_output()
    }

    fn stop(mut self) -> std::io::Result<()> {
        let child = self.0.as_mut().unwrap();
        child.kill()?;
        child.wait()?;
        self.0.take();
        Ok(())
    }
}

impl Drop for CliChild {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap()
}

fn app(index: u128, enabled: bool) -> Value {
    let secret = if enabled {
        "R1_SYNTH_SECRET"
    } else {
        "R1_MISSING"
    };
    json!({"key":format!("r1-{index}"), "id":sea_orm::prelude::Uuid::from_u128(index), "enabled":enabled,
        "wechat":{"app_id":format!("wxR1Synthetic{index}"), "secret_env":secret}})
}

fn notice(description: &str) -> Value {
    json!({"version":"r1-v1","purposes":[{"id":"nickname","description":description,"dataTypes":["nickname"]}]})
}

async fn inbox_count(db: &sea_orm::DatabaseConnection) -> i64 {
    db.query_one_raw(sea_orm::Statement::from_string(
        sea_orm::DbBackend::Postgres,
        "SELECT count(*) AS n FROM miniapp_customer_service_inboxes",
    ))
    .await
    .unwrap()
    .unwrap()
    .try_get("", "n")
    .unwrap()
}

async fn counts(db: &sea_orm::DatabaseConnection) -> (i64, i64, i64) {
    let row = db.query_one_raw(sea_orm::Statement::from_string(sea_orm::DbBackend::Postgres,
        "SELECT (SELECT count(*) FROM miniapp_applications) AS apps, (SELECT count(*) FROM miniapp_privacy_notices) AS notices, (SELECT count(*) FROM miniapp_sessions) AS sessions"))
        .await.unwrap().unwrap();
    (
        row.try_get("", "apps").unwrap(),
        row.try_get("", "notices").unwrap(),
        row.try_get("", "sessions").unwrap(),
    )
}

/// 从 JSON 行日志里取出指定事件名的字段集合。
///
/// 任务输出走日志而不是 stdout 打印，断言因此必须按事件和字段核对，
/// 不能依赖某一种格式渲染出来的文本。
fn task_event(stdout: &[u8], event: &str) -> Option<serde_json::Value> {
    String::from_utf8_lossy(stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|entry| entry["fields"]["message"] == json!(event))
        .map(|entry| entry["fields"].clone())
}

#[tokio::test]
async fn real_start_validates_settings_and_commits_bindings_and_notices_together() {
    common::db::Scope::run(async |scope| {
        let cli = Cli::new(scope)?;
        for settings in [
            r#"{"platfrom":{}}"#,
            r#"{"miniapp_sessions":{}}"#,
            r#"{"platform":{},"platform":{}}"#,
            r#"{"platform":{"private_files":{"enabled":false,"enabled":true}}}"#,
            r#"{"platform":{"private_files":null}}"#,
            r#"{"platform":[]}"#,
        ] {
            cli.configure(settings, false, None)?;
            assert!(!cli.run(&["start", "--no-banner"]).await.status.success());
            assert_eq!(counts(scope.db()).await, (0, 0, 0));
        }
        // 缺依赖只跳过不拒启，所以这里用内容错误：隐私域写了用途却没写版本。
        let mut invalid = app(1, true);
        invalid["platform"]["profile"]["privacy"] = json!({"purposes":[
            {"id":"nickname","description":"缺少版本的声明","dataTypes":["nickname"]}]});
        let settings = json!({"platform":{"apps":[invalid]}});
        cli.configure(&settings.to_string(), true, None)?;
        assert!(!cli.run(&["start", "--no-banner"]).await.status.success());
        assert_eq!(counts(scope.db()).await, (0, 0, 0));

        for apps in [vec![], vec![app(3, false)]] {
            let settings = json!({"platform":{"apps":apps}});
            cli.configure(&settings.to_string(), false, None)?;
            let (child, url) = cli.start().await;
            assert_eq!(http().post(format!("{url}/api/v1/apps/r1-3/platform/auth/sessions")).send().await.unwrap().status(), 404);
            child.stop()?;
        }
        assert_eq!(counts(scope.db()).await, (1, 0, 0));
        let mut existing = app(2, true);
        existing["platform"]["profile"]["privacy"] = notice("原有用途");
        existing["platform"]["customer_service"]["enabled"] = json!(true);
        existing["wechat"]["app_id"] = json!("wxSynthK12");
        existing["wechat"]["callback"] = json!({"token_env":"R1_SYNTH_TOKEN","encoding_aes_key_env":"R1_SYNTH_AES"});
        let settings = json!({"platform":{"apps":[existing.clone()]}});
        let mut bad_callback = existing.clone();
        bad_callback["wechat"]["callback"]["token_env"] = json!("R1_NOT_SET");
        let mut no_consumer = existing.clone();
        no_consumer["platform"]["customer_service"]["enabled"] = json!(false);
        for candidate in [bad_callback, no_consumer] {
            let invalid = json!({"platform":{"apps":[app(1, true), candidate]}});
            cli.configure(&invalid.to_string(), true, None)?;
            assert!(!cli.run(&["start", "--no-banner"]).await.status.success());
            assert_eq!(counts(scope.db()).await, (1, 0, 0));
        }
        let mut invalid = settings.clone();
        invalid["platform"]["private_files"]["enabled"] = json!(true);
        cli.configure(&invalid.to_string(), true, Some(Path::new("relative")))?;
        assert!(!cli.run(&["start", "--no-banner"]).await.status.success());
        assert_eq!(counts(scope.db()).await, (1, 0, 0));
        cli.configure(&settings.to_string(), true, None)?;
        assert!(cli.run(&["routes"]).await.status.success());
        let tasks = cli.run(&["task"]).await;
        assert!(tasks.status.success());
        assert!(!String::from_utf8_lossy(&tasks.stdout).contains("miniapp_customer_service_inbox"));
        for action in ["read", "clean"] {
            let result = cli.run(&["task", "miniapp_customer_service_inbox", action]).await;
            assert!(!result.status.success());
            assert!(String::from_utf8_lossy(&result.stderr).contains("TaskNotFound"));
        }
        assert_eq!(counts(scope.db()).await, (1, 0, 0));
        let (child, url) = cli.start().await;
        let mut parts = ["SyntheticK1Token2", "123", "456"];
        parts.sort_unstable();
        let sig = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA1_FOR_LEGACY_USE_ONLY, parts.join("").as_bytes());
        let sig: String = sig.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let handshake = http().get(format!("{url}/webhooks/wechat/apps/r1-2?signature={sig}&timestamp=123&nonce=456&echostr=R1SyntheticEcho")).send().await.unwrap();
        assert_eq!(handshake.status(), 200);
        assert_eq!(handshake.text().await.unwrap(), "R1SyntheticEcho");
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let callback = k1::envelope(2, 42, now, now, "合成客服入站");
        let (query, body) = callback.request_parts();
        for _ in 0..2 {
            let ack = http().post(format!("{url}/webhooks/wechat/apps/r1-2?{query}"))
                .header("content-type", "application/json").body(body.clone()).send().await.unwrap();
            assert_eq!(ack.status(), 200);
            assert_eq!(ack.text().await.unwrap(), "success");
            assert_eq!(inbox_count(&scope.reconnect().await?).await, 1);
        }
        let id = miniapp_hub::platform::applications::AppId::new(sea_orm::prelude::Uuid::from_u128(2)).unwrap();
        Model::issue(scope.db(), id, "r1-synthetic-user", Sha256::digest(SESSION.as_bytes()).into()).await.unwrap();
        child.stop()?;
        let original = counts(scope.db()).await;
        assert_eq!(original, (2, 1, 1));
        let mut first = app(1, true);
        first["platform"]["profile"]["privacy"] = notice("新增用途");
        let mut conflicting = existing.clone();
        conflicting["platform"]["profile"]["privacy"] = notice("不可改旧版本");
        for other in [conflicting, { let mut changed = existing.clone(); changed["wechat"]["app_id"] = json!("changed-appid"); changed }] {
            let settings = json!({"platform":{"apps":[first.clone(),other]}});
            cli.configure(&settings.to_string(), true, None)?;
            assert!(!cli.run(&["start", "--no-banner"]).await.status.success());
            let fresh = scope.reconnect().await?;
            assert_eq!(counts(&fresh).await, original);
        }
        cli.configure(&settings.to_string(), true, None)?;
        let (child, url) = cli.start().await;
        assert_eq!(http().get(format!("{url}/api/v1/apps/r1-2/platform/auth/me")).bearer_auth(SESSION).send().await.unwrap().status(), 200);
        child.stop()?;
        assert_eq!(counts(scope.db()).await, original);
        let both = json!({"platform":{"apps":[first,existing]}});
        cli.configure(&both.to_string(), true, None)?;
        scope.db().execute_unprepared("CREATE FUNCTION r1_fail_commit() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'r1-synthetic-commit-fault'; END $$; CREATE CONSTRAINT TRIGGER r1_fail_commit AFTER INSERT ON miniapp_privacy_notices DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION r1_fail_commit()").await.unwrap();
        let failed = cli.run(&["start", "--no-banner"]).await;
        assert!(!failed.status.success());
        let error = String::from_utf8_lossy(&failed.stderr);
        assert!(error.contains("提交未确认"));
        assert!(!error.contains("r1-synthetic-commit-fault"));
        assert_eq!(counts(&scope.reconnect().await?).await, original);
        scope.db().execute_unprepared("DROP TRIGGER r1_fail_commit ON miniapp_privacy_notices; DROP FUNCTION r1_fail_commit()").await.unwrap();
        let (child, url) = cli.start().await;
        assert_eq!(http().get(format!("{url}/api/v1/apps/r1-1/platform/auth/me")).bearer_auth(SESSION).send().await.unwrap().status(), 401);
        child.stop()?;
        assert_eq!(counts(scope.db()).await, (3, 2, 1));
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
#[ignore = "需要专用回环 PostgreSQL 和显式指定的独立 redis-server"]
async fn redis_start_requires_authentication_before_registration() {
    common::db::Scope::run(async |scope| {
        let mut cli = Cli::new(scope)?;
        cli.environment = "development";
        let mut fixture = redis::Fixture::new(true);
        let settings = |enabled| {
            json!({"platform":{
                "apps":[app(42, false)],
                "redis":{"enabled":enabled, "uri_env":"SYNTH_REDIS_URI"}
            }})
            .to_string()
        };
        cli.redis_uri = Some(fixture.uri("", &fixture.password));
        cli.configure(&settings(true), true, None)?;

        let listener = TcpListener::bind(("127.0.0.1", fixture.port))?;
        listener.set_nonblocking(true)?;
        for args in [["routes"], ["task"]] {
            assert!(cli.run(&args).await.status.success());
        }
        cli.environment = "production";
        cli.configure(&settings(true), true, None)?;
        let output = cli.run(&["doctor"]).await;
        assert!(String::from_utf8_lossy(&output.stdout).contains("数据库：通过"));
        for user in ["", "default"] {
            cli.redis_uri = Some(
                fixture
                    .uri(user, &format!("{}-default", fixture.password))
                    .replacen("redis://", "rediss://", 1),
            );
            let output = cli.run(&["start", "--no-banner"]).await;
            assert!(!output.status.success());
            assert!(String::from_utf8_lossy(&output.stderr).contains("Any(InvalidConfig)"));
        }
        cli.environment = "development";
        cli.redis_uri = Some(fixture.uri("", &fixture.password));
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert_eq!(counts(scope.db()).await, (0, 0, 0));

        let timed_out = cli.run(&["start", "--no-banner"]).await;
        assert!(!timed_out.status.success());
        assert!(String::from_utf8_lossy(&timed_out.stderr).contains("Any(Timeout)"));
        assert_eq!(counts(scope.db()).await, (0, 0, 0));
        drop(listener);

        fixture.start();
        let denied = cli.run(&["start", "--no-banner"]).await;
        assert!(!denied.status.success());
        assert!(String::from_utf8_lossy(&denied.stderr).contains("Any(Authentication)"));
        assert_eq!(counts(scope.db()).await, (0, 0, 0));

        cli.redis_uri = Some(fixture.uri("", &format!("{}-default", fixture.password)));
        let (server, url) = cli.start().await;
        fixture.stop();
        assert_eq!(
            http()
                .get(format!("{url}/_readiness"))
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
        let output = server.stop_with_output()?;
        cli.assert_redacted(&output);
        assert!(String::from_utf8_lossy(&output.stdout).contains(r#""redis_status":"ready""#));
        assert_eq!(counts(scope.db()).await, (1, 0, 0));

        let listener = TcpListener::bind(("127.0.0.1", fixture.port))?;
        listener.set_nonblocking(true)?;
        cli.configure(&settings(false), true, None)?;
        let (server, _) = cli.start().await;
        let output = server.stop_with_output()?;
        cli.assert_redacted(&output);
        assert!(String::from_utf8_lossy(&output.stdout).contains(r#""redis_status":"disabled""#));
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert_eq!(counts(scope.db()).await, (1, 0, 0));
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn real_reap_is_storage_only_and_keeps_neighbor_files() {
    common::db::Scope::run(async |scope| {
        let mut cli = Cli::new(scope)?;
        cli.logging = true;
        let fixture = wire::Fixture::new(scope)?;
        let boot = fixture.start(true, 5000).await?;
        let db = &boot.app_context.db;
        let files = PrivateFiles::get(&boot.app_context).unwrap();
        let sessions = Sessions::get(&boot.app_context).unwrap();
        let alpha = sessions.resolve("alpha").unwrap();
        let session = Model::issue(db, alpha.id(), "r1-synthetic-user", Sha256::digest(SESSION.as_bytes()).into()).await.unwrap();
        let actor = alpha.authenticate(db, SESSION).await.unwrap();
        let form = files.issue(&boot.app_context, "alpha", &actor, Purpose::Avatar, 1024).await.unwrap();
        let jpeg = include_bytes!("fixtures/miniapp_private_files_f1/images/progressive.jpg");
        let mut multipart = format!("--f1\r\nContent-Disposition: form-data; name=\"uploadGrant\"\r\n\r\n{}\r\n--f1\r\nContent-Disposition: form-data; name=\"file\"; filename=\"photo.jpg\"\r\n\r\n",form.upload_grant).into_bytes();
        multipart.extend_from_slice(jpeg);
        multipart.extend_from_slice(b"\r\n--f1--\r\n");
        let response = boot.router.unwrap().oneshot(Request::put(&form.upload_url).header("content-type", "multipart/form-data; boundary=f1").header(header::AUTHORIZATION, format!("Bearer {SESSION}")).body(Body::from(multipart)).unwrap()).await.unwrap();
        assert_eq!(response.status(), 204);
        // 上传即封存：封存而未绑定的代次必须保持 reap_at = unbound_until，
        // 把两者一起推到过去就能让回收作业把它当成到期。
        let expired = Statement::from_sql_and_values(DbBackend::Postgres,
            "UPDATE miniapp_private_file_generations SET unbound_until=1, reap_at=1 WHERE slot_id=$1 AND is_pair", [form.slot.id.into()]);
        db.execute_raw(expired).await.unwrap();
        let root = fixture.root.path();
        let prefix = format!("miniapp-private/v1/{}/{}/{}", alpha.id().as_uuid().simple(), session.user_id.simple(), form.slot.id.simple());
        // 上传即封存，所以回收对象落在某个代次目录的 `full` 下；`staging` 中不再留字节。
        let target = std::fs::read_dir(root.join(&prefix))?
            .map(|entry| entry.unwrap().path().join("full"))
            .find(|path| path.exists())
            .expect("封存后的 full 对象");
        let sibling = tempfile::tempdir()?;
        let sibling_target = sibling.path().join(target.strip_prefix(root).unwrap());
        std::fs::create_dir_all(sibling_target.parent().unwrap())?;
        std::fs::write(&sibling_target, b"sibling")?;
        let sentinel = root.join("untracked");
        std::fs::write(&sentinel, b"same root")?;
        let before = counts(db).await;
        let mut unused = app(1, true);
        unused["wechat"]["secret_env"] = json!("R1_MISSING");
        unused["platform"]["profile"]["privacy"] = notice("不应写入");
        for (enabled, path, ok) in [(false, root, false), (true, Path::new("relative"), false), (true, root, true)] {
            let settings = json!({"platform":{"apps":[unused.clone()],"private_files":{"enabled":enabled},"redis":{"enabled":true,"uri_env":"REDIS_NOT_SET"}}});
            cli.configure(&settings.to_string(), false, Some(path))?;
            let result = cli.run(&["task", "miniapp_private_file_reap"]).await;

            assert_eq!(result.status.success(), ok);
            assert_eq!(target.exists(), !ok);
            if ok {
                // 任务的可见性来自结构化事件：事件名、域与计数都要在 CLI 输出里。
                // 上传即封存，一代次含净化原图与缩略图两个对象，所以计数是 2。
                let reaped = task_event(&result.stdout, "private_files_reaped")
                    .expect("任务完成必须落结构化事件");
                assert_eq!(reaped["confirmed"], json!(2));
                assert_eq!(reaped["needs_recheck"], json!(0));
                assert_eq!(reaped["failed"], json!(0));
                assert_eq!(reaped["domain"], json!("task::miniapp_private_file_reap"));
            }
        }
        let again = cli.run(&["task", "miniapp_private_file_reap"]).await;

        assert!(again.status.success());
        let reaped = task_event(&again.stdout, "private_files_reaped").expect("空批次也要落事件");
        assert_eq!(reaped["confirmed"], json!(0));
        assert_eq!(reaped["failed"], json!(0));
        assert_eq!(std::fs::read(sibling_target)?, b"sibling");
        assert_eq!(std::fs::read(sentinel)?, b"same root");
        assert_eq!(counts(db).await, before);
        Ok(())
    }).await.unwrap();
}
