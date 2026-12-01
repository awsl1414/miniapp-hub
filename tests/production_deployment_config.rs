use std::{env, fs, process::Command};

use loco_rs::{config::Config, environment::Environment};

const FIXTURE: &str = "HUB_DEPLOYMENT_CONFIG_FIXTURE";
const DATABASE_URL: &str = "postgres://fixture:synthetic@127.0.0.1:1/fixture";

#[test]
fn bundled_production_config_disables_startup_migrations() {
    if env::var_os(FIXTURE).is_some() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(
            directory.path().join("production.yaml"),
            include_str!("../config/production.yaml"),
        )
        .unwrap();
        let config = Config::from_folder(&Environment::Production, directory.path()).unwrap();
        assert_eq!(config.database.uri, DATABASE_URL);
        assert!(!config.database.auto_migrate);
        assert!(!config.database.dangerously_recreate);
        assert!(!config.database.dangerously_truncate);
        return;
    }

    for legacy_override in [None, Some("true")] {
        let mut fixture = Command::new(env::current_exe().unwrap());
        fixture
            .env_clear()
            .env(FIXTURE, "1")
            .env("DATABASE_URL", DATABASE_URL)
            .env("HOST", "https://hub.example.invalid")
            .args([
                "--exact",
                "bundled_production_config_disables_startup_migrations",
            ]);
        if let Some(value) = legacy_override {
            fixture.env("DB_AUTO_MIGRATE", value);
        }
        let result = fixture.output().unwrap();
        assert!(
            result.status.success(),
            "生产模板加载断言失败：{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
}
