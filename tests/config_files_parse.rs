//! 真实环境配置文件必须通过模板求值和平台设置解析。
//!
//! `config-check` 会加载完整 YAML、执行 `<%= %>` 模板替换，再用与启动相同的
//! 严格结构解析设置。这里直接使用仓库里的 `config/development.yaml` 和
//! `config/production.yaml` 原文，确保配置文件与 `ResultsSettings` 等结构
//! 不匹配时在测试阶段失败，而不是等到服务启动才发现。

use std::process::{Command, Output};

const PASSED: &str = "配置预检通过；未验证运行依赖。";

fn run(environment: &str, document: &str, extra: &[(&str, &str)]) -> Output {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(format!("{environment}.yaml")), document).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_miniapp_hub-cli"));
    command
        .env_clear()
        .current_dir(dir.path())
        .env("LOCO_CONFIG_FOLDER", dir.path())
        // 只校验配置结构，不连接数据库；开发环境的 URI 自带默认值。
        .env("LOCO_ENV", environment)
        .args(["-e", environment, "config-check", "--target", "start"]);
    for (key, value) in extra {
        command.env(key, value);
    }
    command.output().unwrap()
}

fn assert_passed(output: &Output, label: &str) {
    assert!(
        output.status.success(),
        "{label}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        PASSED,
        "{label}"
    );
}

#[test]
fn committed_development_config_parses_with_full_platform_settings() {
    let output = run(
        "development",
        include_str!("../config/development.yaml"),
        &[],
    );
    assert_passed(&output, "development");
}

#[test]
fn committed_production_config_parses_with_full_platform_settings() {
    let output = run(
        "production",
        include_str!("../config/production.yaml"),
        &[
            ("HOST", "https://hub.example.invalid"),
            ("DATABASE_URL", "postgres://user:secret@127.0.0.1:5432/db"),
        ],
    );
    assert_passed(&output, "production");
}

#[test]
fn multiline_plain_scalar_template_is_rejected() {
    // 结构值不能跨行写模板：多行裸标量在渲染前就被当成字符串，整块设置失败。
    // 用曾经的 `max_readings:` 多行数组做负例，确保该回归会被配置测试挡住。
    let document = include_str!("../config/development.yaml");
    let broken = format!(
        "{}\
        max_readings:
          <%= get_env(name=\"PS_RESULTS_MAX_DOWNLOAD_BPS\", default=\"1000000000\") %>
          <%= get_env(name=\"PS_RESULTS_MAX_UPLOAD_BPS\", default=\"1000000000\") %>
          <%= get_env(name=\"PS_RESULTS_MAX_LATENCY_MS\", default=\"6000\") %>
{}",
        &document[..document
            .find("        max_download_bps:")
            .expect("开发配置应包含 max_download_bps")],
        &document[document
            .find("  telemetry:")
            .expect("开发配置应包含 telemetry 段")..],
    );
    let output = run("development", &broken, &[]);
    assert_eq!(output.status.code(), Some(1));
    // 模板渲染或 YAML 结构先失败时是「无法加载应用配置」，渲染通过但类型不符时
    // 是「平台设置格式无效」；两种都必须拒绝启动。
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("平台设置格式无效") || stderr.contains("无法加载应用配置"),
        "{stderr}"
    );
}
