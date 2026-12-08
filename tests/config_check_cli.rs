use std::{
    fs, io,
    net::TcpListener,
    path::PathBuf,
    process::{Command, Output},
};

const DB_SECRET: &str = "synthetic-preflight-db-password";
const APP_ID: &str = "synthetic-preflight-app-id";
const APP_REF: &str = "SYNTHETIC_PREFLIGHT_APP_REF";
const REDIS_REF: &str = "SYNTHETIC_PREFLIGHT_REDIS_REF";
const REAP: &str = "miniapp_private_file_reap";

const VALID: &str = "settings:
  platform:
    private_files: {enabled: true}
    redis: {enabled: true, uri_env: SYNTHETIC_PREFLIGHT_REDIS_REF}
    apps:
      - key: example
        id: 11111111-1111-4111-8111-111111111111
        enabled: true
        wechat: {app_id: synthetic-preflight-app-id, secret_env: SYNTHETIC_PREFLIGHT_APP_REF}
  products:
    precision_speed:
      candidates:
        download_source: node
        xdb_directory: '/synthetic-preflight-xdb'
";

struct Fixture {
    dir: tempfile::TempDir,
    database: TcpListener,
    uri: String,
    private_root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let database = TcpListener::bind("127.0.0.1:0").unwrap();
        database.set_nonblocking(true).unwrap();
        let uri = format!(
            "postgres://synthetic:{DB_SECRET}@{}/fixture",
            database.local_addr().unwrap()
        );
        let private_root = dir.path().join("synthetic-preflight-private-root");
        fs::write(dir.path().join("untouched"), "fixture").unwrap();
        Self {
            dir,
            database,
            uri,
            private_root,
        }
    }

    fn configure(&self, settings: &str) {
        self.configure_with_timeout(settings, 5000);
    }

    /// 请求总预算是全仓唯一的网络超时，用它可以构造「静态错误 + 覆盖修正」的用例。
    fn configure_with_timeout(&self, settings: &str, timeout: u64) {
        let base = format!(
            "logger: {{enable: false, level: info, format: json}}\n\
             server:\n  port: 5150\n  binding: '127.0.0.1'\n  host: 'http://localhost:5150'\n  middlewares:\n    timeout_request: {{enable: true, timeout: {timeout}}}\n\
             database:\n  uri: '<%= get_env(name=\"PREFLIGHT_DB\") %>'\n  connect_timeout: 300\n  idle_timeout: 1000\n  enable_logging: false\n  min_connections: 1\n  max_connections: 1\n  auto_migrate: true\n  dangerously_truncate: false\n  dangerously_recreate: false\n\
             storage:\n  kind: Local\n  path: '{}'\n",
            self.private_root.display(),
        );
        fs::write(
            self.dir.path().join("fixture.yaml"),
            format!("{base}{settings}"),
        )
        .unwrap();
    }

    fn invoke(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_miniapp_hub-cli"));
        command
            .env_clear()
            .current_dir(self.dir.path())
            .env("LOCO_CONFIG_FOLDER", self.dir.path())
            .env("LOCO_ENV", "fixture")
            .env("PREFLIGHT_DB", &self.uri)
            .args(args);
        command
    }

    fn assert_failure(&self, args: &[&str], category: &str) {
        let output = self.invoke(args).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(category), "{args:?}: {error}");
        self.assert_redacted(&output);
    }

    fn assert_redacted(&self, output: &Output) {
        for bytes in [&output.stdout, &output.stderr] {
            let text = String::from_utf8_lossy(bytes);
            for marker in [
                self.uri.as_str(),
                DB_SECRET,
                APP_ID,
                APP_REF,
                REDIS_REF,
                "synthetic-preflight-private-root",
                "synthetic-preflight-unknown-key",
                "synthetic-preflight-xdb",
                "synthetic-preflight-template-marker",
            ] {
                assert!(!text.contains(marker), "输出包含配置输入");
            }
        }
    }

    fn assert_no_dependencies(&self) {
        assert!(
            matches!(self.database.accept(), Err(error) if error.kind() == io::ErrorKind::WouldBlock)
        );
        assert!(!self.private_root.exists());
        assert_eq!(
            fs::read(self.dir.path().join("untouched")).unwrap(),
            b"fixture"
        );
    }
}

