use super::*;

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
        assert_eq!(
            Selection::parse(Some(case)).unwrap_err(),
            CandidateError::InvalidInput
        );
    }
    let general = Selection::parse(None).unwrap();
    assert_eq!(general.has_system_proxy, None);
    assert!(!general.use_ip_hint);
    let explicit = Selection::parse(Some("use_ip_hint=%74rue&has_system_proxy=false")).unwrap();
    assert_eq!(explicit.has_system_proxy, Some(false));
    assert!(explicit.use_ip_hint);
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
    let ingress = Ingress::Proxy(vec![peer.ip()]);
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
    assert_eq!(regions.0.lock().unwrap().len(), 4);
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
        CandidateSettings::default(),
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
            .project_fixture(fixture::APP, fixture::HUB, fixture::NOW)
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
