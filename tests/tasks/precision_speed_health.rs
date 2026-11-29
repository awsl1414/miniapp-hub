use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

use miniapp_hub::{
    miniapps::precision_speed::catalog::{
        ApprovalEvidence, Catalog, CatalogNode, EndpointUrls, SyncSnapshot,
    },
    platform::applications::{AppId, Binding, ensure_bindings},
};
use sea_orm::{
    ConnectionTrait, DbBackend, Statement,
    prelude::{DateTimeUtc, Uuid},
};

use crate::common::db::Scope;

#[tokio::test]
async fn registered_schedule_and_synthetic_task_use_validated_settings() {
    Scope::run(async |scope| {
        let db = scope.db();
        let root = tempfile::tempdir()?;
        fs::create_dir(root.path().join("config"))?;
        fs::write(root.path().join("config/scheduler.yaml"), include_str!("../../config/scheduler.yaml"))?;
        let mut uri = reqwest::Url::parse(&std::env::var("TEST_DATABASE_URL").unwrap()).unwrap();
        uri.query_pairs_mut().append_pair("options[search_path]", scope.schema());
        let run = |args: &[&str]| -> Output {
            let out = Command::new(env!("CARGO_BIN_EXE_miniapp_hub-cli"))
                .current_dir(root.path()).env_clear().env("H2C_DATABASE_URL", uri.as_str())
                .args(["-e", "test"]).args(args).output().unwrap();
            for bytes in [&out.stdout, &out.stderr] {
                assert!(!String::from_utf8_lossy(bytes).contains(uri.password().unwrap()));
                assert!(!String::from_utf8_lossy(bytes).contains("127.0.0.1/hello"));
            }
            out
        };
        let slot = root.path().join("health.lock");
        let config = |apps: bool, extra: &str| -> loco_rs::Result<()> {
            let base = include_str!("../../config/test.yaml").split_once("\nsettings:").unwrap().0;
            let base = base.replace("disabled://use-guarded-test-db", r#"<%= get_env(name="H2C_DATABASE_URL") %>"#);
            let platform = if apps {
                "  platform:\n    redis: { enabled: true, uri_env: FIXTURE_REDIS_MUST_NOT_BE_READ }\n    apps:\n      - key: h2c-fixture\n        id: '00000000-0000-0000-0000-000000000001'\n        enabled: true\n        wechat: { app_id: h2c-fixture, secret_env: FIXTURE_MUST_NOT_BE_READ }\n        capabilities: { speed_test_candidates: true }\n"
            } else { "  platform: { apps: [] }\n" };
            fs::write(root.path().join("config/test.yaml"), format!("{base}\nsettings:\n{platform}{extra}"))?;
            Ok(())
        };
        let budget_count = || async {
            db.query_one_raw(Statement::from_string(DbBackend::Postgres, "SELECT count(*) AS n FROM precision_speed_probe_budgets"))
                .await.unwrap().unwrap().try_get::<i64>("", "n").unwrap()
        };
        let app = AppId::new(Uuid::from_u128(1)).unwrap();
        ensure_bindings(db, &[Binding::new(app, "h2c-fixture".into(), "h2c-fixture".into()).unwrap()]).await.unwrap();
        let now = DateTimeUtc::from(std::time::SystemTime::now()).fixed_offset();
        let urls = EndpointUrls { ping_url: "https://fixture.example.invalid/hello".into(), download_url: "https://fixture.example.invalid/download".into(), upload_url: "https://fixture.example.invalid/upload".into() };
        let node = CatalogNode { country_code: "CN".into(), province: None, city: None, operator: None, urls: urls.clone() };
        Catalog::publish(db, Catalog::head(db).await.unwrap().revision, SyncSnapshot::new("synthetic".into(), b"synthetic", now, [("fixture".into(), node)]).unwrap()).await.unwrap();
        Catalog::approve(db, app, "fixture", &urls, ApprovalEvidence {
            mainland_exit_ref: "synthetic".into(), free_operator_permission_ref: "synthetic".into(), max_probes_per_hour: 1,
            wechat_registration_ref: "synthetic".into(), device_acceptance_ref: "synthetic".into(), valid_until: now + std::time::Duration::from_secs(3600),
        }, now).await.unwrap();
        config(true, "")?;
        let listing = run(&["scheduler", "--config", "config/scheduler.yaml", "--list"]);
        assert!(listing.status.success(), "scheduler --list failed");
        let listing = String::from_utf8(listing.stdout).unwrap();
        assert!(listing.contains("precision_speed_health") && listing.contains("*/10") && listing.contains("false"));
        let task = ["task", "precision_speed_health"];
        let disabled = run(&task);
        assert!(disabled.status.success());
        assert!(String::from_utf8(disabled.stdout).unwrap().contains("未启用"));
        assert!(!run(&[task[0], task[1], "app:fixture"]).status.success());
        assert_eq!(budget_count().await, 0);
        let enabled = |slot: &Path| format!("  precision_speed_catalog:\n    health_enabled: true\n    health_slot: '{}'\n", slot.display());
        let allow = format!("    health_endpoints: ['{}']\n", urls.ping_url);
        config(false, &(enabled(&slot) + &allow))?;
        let no_app = run(&task);
        assert!(no_app.status.success());
        assert!(String::from_utf8(no_app.stdout).unwrap().contains("无已启用应用"));
        assert_eq!(budget_count().await, 0);
        config(true, &(enabled(&slot) + &allow))?;
        assert!(!run(&task).status.success());
        let guard = fs::File::create(&slot)?;
        guard.try_lock().unwrap();
        let busy = run(&task);
        assert!(busy.status.success());
        assert!(String::from_utf8(busy.stdout).unwrap().contains("已有作业运行"));
        assert_eq!(budget_count().await, 0);
        drop(guard);
        config(true, &enabled(&slot))?;
        let not_allowed = run(&task);
        assert!(not_allowed.status.success());
        assert!(String::from_utf8(not_allowed.stdout).unwrap().contains("无已确认独立额度"));
        assert_eq!(budget_count().await, 0);
        config(true, &(enabled(&slot) + &allow))?;
        db.execute_unprepared("INSERT INTO precision_speed_probe_budgets VALUES (
            sha256(convert_to('https://fixture.example.invalid/hello','UTF8')), ARRAY[clock_timestamp()])").await?;
        for _ in 0..2 {
            assert!(run(&task).status.success());
            assert_eq!(budget_count().await, 1);
            assert!(Catalog::probe_targets(db, app, now).await.unwrap()[0].last_observed_at().is_none());
        }
        db.execute_unprepared("DELETE FROM precision_speed_probe_budgets").await?;
        Catalog::suspend(db, app, "fixture", &urls, miniapp_hub::miniapps::precision_speed::catalog::Suspension::Revoked).await.unwrap();
        assert!(run(&task).status.success());
        assert_eq!(budget_count().await, 0);
        Ok(())
    }).await.unwrap();
}
