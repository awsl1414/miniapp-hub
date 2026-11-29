mod common;

use miniapp_hub::{
    miniapps::precision_speed::catalog::{
        ApprovalEvidence, Catalog, CatalogError, EndpointUrls, ProbeResult, Suspension,
        sync::{self, SyncError},
    },
    platform::applications::{AppId, Binding, ensure_bindings},
};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DbBackend, Statement,
    prelude::{DateTimeUtc, Uuid},
};
use std::{
    path::Path,
    process::{Command, Output},
};

use common::db::Scope;

const FIRST: &str = "1111111111111111111111111111111111111111";
const SECOND: &str = "2222222222222222222222222222222222222222";
const FIXTURES: &str = "tests/fixtures/precision_speed/catalog";

async fn contract(db: &DatabaseConnection) {
    let app = AppId::new(Uuid::from_u128(3)).unwrap();
    ensure_bindings(
        db,
        &[Binding::new(app, "fixture-sync".into(), "fixture-sync".into()).unwrap()],
    )
    .await
    .unwrap();
    let load = |file: &str, revision: &str| {
        let path = Path::new(FIXTURES).join(file);
        let revision = revision.parse().unwrap();
        async move { sync::import(db, revision, &path).await }
    };
    let first = load("valid.csv", FIRST).await.unwrap();
    let repeated = load("valid.csv", SECOND).await.unwrap();
    assert_eq!(repeated.version, first.version);
    assert_ne!(repeated.revision, first.revision);
    assert!(repeated.last_synced_at >= first.last_synced_at);
    let at = |seconds: i64| {
        DateTimeUtc::from_timestamp_secs(1_760_000_000 + seconds)
            .unwrap()
            .fixed_offset()
    };
    let view = |t| Catalog::read_candidates(db, app, at(t), None);
    assert!(view(0).await.unwrap().is_none());
    let original = db
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT source_ref, content_sha256 FROM precision_speed_snapshots",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        original.try_get::<String>("", "source_ref").unwrap(),
        format!("spiritLHLS/speedtest.cn-CN-ID@{FIRST}:CN.csv")
    );
    assert_eq!(
        original.try_get::<String>("", "content_sha256").unwrap(),
        "23f2cc95f065a87b040e858a256022f4991f86ad43a199516a7aae155e45acb0"
    );
    let urls = &EndpointUrls {
        ping_url: "https://old.example.invalid/hello".into(),
        download_url: "https://old.example.invalid/download".into(),
        upload_url: "https://old.example.invalid/upload".into(),
    };
    Catalog::approve(
        db,
        app,
        "001",
        urls,
        ApprovalEvidence {
            mainland_exit_ref: "synthetic-test".into(),
            free_operator_permission_ref: "synthetic-test".into(),
            max_probes_per_hour: 6,
            wechat_registration_ref: "synthetic-test".into(),
            device_acceptance_ref: "synthetic-test".into(),
            valid_until: at(7200),
        },
        at(0),
    )
    .await
    .unwrap();
    let targets = Catalog::probe_targets(db, app, at(1)).await.unwrap();
    Catalog::record_probe(
        db,
        &targets[0],
        at(1),
        at(1),
        ProbeResult::Success { latency_ms: 12 },
    )
    .await
    .unwrap();
    for (file, duplicate) in [("empty.csv", false), ("duplicate.csv", true)] {
        match load(file, SECOND).await.unwrap_err() {
            SyncError::Catalog(CatalogError::DuplicateNode) if duplicate => (),
            SyncError::Catalog(CatalogError::InvalidSnapshot) if !duplicate => (),
            error => panic!("{file}: {error}"),
        }
        assert_eq!(Catalog::head(db).await.unwrap(), repeated);
        assert_eq!(view(2).await.unwrap().unwrap().candidates.len(), 1);
    }
    assert!(matches!(
        sync::import(db, FIRST.parse().unwrap(), Path::new(FIXTURES)).await,
        Err(SyncError::InvalidFile)
    ));
    let changed = load("changed.csv", SECOND).await.unwrap();
    assert_ne!(changed.version, first.version);
    assert!(view(3).await.unwrap().is_none());
    assert!(matches!(
        Catalog::rollback(db, repeated.revision, first.version.unwrap()).await,
        Err(CatalogError::Conflict)
    ));
    let rolled_back = sync::rollback(db, first.version.unwrap()).await.unwrap();
    assert_eq!(rolled_back.version, first.version);
    assert_eq!(rolled_back.last_synced_at, changed.last_synced_at);
    let restored = view(4).await.unwrap().unwrap();
    assert_eq!(restored.candidates.len(), 1);
    assert_eq!(restored.candidates[0].ping_url, urls.ping_url);
    assert!(view(3600).await.unwrap().is_none());
    Catalog::suspend(db, app, "001", urls, Suspension::Revoked)
        .await
        .unwrap();
    sync::rollback(db, changed.version.unwrap()).await.unwrap();
    sync::rollback(db, first.version.unwrap()).await.unwrap();
    assert!(view(4).await.unwrap().is_none());
}