#[test]
fn preflight_uses_loco_template_and_overlay_without_runtime_dependencies() {
    let fixture = Fixture::new();
    fixture.configure_with_timeout(VALID, 0);
    fixture.assert_failure(&["config-check"], "请求总预算");
    fs::write(
        fixture.dir.path().join("fixture.local.yaml"),
        "server:\n  middlewares:\n    timeout_request: {enable: true, timeout: 5000}\n",
    )
    .unwrap();
    for args in [
        &["--environment=fixture", "config-check", "--target=start"][..],
        &["config-check", "-efixture", "--target", REAP],
        &["config-check"],
    ] {
        let output = fixture.invoke(args).output().unwrap();
        assert!(output.status.success(), "{args:?}: {:?}", output.stderr);
        assert!(output.stderr.is_empty());
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "配置预检通过；未验证运行依赖。"
        );
        fixture.assert_redacted(&output);
    }
    let redis = TcpListener::bind("127.0.0.1:0").unwrap();
    redis.set_nonblocking(true).unwrap();
    let output = fixture
        .invoke(&["config-check"])
        .env(
            REDIS_REF,
            format!("redis://{}", redis.local_addr().unwrap()),
        )
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(matches!(redis.accept(), Err(error) if error.kind() == io::ErrorKind::WouldBlock));
    let missing = fixture
        .invoke(&["config-check"])
        .env_remove("PREFLIGHT_DB")
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("无法加载应用配置"));
    fixture.assert_redacted(&missing);
    fixture.assert_no_dependencies();
}

#[test]
fn product_preflight_needs_no_cursor_secret() {
    let fixture = Fixture::new();
    let bound = VALID.replace(
        "        enabled: true",
        "        enabled: true\n        product: precision-speed",
    );
    let product = |reference: &str| format!("{bound}      results_deployment_env: {reference}\n");
    for (settings, error) in [
        (product(APP_REF), "独立的大写部署秘密引用"),
        (product("lowercase"), "独立的大写部署秘密引用"),
        (product("null"), "平台设置格式无效"),
        (
            format!(
                "{}  products: {{unknown: {{}}}}\n",
                bound.split_once("  products:").unwrap().0
            ),
            "平台设置格式无效",
        ),
        (
            format!(
                "{}  products: {{precision_speed: []}}\n",
                bound.split_once("  products:").unwrap().0
            ),
            "平台设置格式无效",
        ),
        (
            bound.replace(
                "      candidates:",
                "      community_cursor_key_env: SYNTHETIC_CURSOR_REF\n      candidates:",
            ),
            "平台设置格式无效",
        ),
    ] {
        fixture.configure(&settings);
        fixture.assert_failure(&["config-check"], error);
        fixture.assert_failure(&["start"], error);
    }
    // 游标签名键已删除：只声明 product 就能通过预检，不需要任何游标秘密。
    fixture.configure(&bound);
    assert!(
        fixture
            .invoke(&["config-check"])
            .output()
            .unwrap()
            .status
            .success()
    );
    fixture.assert_no_dependencies();
}

