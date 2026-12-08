use std::{
    io,
    net::TcpListener,
    process::{Command, Output},
};

const PASSWORD: &str = "synthetic-r0-doctor-canary";

fn invoke(args: &[&str], uri: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_miniapp_hub-cli"))
        .env_clear()
        .env("DATABASE_URL", uri)
        .env("HOST", "http://127.0.0.1:5150")
        .args(args)
        .output()
        .expect("无法执行诊断入口")
}

fn assert_redacted(output: &Output, uri: &str) {
    for stream in [&output.stdout, &output.stderr] {
        let text = String::from_utf8_lossy(stream);
        assert!(!text.contains(uri), "诊断输出含 URI");
        assert!(!text.contains(PASSWORD), "诊断输出含合成密码");
    }
}

#[test]
fn unsupported_doctor_options_fail_before_touching_a_database() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let uri = format!(
        "postgres://synthetic:{PASSWORD}@{}/fixture",
        listener.local_addr().unwrap()
    );
    for args in [
        &["doctor", "--config"][..],
        &["doctor", "-c"],
        &["doctor", "-p"],
        &["doctor", "--production"],
        &["doctor", "-pc"],
        &["doctor", "-cp"],
        &["-eproduction", "doctor", "-c"],
        &["-e", "production", "doctor", "-c"],
        &["--environment=production", "doctor", "--config"],
        &["--environment", "production", "doctor", "-c"],
        &["doctor", "--environment", "production", "-c"],
        &["doctor", "-c", "-eproduction"],
        &["doctor", "-c", "--version"],
        &["doctor", "--help", "--config"],
    ] {
        let output = invoke(args, &uri);
        assert!(!output.status.success(), "未拒绝 {args:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("不支持输出完整配置"));
        assert_redacted(&output, &uri);
    }
    assert!(matches!(listener.accept(), Err(error) if error.kind() == io::ErrorKind::WouldBlock));
}

#[test]
fn doctor_and_normal_cli_help_are_available_without_loading_configuration() {
    let uri = format!("invalid://{PASSWORD}");
    for args in [
        &["doctor", "--help"][..],
        &["-eproduction", "doctor", "-h"],
        &["help", "doctor"],
        &["--help"],
        &["scheduler", "--help"],
        &["start", "--help"],
        &["--version"],
        &["doctor", "--version"],
    ] {
        let output = invoke(args, &uri);
        assert!(output.status.success(), "帮助或版本命令失败：{args:?}");
        assert_redacted(&output, &uri);
        assert!(
            !String::from_utf8_lossy(&output.stdout).contains("--config")
                || !args.contains(&"doctor")
        );
    }
    let output = invoke(&["doctor", "-e", "production"], &uri);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("无法完成检查"));
    assert_redacted(&output, &uri);
}
