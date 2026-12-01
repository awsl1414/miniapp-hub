use std::{fs, io, net::TcpListener, process::Command};

#[test]
fn fixed_clean_cli_remains_closed_without_loading_runtime_dependencies() {
    let config = tempfile::tempdir().unwrap();
    let database = TcpListener::bind("127.0.0.1:0").unwrap();
    database.set_nonblocking(true).unwrap();
    let template = include_str!("../config/production.yaml");
    for env_name in ["production", "trusted-clean"] {
        fs::write(config.path().join(format!("{env_name}.yaml")), template).unwrap();
    }
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_miniapp_hub-cli"))
            .env_clear()
            .current_dir(config.path())
            .env("LOCO_CONFIG_FOLDER", config.path())
            .env("LOCO_ENV", "production")
            .env("HOST", "https://hub.example.invalid")
            .env(
                "DATABASE_URL",
                format!(
                    "postgres://fixture:synthetic@{}/fixture",
                    database.local_addr().unwrap()
                ),
            )
            .env("TRUSTED_JOB_IDENTITY", "synthetic-self-assertion")
            .args(args)
            .output()
            .unwrap()
    };
    let closed = run(&["trusted-clean"]);
    assert_eq!(closed.status.code(), Some(1));
    assert!(closed.stdout.is_empty());
    assert!(String::from_utf8_lossy(&closed.stderr).contains("未验证受管身份和私有凭据交付"));
    for args in [
        &["trusted-clean", "--help"][..],
        &["trusted-clean", "-h"],
        &["help", "trusted-clean"],
    ] {
        let result = run(args);
        assert!(result.status.success(), "{args:?}");
        assert!(result.stderr.is_empty());
        assert!(String::from_utf8_lossy(&result.stdout).contains("用法："));
    }
    for args in [
        &["trusted-clean", "k1_clean"][..],
        &["trusted-clean", "--proof", "synthetic-argument"],
        &["trusted-clean", "--help", "extra"],
        &["--environment", "production", "trusted-clean"],
        &["trusted-clean", "--environment=production"],
        &["help", "trusted-clean", "extra"],
    ] {
        let result = run(args);
        assert_eq!(result.status.code(), Some(2), "{args:?}");
        assert!(result.stdout.is_empty());
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(error.contains("trusted-clean 不接受参数"));
        assert!(!error.contains("synthetic"));
    }
    for args in [
        &["--environment", "trusted-clean", "config-check"][..],
        &["config-check", "--environment", "trusted-clean"],
    ] {
        let result = run(args);
        assert!(result.status.success(), "{args:?}");
        assert!(String::from_utf8_lossy(&result.stdout).contains("未验证运行依赖"));
        assert!(result.stderr.is_empty());
    }
    for args in [
        &["doctor", "trusted-clean"][..],
        &["task", "trusted-clean", "--help"],
        &["start", "--port", "trusted-clean"],
    ] {
        let result = run(args);
        assert!(!String::from_utf8_lossy(&result.stdout).contains("trusted-clean 已关闭"));
        assert!(!String::from_utf8_lossy(&result.stderr).contains("trusted-clean 已关闭"));
    }
    assert!(matches!(database.accept(), Err(error) if error.kind() == io::ErrorKind::WouldBlock));
}
