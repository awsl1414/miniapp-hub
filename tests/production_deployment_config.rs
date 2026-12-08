use std::{env, fs, process::Command};

use loco_rs::{config::Config, environment::Environment};

const FIXTURE: &str = "HUB_DEPLOYMENT_CONFIG_FIXTURE";
const DOWNLOAD_SOURCE_FIXTURE: &str = "HUB_DOWNLOAD_SOURCE_DEFAULT_FIXTURE";
const DATABASE_URL: &str = "postgres://fixture:synthetic@127.0.0.1:1/fixture";
const HOST: &str = "https://hub.example.invalid";

/// 在干净环境里加载仓库自带的配置模板。
///
/// 配置模板用 Tera 渲染 `get_env`，环境里的 `PS_*` 会改变结果；父进程可能带着它们，
/// 所以在 `env_clear` 的子进程里断言，保证看到的是模板本身给的值。
fn loaded_in_clean_env(fixture: &str, test: &str) {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .env_clear()
        .env(fixture, "1")
        .env("DATABASE_URL", DATABASE_URL)
        .env("HOST", HOST)
        .args(["--exact", test]);
    let result = command.output().unwrap();
    assert!(
        result.status.success(),
        "{test} 的模板断言失败：{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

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
            .env("HOST", HOST)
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

/// 下行来源的模板默认值必须是节点。
///
/// 公共镜像站实测都按 `Referer` 或频率封禁微信小程序流量，没有可用的测速靶；模板若把
/// `tuna` 当默认值，新部署一启动就分发一个客户端拿不到字节的地址，而失败现场看起来
/// 像客户端或网络问题。这里同时钉住两份模板，避免只改一份。
#[test]
fn bundled_configs_default_the_download_source_to_node() {
    if env::var_os(DOWNLOAD_SOURCE_FIXTURE).is_some() {
        let directory = tempfile::tempdir().unwrap();
        for (environment, name, contents) in [
            (
                Environment::Development,
                "development.yaml",
                include_str!("../config/development.yaml"),
            ),
            (
                Environment::Production,
                "production.yaml",
                include_str!("../config/production.yaml"),
            ),
        ] {
            fs::write(directory.path().join(name), contents).unwrap();
            let config = Config::from_folder(&environment, directory.path()).unwrap();
            let settings: serde_json::Value = config.settings().unwrap();
            assert_eq!(
                settings["products"]["precision_speed"]["candidates"]["download_source"],
                serde_json::json!("node"),
                "{name} 的模板默认值必须是 node"
            );
        }
        return;
    }

    loaded_in_clean_env(
        DOWNLOAD_SOURCE_FIXTURE,
        "bundled_configs_default_the_download_source_to_node",
    );
}
