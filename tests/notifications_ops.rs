mod common;

use std::{env, fs, time::Duration};

use sea_orm::ConnectionTrait;
use tokio::process::Command;

async fn invoke(
    scope: &common::db::Scope,
    settings: &str,
    args: &[&str],
    succeeds: bool,
) -> String {
    let temp = tempfile::tempdir().unwrap();
    let config = format!(
        "{}\n    notifications: {settings}\n",
        include_str!("../config/development.yaml")
    );
    fs::write(temp.path().join("development.yaml"), config).unwrap();
    let db = format!(
        "{}?options[search_path]={}",
        env::var("TEST_DATABASE_URL").unwrap(),
        scope.schema()
    );
    let output = tokio::time::timeout(
        Duration::from_secs(15),
        Command::new(env!("CARGO_BIN_EXE_miniapp_hub-cli"))
            .current_dir(temp.path())
            .env_clear()
            .env("LOCO_CONFIG_FOLDER", temp.path())
            .env("DATABASE_URL", db)
            .env("LOG_LEVEL", "trace")
            .kill_on_drop(true)
            .args(args)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    assert!(!text.contains("DO_NOT_PRINT_SYNTHETIC"));
    assert_eq!(
        output.status.success(),
        succeeds,
        "意外任务退出：{}",
        output.status
    );
    text
}

#[tokio::test]
async fn registered_real_cli_preserves_cleanup_result_and_gates_operations() {
    common::db::Scope::run(async |scope| {
        let disabled = r#"{enabled: false, smoke_enabled: true, routes: {smoke-sink: {telegram: {bot_token_env: DO_NOT_PRINT_SYNTHETIC, chat_id_env: MISSING_CHAT}}}}"#;
        let active = r#"{enabled: true, environment_label: test, routes: {ops-maintenance: {telegram: {bot_token_env: DO_NOT_PRINT_SYNTHETIC, chat_id_env: MISSING_CHAT}}}}"#;
        for config in ["{}", disabled] {
            assert!(invoke(scope, config, &["task", "notifications_check"], true).await.contains("disabled"));
            assert!(!invoke(scope, config, &["task", "notifications_smoke"], true).await.contains("config_smoke"));
        }
        assert!(invoke(scope, active, &["task", "notifications_check"], false).await.contains("telegram invalid"));
        assert!(!invoke(scope, active, &["task", "notifications_smoke"], true).await.contains("config_smoke"));
        for task in ["notifications_check", "notifications_smoke", "purge_miniapp_sessions"] {
            let output = invoke(scope, active, &["task", task, "DO_NOT_PRINT_SYNTHETIC"], false).await;
            assert!(!output.contains("session_purge_unconfirmed"));
        }
        let output = invoke(scope, active, &["task", "purge_miniapp_sessions"], true).await;
        assert!(output.contains("小程序会话清理完成"));
        assert!(!output.contains("session_purge_unconfirmed"));
        scope.db().execute_unprepared("ALTER TABLE miniapp_sessions RENAME TO test_unavailable_sessions").await?;
        assert!(!invoke(scope, disabled, &["task", "purge_miniapp_sessions"], false).await.contains("session_purge_unconfirmed"));
        let output = invoke(scope, active, &["task", "purge_miniapp_sessions"], false).await;
        assert!(output.contains("session_purge_unconfirmed") && output.contains("not_sent"));
        assert!(output.contains("无法访问小程序会话存储"));
        let duplicate = "{enabled: false, routes: {ops-maintenance: {}, ops-maintenance: {telegram: {bot_token_env: DO_NOT_PRINT_SYNTHETIC, chat_id_env: MISSING_CHAT}}}}";
        assert!(invoke(scope, duplicate, &["task", "notifications_check"], false).await.contains("重复键"));
        Ok(())
    }).await.unwrap();
}