#[tokio::test]
async fn imports_and_rolls_back_in_an_isolated_schema() {
    common::db::Scope::run(async |scope| {
        contract(scope.db()).await;
        Ok(())
    })
    .await
    .unwrap();
}

struct Cli {
    root: tempfile::TempDir,
    db_url: reqwest::Url,
}

impl Cli {
    fn new(scope: &Scope) -> loco_rs::Result<Self> {
        let root = tempfile::tempdir()?;
        std::fs::create_dir(root.path().join("config"))?;
        // Scope 已验证专库与 schema 所有权；子进程只搜索本轮 schema。
        let mut db_url = reqwest::Url::parse(&std::env::var("TEST_DATABASE_URL").unwrap()).unwrap();
        db_url
            .query_pairs_mut()
            .append_pair("options[search_path]", scope.schema());
        Ok(Self { root, db_url })
    }

    fn settings(&self, settings: &str) -> loco_rs::Result<()> {
        let base = include_str!("../config/test.yaml")
            .split_once("\nsettings:")
            .unwrap()
            .0;
        let base = base.replace(
            "disabled://use-guarded-test-db",
            r#"<%= get_env(name="H2B_DATABASE_URL") %>"#,
        );
        std::fs::write(
            self.root.path().join("config/test.yaml"),
            format!("{base}\nsettings: {settings}\n"),
        )?;
        Ok(())
    }

    fn task(&self, args: &[&str]) -> Output {
        let output = Command::new(env!("CARGO_BIN_EXE_miniapp_hub-cli"))
            .current_dir(self.root.path())
            .env_clear()
            .env("H2B_DATABASE_URL", self.db_url.as_str())
            .args(["-e", "test", "task"])
            .args(args)
            .output()
            .expect("无法执行 Loco CLI");
        for part in [&output.stdout, &output.stderr] {
            assert!(!String::from_utf8_lossy(part).contains(self.db_url.password().unwrap()));
        }
        output
    }
}

#[tokio::test]
async fn real_cli_lists_tasks_and_runs_offline_without_platform_startup() {
    Scope::run(async |scope| {
        let cli = Cli::new(scope)?;
        // 仅任务模式不连接已配置的 Redis，且不读取不存在的秘密引用。
        cli.settings(r#"{"platform":{"redis":{"enabled":true,"uri_env":"H2B_REDIS_NOT_SET"}}}"#)?;
        let listed = cli.task(&[]);
        assert!(listed.status.success());
        let tasks = String::from_utf8_lossy(&listed.stdout);
        for task in ["precision_speed_sync", "precision_speed_import", "precision_speed_rollback"] {
            assert!(tasks.contains(task));
        }
        let db = scope.db();
        let initial = Catalog::head(db).await.unwrap();
        let skipped = cli.task(&["precision_speed_sync"]);
        assert!(skipped.status.success());
        assert!(String::from_utf8_lossy(&skipped.stdout).contains("联网同步未启用"));
        assert!(!cli.task(&["precision_speed_sync", "url:http://fixture.invalid"]).status.success());
        for invalid in [
            r#"{"precision_speed_catalog":null}"#,
            r#"{"precision_speed_catalog":[false]}"#,
            r#"{"precision_speed_catalog":{"sync_enabled":"false"}}"#,
            r#"{"precision_speed_catalog":{"sync_enable":false}}"#,
            r#"{"precision_speed_catalog":{"sync_enabled":false,"sync_enabled":true}}"#,
        ] {
            cli.settings(invalid)?;
            assert!(!cli.task(&["precision_speed_sync"]).status.success());
        }
        assert_eq!(Catalog::head(db).await.unwrap(), initial);
        cli.settings(r#"{"precision_speed_catalog":{"sync_enabled":false},"platform":{"redis":{"enabled":true,"uri_env":"H2B_REDIS_NOT_SET"}}}"#)?;
        let import = |fixture: &str, source: &str| {
            let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURES).join(fixture);
            cli.task(&["precision_speed_import", &format!("file:{}", file.display()), &format!("source_ref:{source}")])
        };
        assert!(!import("valid.csv", "main").status.success());
        let output = import("valid.csv", FIRST);
        assert!(output.status.success());
        let first = Catalog::head(db).await.unwrap();
        let version = first.version.unwrap().to_string();
        assert!(String::from_utf8_lossy(&output.stdout).contains(&format!("补导版本：{version}")));
        assert!(!import("duplicate.csv", SECOND).status.success());
        assert_eq!(Catalog::head(db).await.unwrap(), first);
        assert!(import("changed.csv", SECOND).status.success());
        let changed = Catalog::head(db).await.unwrap();
        assert_ne!(changed.version, first.version);
        let rollback = cli.task(&["precision_speed_rollback", &format!("version:{version}")]);
        assert!(rollback.status.success());
        assert!(String::from_utf8_lossy(&rollback.stdout).contains(&format!("回退版本：{version}")));
        let head = Catalog::head(db).await.unwrap();
        assert_eq!(head.version, first.version);
        assert_ne!(head.revision, changed.revision);
        assert_eq!(head.last_synced_at, changed.last_synced_at);
        Ok(())
    }).await.unwrap();
}