#[test]
fn candidate_config_accepts_only_the_product_namespace() {
    let fixture = Fixture::new();
    // 下行源只在下发候选时必需：绑定产品的配置才校验它。
    let bound = VALID.replace(
        "        enabled: true",
        "        enabled: true\n        product: precision-speed",
    );
    for (settings, error) in [
        (VALID.replace("    apps:", "    speed_test_candidates: {ingress: unknown}\n    apps:"), "平台设置格式无效"),
        (VALID.replace("  products:", "  precision_speed_catalog: {sync_enabled: false}\n  products:"), "平台设置格式无效"),
        (VALID.replace("  products:", "        capabilities: {speed_test_candidates: false}\n  products:"), "旧配置键 capabilities 已退役"),
        (
            VALID.replace(
                "      candidates:\n        download_source: node\n        xdb_directory: '/synthetic-preflight-xdb'",
                "      candidates: null",
            ),
            "平台设置格式无效",
        ),
        // 下行方式没有缺省值：绑定了产品却没选、或选了直链却没给可用地址，都拒启。
        (
            bound.replace("        download_source: node\n", ""),
            "精准测速候选缺少 download_source",
        ),
        (
            bound.replace("download_source: node", "download_source: direct"),
            "精准测速直链下载源需要 download_url",
        ),
        (
            bound.replace("download_source: node", "download_source: mirror"),
            "平台设置格式无效",
        ),
        // 旧供应商取值不是别名：改名后写回旧值同样是未知枚举。
        (
            bound.replace("download_source: node", "download_source: tuna"),
            "平台设置格式无效",
        ),
        (
            bound.replace(
                "download_source: node",
                "download_source: direct\n        download_url: 'http://direct.example.invalid/ubuntu.iso'",
            ),
            "精准测速直链下载地址无效",
        ),
        (VALID.replace("        xdb_directory:", "        ingress: proxy\n        xdb_directory:"), "精准测速候选设置无效"),
        (VALID.replace("        xdb_directory:", "        ingress: direct\n        trusted_proxies: [127.0.0.1]\n        xdb_directory:"), "精准测速候选设置无效"),
        (VALID.replace("        xdb_directory:", "        requests_per_minute: 0\n        xdb_directory:"), "平台设置格式无效"),
    ] {
        fixture.configure(&settings);
        fixture.assert_failure(&["config-check", "--target", "start"], error);
        fixture.assert_failure(&["start"], error);
    }
    // 绑定产品后直链地址补齐即预检通过，不需要任何运行依赖。
    fixture.configure(&bound.replace(
        "download_source: node",
        "download_source: direct\n        download_url: 'https://direct.example.invalid/ubuntu.iso'",
    ));
    assert!(
        fixture
            .invoke(&["config-check"])
            .output()
            .unwrap()
            .status
            .success()
    );
    fixture.configure(&VALID.replace(
        "        xdb_directory:",
        "        ingress: proxy\n        trusted_proxies: [127.0.0.1]\n        xdb_directory:",
    ));
    assert!(
        fixture
            .invoke(&["config-check"])
            .output()
            .unwrap()
            .status
            .success()
    );
    fixture.assert_no_dependencies();
}

