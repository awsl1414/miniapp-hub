use super::*;
use crate::platform::query::KeyReason;

fn rejected(case: &str) -> Vec<(String, KeyReason)> {
    match Selection::parse(Some(case)).unwrap_err() {
        CandidateError::InvalidInput(issues) => issues
            .into_iter()
            .map(|issue| (issue.key().to_owned(), issue.reason()))
            .collect(),
        other => panic!("{case} 期望查询键被拒绝，实际 {other:?}"),
    }
}

fn rejected_keys(case: &str) -> Vec<String> {
    rejected(case).into_iter().map(|(key, _)| key).collect()
}

#[test]
fn query_syntax_is_checked_before_semantics_and_decoded_keys_are_unique() {
    for case in [
        "use_ip_hint=%",
        "use_ip_hint=%FF",
        "use_ip_hint=%XY",
        "use_ip_hint",
        "use_ip_hint=true&",
        "unknown=x&broken=%0",
    ] {
        assert_eq!(
            Selection::parse(Some(case)).unwrap_err(),
            CandidateError::BadRequest
        );
    }
    for case in [
        "use_ip_hint=1",
        "has_system_proxy=False",
        "network_type=wifi",
        "use_ip_hint=true&use%5fip_hint=true",
        "has_system_proxy=false&has_system_proxy=true",
    ] {
        assert!(!rejected(case).is_empty(), "{case} 应带回显的查询键问题");
    }
    let general = Selection::parse(None).unwrap();
    assert_eq!(general.has_system_proxy, None);
    assert!(!general.use_ip_hint);
    let explicit = Selection::parse(Some("use_ip_hint=%74rue&has_system_proxy=false")).unwrap();
    assert_eq!(explicit.has_system_proxy, Some(false));
    assert!(explicit.use_ip_hint);
}

#[test]
fn rejected_query_keys_are_echoed_with_their_own_reason() {
    // 微信开发者工具会自动追加的参数：开发者看不到它，只能靠回显定位。
    assert_eq!(
        rejected("_wx_redirect=manual"),
        [("_wx_redirect".to_owned(), KeyReason::Unknown)]
    );
    // 未知键逐条列出，不合并，也不丢掉原始顺序。
    assert_eq!(
        rejected("_wx_redirect=manual&network_type=wifi&x=1"),
        [
            ("_wx_redirect".to_owned(), KeyReason::Unknown),
            ("network_type".to_owned(), KeyReason::Unknown),
            ("x".to_owned(), KeyReason::Unknown),
        ]
    );
    // 已声明的键取非法值与重复出现都算 invalid，仍然带键名。
    assert_eq!(
        rejected("has_system_proxy=yes&use_ip_hint=1"),
        [
            ("has_system_proxy".to_owned(), KeyReason::Invalid),
            ("use_ip_hint".to_owned(), KeyReason::Invalid),
        ]
    );
    assert_eq!(
        rejected("use_ip_hint=true&use_ip_hint=false"),
        [("use_ip_hint".to_owned(), KeyReason::Invalid)]
    );
    // 编码后的键名回显解码结果，调用方能和客户端发的键对上。
    assert_eq!(rejected_keys("use%5fip_hint=1"), ["use_ip_hint"]);
    // 回显配额：最多 16 个键，键名最多 64 字节，非可打印字符换成 `?`。
    let raw = (0..20)
        .map(|index| format!("k{index}=1"))
        .collect::<Vec<_>>()
        .join("&");
    let keys = rejected_keys(&raw);
    assert_eq!(keys.len(), 16);
    assert_eq!(keys[15], "k15");
    let long = format!("{}=1", "a".repeat(200));
    let echoed = rejected_keys(&long);
    assert_eq!(echoed[0].len(), 64);
    assert!(echoed[0].ends_with("..."));
    assert_eq!(rejected_keys("%E4%B8%AD=1"), ["?"]);
}