#[test]
fn public_egress_preflight_accepts_only_positive_limit() {
    let fixture = Fixture::new();
    for invalid in [
        "null",
        "[]",
        "{enabled: true}",
        "{enabled: null}",
        "{requests_per_minute: 0}",
        "{requests_per_minute: 1.5}",
        "{ingress: direct}",
        "{trusted_proxies: []}",
    ] {
        fixture.configure(&format!("{VALID}      public_egress: {invalid}\n"));
        fixture.assert_failure(&["config-check"], "平台设置格式无效");
        fixture.assert_failure(&["start"], "平台设置格式无效");
    }
    for valid in ["{}", "{requests_per_minute: 1}"] {
        fixture.configure(&format!("{VALID}      public_egress: {valid}\n"));
        assert!(
            fixture
                .invoke(&["config-check"])
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    fixture.assert_no_dependencies();
}

#[test]
fn common_config_errors_fail_preflight_and_real_entries_before_connections() {
    let fixture = Fixture::new();
    for (settings, category) in [
        (
            VALID.replace(
                "        enabled: true",
                "        enabled: true\n        product: wrong-product",
            ),
            // 产品键写错时直接给出合法取值，不停在笼统的「格式无效」。
            "应用产品声明无效：合法取值为 precision-speed、miniprogram-demo",
        ),
        (
            VALID.replace(APP_ID, &format!("' {APP_ID}'")),
            "微信 AppID 无效",
        ),
        (
            VALID.replace(APP_ID, &format!("'{APP_ID}\u{3000}'")),
            "微信 AppID 无效",
        ),
        (
            VALID.replace("private_files:", "synthetic-preflight-unknown-key:"),
            "平台设置格式无效",
        ),
        (
            VALID.replace("  platform:", "  miniapp_sessions: {}\n  platform:"),
            "平台设置格式无效",
        ),
        (
            VALID.replace("{enabled: true}", "{enabled: false, enabled: true}"),
            "无法加载应用配置",
        ),
        (
            VALID.replace(
                APP_ID,
                "'<%= get_env(name=\"synthetic-preflight-template-marker\") %>'",
            ),
            "无法加载应用配置",
        ),
    ] {
        fixture.configure(&settings);
        for name in [".yaml", "-.yaml"] {
            fs::copy(
                fixture.dir.path().join("fixture.yaml"),
                fixture.dir.path().join(name),
            )
            .unwrap();
        }
        for args in [
            &["config-check"][..],
            &["config-check", "--target", REAP],
            &["start", "--environment", "fixture", "--no-banner"],
            &["-efixture", "s", "--no-banner"],
            &["--environment=", "s"],
            &["-e=", "t", REAP],
            &["-e", "-", "s"],
            &["--environment", "-", "start"],
            &["task", "-e", "-", REAP],
            &["--environment=fixture", "task", REAP],
            &["-e", "fixture", "task", "--", REAP],
            &["task", "-e=fixture", REAP],
            &["t", "--environment=fixture", REAP],
            &["t", REAP, "-e", "fixture"],
        ] {
            fixture.assert_failure(args, category);
        }
        fixture.assert_no_dependencies();
    }
}

#[test]
fn preflight_and_start_reject_static_semantics_without_reading_app_secrets() {
    let fixture = Fixture::new();
    for (settings, category) in [
        (VALID.replace("xdb_directory:", "query_timeout_ms: 0\n        xdb_directory:"), "精准测速候选设置无效"),
        // 域默认全开，所以「有回调却没有消费者」必须由配置显式关掉两个消费方才成立。
        (VALID
            .replace(&format!("secret_env: {APP_REF}}}"), &format!("secret_env: {APP_REF}, callback: {{token_env: FIXTURE_TOKEN, encoding_aes_key_env: FIXTURE_AES}}}}"))
            .replace("  products:", "        platform: {content_safety: {media: {enabled: false}}, customer_service: {enabled: false}}\n  products:"),
            "缺少消费者"),
        (VALID.replace("  platform:", "  telemetry: {synthetic-preflight-unknown-key: 1}\n  platform:"), "链路追踪配置格式无效"),
        (VALID.replace("secret_env: SYNTHETIC_PREFLIGHT_APP_REF}", "secret_env: SYNTHETIC_PREFLIGHT_APP_REF, stable_token: true}").replace("  products:",
            "        platform:\n          profile:\n            privacy:\n              version: v1\n              purposes:\n                - {id: nickname, description: 合成昵称, dataTypes: [nickname]}\n                - {id: phone, description: 合成号码, dataTypes: [phone]}\n            phone:\n              claim_key_env: FIXTURE_CLAIM_KEY\n              current_key_version: 2\n              encryption_keys: [{version: 1, key_env: FIXTURE_PHONE_KEY}]\n  products:"),
            "手机号能力密钥配置无效"),
    ] {
        fixture.configure(&settings);
        fixture.assert_failure(&["config-check"], category);
        fixture.assert_failure(&["start"], category);
        fixture.assert_no_dependencies();
    }
}

#[test]
fn reap_checks_only_shared_structure_and_its_own_semantics() {
    let fixture = Fixture::new();
    let settings = VALID
        .replace(
            "redis: {enabled: true, uri_env: SYNTHETIC_PREFLIGHT_REDIS_REF}",
            "redis: {enabled: true}",
        )
        .replace(
            "xdb_directory:",
            "query_timeout_ms: 0\n        xdb_directory:",
        );
    // 回收目标只校验共享结构与自己那部分语义，读不到请求预算也不该因此拒启。
    fixture.configure_with_timeout(&settings, 0);
    let output = fixture
        .invoke(&["config-check", "--target", REAP])
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    fixture.assert_failure(&["config-check"], "Redis 连接配置无效");
    fixture.assert_no_dependencies();

    let runtime = fixture.invoke(&["task", REAP]).output().unwrap();
    assert_eq!(runtime.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&runtime.stderr).contains("DB(Conn("));
    assert!(
        fixture.database.accept().is_ok(),
        "有效回收配置才进入实际连接"
    );
    while fixture.database.accept().is_ok() {}

    fixture.configure(&settings.replace(
        "private_files: {enabled: true}",
        "private_files: {enabled: false}",
    ));
    fixture.assert_failure(&["config-check", "--target", REAP], "私有文件未启用");
    fixture.assert_failure(&["task", REAP], "私有文件未启用");
    fixture.assert_no_dependencies();

    fs::write(
        fixture.dir.path().join("fixture.local.yaml"),
        "storage:\n  kind: Local\n  path: synthetic-preflight-private-root\n",
    )
    .unwrap();
    fixture.configure(&settings);
    fixture.assert_failure(
        &["config-check", "--target", REAP],
        "私有文件需要独占绝对 Local 根目录",
    );
    fixture.assert_failure(&["task", REAP], "私有文件需要独占绝对 Local 根目录");
    fixture.assert_no_dependencies();
}

#[test]
fn doctor_and_other_task_commands_keep_their_existing_scope() {
    let fixture = Fixture::new();
    fixture.configure(&VALID.replace(APP_ID, &format!("' {APP_ID}'")));
    fs::copy(
        fixture.dir.path().join("fixture.yaml"),
        fixture.dir.path().join("config-check.yaml"),
    )
    .unwrap();
    for args in [
        &["doctor", "--environment", "fixture"][..],
        &["task", "some_other_task", REAP],
        &["task", "-", REAP],
        &["task", "some_other_task", "doctor"],
        &["task", "some_other_task", "config-check"],
        &["-e", "config-check", "task", "some_other_task"],
        &["task"],
    ] {
        let output = fixture
            .invoke(args)
            .env("PREFLIGHT_DB", "invalid://synthetic")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let error = String::from_utf8_lossy(&output.stderr);
        if args[0] == "doctor" {
            assert!(error.contains("无法完成检查"), "{args:?}: {error}");
            assert!(!error.contains("invalid://synthetic"));
        } else {
            assert!(error.contains("DB(Conn("), "{args:?}: {error}");
        }
        fixture.assert_redacted(&output);
    }
    fixture.assert_no_dependencies();
}

#[test]
fn clap_still_controls_runtime_help_and_invalid_options() {
    let fixture = Fixture::new();
    fixture.configure(&VALID.replace(APP_ID, &format!("' {APP_ID}'")));
    for args in [
        &["help", "start"][..],
        &["start", "--help"],
        &["-efixture", "s", "-h"],
        &["t", REAP, "--help"],
        &["doctor", "--help"],
        &["help", "config-check"],
        &["config-check", "--help"],
    ] {
        let output = fixture.invoke(args).output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        assert!(output.stderr.is_empty(), "{args:?}");
    }
    for args in [
        &["start", "--this-option-is-invalid"][..],
        &["start", "--port", "not-a-number"],
        &["task", "--environment", "--help", REAP],
        &["config-check", "--target", "unsupported"],
    ] {
        let output = fixture.invoke(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(!String::from_utf8_lossy(&output.stderr).contains("微信 AppID 无效"));
        fixture.assert_redacted(&output);
    }
    fixture.assert_no_dependencies();
}