#[tokio::test]
async fn only_consent_and_non_proxy_requests_with_trusted_sources_reach_offline_lookup() {
    struct Regions(Mutex<Vec<IpAddr>>);
    #[async_trait::async_trait]
    impl RegionLookup for Regions {
        async fn lookup(&self, ip: IpAddr) -> Option<RegionHint> {
            self.0.lock().unwrap().push(ip);
            Some(RegionHint::default())
        }
    }
    let regions = Regions(Mutex::new(Vec::new()));
    let peer: SocketAddr = "127.0.0.1:123".parse().unwrap();
    let ingress = Ingress::validate(IngressMode::Proxy, &[peer.ip()])
        .ok()
        .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert("x-forwarded-for", "8.8.4.4".parse().unwrap());
    assert!(
        Selection {
            use_ip_hint: true,
            has_system_proxy: None
        }
        .hint(&ingress, &regions, Some(peer), &headers)
        .await
        .is_none()
    );
    for address in ["8.8.4.4", "2400:3200::1"] {
        headers.insert("x-precision-speed-client-ip", address.parse().unwrap());
        for (query, permitted) in [
            ("", false),
            ("has_system_proxy=false&use_ip_hint=false", false),
            ("has_system_proxy=true&use_ip_hint=true", false),
            ("has_system_proxy=false&use_ip_hint=true", true),
            ("use_ip_hint=true", true),
        ] {
            assert_eq!(
                Selection::parse(Some(query))
                    .unwrap()
                    .hint(&ingress, &regions, Some(peer), &headers)
                    .await
                    .is_some(),
                permitted
            );
        }
    }
    for address in [
        "192.31.196.1",
        "192.52.193.1",
        "192.175.48.1",
        "2620:4f:8000::1",
    ] {
        headers.insert("x-precision-speed-client-ip", address.parse().unwrap());
        assert!(
            Selection::parse(Some("use_ip_hint=true"))
                .unwrap()
                .hint(&ingress, &regions, Some(peer), &headers)
                .await
                .is_none()
        );
    }
    assert_eq!(regions.0.lock().unwrap().len(), 4);
}

#[tokio::test]
async fn shared_ingress_never_shares_availability_or_quota_with_egress() {
    use crate::{
        miniapps::precision_speed::public_egress::{PublicEgress, PublicEgressError},
        platform::applications::{Product, ProductBindings},
    };
    use sea_orm::prelude::Uuid;

    let app = Binding::new(
        AppId::new(Uuid::from_u128(1)).unwrap(),
        "speed-a".into(),
        "wx-speed-a".into(),
    )
    .unwrap();
    let products =
        ProductBindings::register(&[(app.clone(), true, Some(Product::PrecisionSpeed))]).unwrap();
    let settings: CandidateSettings = serde_json::from_str(
        r#"{"ingress":"direct","requests_per_minute":1,"download_source":"node"}"#,
    )
    .unwrap();
    let ingress = Arc::new(settings.validated_ingress().unwrap());
    let egress = PublicEgress::new(
        serde_json::from_str(r#"{"requests_per_minute":2}"#).unwrap(),
        Arc::clone(&ingress),
        &products,
        [app.id()],
    );
    let ip: IpAddr = "8.8.4.4".parse().unwrap();
    let peer = Some(SocketAddr::new(ip, 123));
    let headers = HeaderMap::new();
    assert_eq!(egress.read(app.id(), None, peer, &headers), Ok(ip));

    let candidates = CandidateRuntime::prepare_with_ingress(
        settings,
        Arc::clone(&ingress),
        [&app].into_iter(),
        None,
    )
    .await
    .unwrap();
    assert!(Arc::ptr_eq(&ingress, &candidates.ingress));
    assert!(matches!(
        candidates.read(app.id(), None, peer, &headers).await,
        Err(CandidateError::Unavailable)
    ));
    assert!(matches!(
        candidates.read(app.id(), None, peer, &headers).await,
        Err(CandidateError::Limited(1..=60))
    ));
    assert_eq!(egress.read(app.id(), None, peer, &headers), Ok(ip));
    assert!(matches!(
        egress.read(app.id(), None, peer, &headers),
        Err(PublicEgressError::Limited(1..=60))
    ));
}

#[test]
fn candidate_settings_keep_the_existing_ingress_and_budget_contract() {
    for raw in [
        r#"{"ingress":"proxy"}"#,
        r#"{"ingress":"direct","trusted_proxies":["127.0.0.1"]}"#,
        r#"{"trusted_proxies":["127.0.0.1"]}"#,
        r#"{"ingress":"proxy","trusted_proxies":["::ffff:0.0.0.0"]}"#,
        r#"{"query_timeout_ms":0}"#,
        r#"{"query_timeout_ms":1501}"#,
    ] {
        assert!(
            serde_json::from_str::<CandidateSettings>(raw)
                .unwrap()
                .validate()
                .is_err(),
            "{raw}"
        );
    }
    assert!(serde_json::from_str::<CandidateSettings>(r#"{"ingress":"invalid"}"#).is_err());
    assert!(
        CandidateSettings::default()
            .validated_ingress()
            .unwrap()
            .is_unknown()
    );
    assert!(
        serde_json::from_str::<CandidateSettings>(
            r#"{"ingress":"proxy","trusted_proxies":["127.0.0.1"],"query_timeout_ms":1500,"download_source":"node"}"#,
        )
        .unwrap()
        .validate()
        .is_ok()
    );
}

/// 下行源只接受三个字面值，写错即解析失败，不会被当成未知键悄悄忽略。
#[test]
fn candidate_settings_reject_other_download_source_spellings() {
    for raw in [
        r#"{"download_source":"mirror"}"#,
        r#"{"download_source":"Tuna"}"#,
        r#"{"download_source":"TUNA"}"#,
        r#"{"download_source":"tuna "}"#,
        r#"{"download_source":"Apple"}"#,
        r#"{"download_source":"applecdn"}"#,
    ] {
        assert!(
            serde_json::from_str::<CandidateSettings>(raw).is_err(),
            "{raw}"
        );
    }
}

/// 下行源没有缺省值：缺它、选了镜像却没给可用地址、填了坏地址，都在启动预检拒启。
/// 这个校验只在真的要下发候选时执行，见 `startup::Settings::validate`。
///
/// `tuna` 与 `apple` 各有一份地址键，但共用同一份判据：同一组坏地址对两个来源都必须
/// 被拒，只要有一边放行，就说明有人复制出了第二套校验。
#[test]
fn candidate_settings_require_an_explicit_and_valid_download_source() {
    for (source, key) in [("tuna", "mirror_url"), ("apple", "apple_mirror_url")] {
        assert!(
            serde_json::from_str::<CandidateSettings>(&format!(
                r#"{{"download_source":"{source}"}}"#
            ))
            .unwrap()
            .download()
            .is_err(),
            "{source} 缺地址应拒启"
        );
        for mirror in [
            "http://mirror.example.invalid/ubuntu.iso",
            "https://mirror.example.invalid/ubuntu.iso?size=1",
            "/ubuntu.iso",
            // 必须有路径：裸 origin 与根路径不构成一次下载，前端 DTO 会整批拒绝。
            "https://mirror.example.invalid",
            "https://mirror.example.invalid/",
            "https://updates.cdn-apple.com",
            "https://updates.cdn-apple.com/",
            "https://updates.cdn-apple.com/2026FallFCS/a.ipsw?x=1",
        ] {
            assert!(
                serde_json::from_str::<CandidateSettings>(&format!(
                    r#"{{"download_source":"{source}","{key}":"{mirror}"}}"#
                ))
                .unwrap()
                .download()
                .is_err(),
                "{source} 应拒绝 {mirror}"
            );
        }
    }
    for raw in [
        r#"{}"#,
        // 选了 apple 却只给了 TUNA 的地址：两份地址不互相顶替。
        r#"{"download_source":"apple","mirror_url":"https://mirror.example.invalid/ubuntu.iso"}"#,
        // `node` 模式不读镜像地址，但填了仍然校验，写错同样拒启（两份都算）。
        r#"{"download_source":"node","mirror_url":"https://mirror.example.invalid/a#b"}"#,
        r#"{"download_source":"node","apple_mirror_url":"https://updates.cdn-apple.com"}"#,
    ] {
        assert!(
            serde_json::from_str::<CandidateSettings>(raw)
                .unwrap()
                .download()
                .is_err(),
            "{raw}"
        );
    }
    for raw in [
        r#"{"download_source":"node"}"#,
        r#"{"download_source":"node","mirror_url":"https://mirror.example.invalid/ubuntu.iso"}"#,
        r#"{"download_source":"tuna","mirror_url":"https://mirror.example.invalid/ubuntu.iso"}"#,
        r#"{"download_source":"apple","apple_mirror_url":"https://updates.cdn-apple.com/2026FallFCS/f1cb4dfc/iPhone17,3_27.2.1_24B156_Restore.ipsw"}"#,
    ] {
        assert!(
            serde_json::from_str::<CandidateSettings>(raw)
                .unwrap()
                .download()
                .is_ok(),
            "{raw}"
        );
    }
}

/// `apple` 与 `tuna` 解析出来的是同一条镜像路径，只差标签与地址：`DownloadPlan` 只有
/// `Mirror` / `Node` 两个分支，加来源不得长出第二个测量实现。
#[test]
fn apple_source_resolves_to_the_mirror_plan_with_its_own_label() {
    const APPLE: &str =
        "https://updates.cdn-apple.com/2026FallFCS/f1cb4dfc/iPhone17,3_27.2.1_24B156_Restore.ipsw";
    let apple = serde_json::from_value::<CandidateSettings>(serde_json::json!({
        "download_source": "apple",
        "apple_mirror_url": APPLE,
    }))
    .unwrap()
    .download()
    .unwrap();
    assert_eq!(
        apple,
        DownloadPlan::Mirror {
            url: APPLE.to_owned(),
            source: MirrorSource::Apple,
        }
    );
    assert_eq!(apple.token(), "apple");
}

/// 镜像源默认关闭，但开关要能开：启用时必须在启动日志里点名已知风险，否则运维会
/// 以为公共镜像站仍能当测速靶，把失败当成自己的网络问题。
///
/// Apple CDN 的实测结论与 TUNA 相反（不按 Referer 封），所以两条警告必须分开：
/// 拿封禁文案吓 Apple 部署会让运维去查一个不存在的现象。
#[test]
fn mirror_source_warns_about_the_known_public_mirror_bans() {
    let filter = tracing_subscriber::EnvFilter::try_new("miniapp_hub=warn").expect("过滤指令合法");
    let quiet = crate::telemetry::capture(&filter, || {
        CandidateSettings::warn_mirror_risk(&DownloadPlan::Node);
    });
    assert!(quiet.is_empty(), "节点模式不该告警：{quiet}");
    let mirror = DownloadPlan::mirror(
        "https://mirror.example.invalid/ubuntu.iso",
        MirrorSource::Tuna,
    )
    .expect("夹具镜像地址合法");
    let logs = crate::telemetry::capture(&filter, || {
        CandidateSettings::warn_mirror_risk(&mirror);
    });
    assert!(
        logs.contains("precision_speed_mirror_download_source_enabled"),
        "启用镜像源应有稳定事件名：{logs}"
    );
    assert!(
        logs.contains("source=\"tuna\""),
        "事件必须用字段区分是哪个镜像源：{logs}"
    );
    assert!(
        logs.contains(
            "公共镜像站可能按 Referer 或频率封禁微信小程序流量，启用前请先用真实小程序验证"
        ),
        "启动日志必须点名镜像源的封禁风险：{logs}"
    );
}

/// Apple CDN 走同一条镜像路径，但不打 warn：实测不按 Referer 封，上面那条“先拿真实
/// 小程序验证”的风险在它身上不存在；固件路径失效属于配置维护，变 404 会直接体现为
/// 测速失败，不值得每条启动都刷一条警告。
#[test]
fn apple_source_does_not_warn_because_it_does_not_ban_referer() {
    let filter = tracing_subscriber::EnvFilter::try_new("miniapp_hub=warn").expect("过滤指令合法");
    let apple = DownloadPlan::mirror(
        "https://updates.cdn-apple.com/2026FallFCS/f1cb4dfc/iPhone17,3_27.2.1_24B156_Restore.ipsw",
        MirrorSource::Apple,
    )
    .expect("夹具 Apple 地址合法");
    let logs = crate::telemetry::capture(&filter, || {
        CandidateSettings::warn_mirror_risk(&apple);
    });
    assert!(
        logs.is_empty(),
        "Apple 源没有需要运维先验证的运行期风险，不该告警：{logs}"
    );
}

#[tokio::test]
async fn n01_synthetic_publication_only_through_real_route_and_bound_app() {
    use crate::{
        app::App, miniapps::precision_speed::catalog::publication_gate::tests as fixture,
        platform::runtime::PlatformRuntime,
    };
    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request, StatusCode},
    };
    use loco_rs::{app::Hooks, environment::Environment};
    use sea_orm::{DatabaseConnection, prelude::Uuid};
    use serde_json::json;
    use tower::ServiceExt;

    struct Synthetic;
    #[async_trait::async_trait]
    impl PublicationReader for Synthetic {
        async fn current(
            &self,
            _: &Binding,
            _: Option<&RegionHint>,
            _: u64,
        ) -> std::result::Result<Option<CurrentPublication>, Unavailable> {
            // 故意对另一应用也返回 A 的事实，核验发布门仍拒绝跨应用投影。
            Ok(Some(CurrentPublication {
                snapshot: fixture::fixture(),
                hub_url: fixture::HUB.into(),
            }))
        }
    }

    let mut config = App::load_config(&Environment::Test).await.unwrap();
    let apps = [
        ("ps-a", fixture::APP, true, true),
        ("ps-b", "wxFixtureB", true, true),
        ("platform", "wxPlatform", true, false),
        ("disabled", "wxDisabled", false, true),
    ];
    let bindings: Vec<_> = apps
        .iter()
        .enumerate()
        .map(|(i, (key, wx, ..))| {
            Binding::new(
                AppId::new(Uuid::from_u128(i as u128 + 1)).unwrap(),
                (*key).into(),
                (*wx).into(),
            )
            .unwrap()
        })
        .collect();
    config.settings = Some(
        json!({"platform":{"apps":apps.iter().zip(&bindings).map(|((key, wx, enabled, bound), binding)| {
        let mut app = json!({"key":key,"id":binding.id().as_uuid(),"enabled":enabled,"wechat":{"app_id":wx,"secret_env":"SYNTHETIC_APP_SECRET"}});
        if *bound { app["product"] = json!("precision-speed"); }
        app
    }).collect::<Vec<_>>()}}),
    );
    let ctx = App::after_context(
        AppContext::builder(Environment::Test, DatabaseConnection::default(), config).build(),
    )
    .await
    .unwrap();
    crate::app::startup_tests::stage_synthetic_auth(&ctx);
    PlatformRuntime::assemble_with(&ctx, async |_, _, _, _| Ok(()))
        .await
        .unwrap();
    let mut runtime = CandidateRuntime::prepare(
        serde_json::from_value(json!({
            "download_source": "tuna",
            "mirror_url": fixture::MIRROR,
        }))
        .unwrap(),
        bindings[..2].iter(),
        Some(Arc::new(Synthetic)),
    )
    .await
    .unwrap();
    runtime.fixture_now = Some(fixture::NOW);
    ctx.shared_store.insert(Arc::new(runtime));
    let router = App::routes(&ctx)
        .to_router::<App>(ctx, axum::Router::new())
        .unwrap();
    let fetch = |method: Method, app: &str, auth: bool| {
        let mut request = Request::builder().method(method).uri(format!(
            "/api/v1/apps/{app}/precision-speed/speed-tests/candidates"
        ));
        if auth {
            request = request
                .header("authorization", "PrecisionGuest synthetic-wrong-app")
                .header("authorization", "Bearer invalid");
        }
        router.clone().oneshot(
            request
                .header("x-request-id", "synthetic-caller-id")
                .body(Body::empty())
                .unwrap(),
        )
    };
    let mut previous = None;
    for auth in [false, true] {
        let response = fetch(Method::GET, "ps-a", auth).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_ne!(response.headers()["x-request-id"], "synthetic-caller-id");
        assert!(!response.headers().contains_key("www-authenticate"));
        let actual: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 32768).await.unwrap()).unwrap();
        let expected = fixture::fixture()
            .project_fixture(fixture::APP, fixture::HUB, fixture::NOW, &fixture::mirror())
            .unwrap();
        assert_eq!(actual, serde_json::to_value(expected).unwrap());
        if let Some(previous) = previous.replace(actual.clone()) {
            assert_eq!(actual, previous);
        }
    }
    for (app, status) in [
        ("ps-a", 200),
        ("ps-b", 503),
        ("platform", 404),
        ("disabled", 404),
    ] {
        let response = fetch(Method::HEAD, app, true).await.unwrap();
        assert_eq!(response.status(), status);
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_ne!(response.headers()["x-request-id"], "synthetic-caller-id");
        assert!(
            to_bytes(response.into_body(), 1024)
                .await
                .unwrap()
                .is_empty()
        );
    }
}
