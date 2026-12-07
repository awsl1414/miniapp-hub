use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, header},
};
use serde_json::Value;
use tower::ServiceExt;

#[path = "precision_speed_candidates_cli.rs"]
mod cli;
#[path = "../fixtures/precision_speed/candidates.rs"]
pub(super) mod fixture;

#[tokio::test]
async fn standard_candidates_anonymous_closed_and_isolated() {
    crate::common::db::Scope::run(async |scope| {
        let (router, wechat) = fixture::router(scope.db().clone(), fixture::settings(2)).await?;
        let fetch = |method: Method,
                     app_and_query: &str,
                     auth: bool,
                     expected: u16,
                     code: &str,
                     keys: &'static [(&'static str, &'static str)]| {
            let (app, query) = app_and_query.split_once('?').unwrap_or((app_and_query, ""));
            let mut request = Request::builder()
                .method(method.clone())
                .uri(format!(
                    "/api/v1/apps/{app}/precision-speed/candidates?{query}"
                ))
                .header("x-request-id", "caller-marker");
            if auth {
                request = request
                    .header("Authorization", "PrecisionGuest foreign-credential")
                    .header("Authorization", "Bearer invalid");
            }
            let call = router.clone().oneshot(request.body(Body::empty()).unwrap());
            let code = code.to_owned();
            async move {
                let response = call.await.unwrap();
                assert_eq!(response.status(), expected);
                assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
                assert_ne!(response.headers()["x-request-id"], "caller-marker");
                assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
                assert!(!response.headers().contains_key(header::WWW_AUTHENTICATE));
                if expected == 429 {
                    assert!(
                        (1..=60).contains(
                            &response.headers()[header::RETRY_AFTER]
                                .to_str()
                                .unwrap()
                                .parse::<u64>()
                                .unwrap()
                        )
                    );
                } else {
                    assert!(!response.headers().contains_key(header::RETRY_AFTER));
                }
                let body = to_bytes(response.into_body(), 4096).await.unwrap();
                if method == Method::HEAD {
                    assert!(body.is_empty());
                } else {
                    let body: Value = serde_json::from_slice(&body).unwrap();
                    assert_eq!(body["code"], code);
                    assert!(body["message"].as_str().is_some_and(|v| !v.is_empty()));
                    assert_eq!(body.as_object().unwrap().len(), 3);
                    if expected == 422 {
                        // 查询键被拒绝时必须回显具体键名：开发者看不到工具自己追加的参数。
                        let issues = body["details"]["issues"].as_array().unwrap();
                        let actual: Vec<_> = issues
                            .iter()
                            .map(|issue| {
                                (
                                    issue["key"].as_str().unwrap(),
                                    issue["reason"].as_str().unwrap(),
                                )
                            })
                            .collect();
                        assert_eq!(actual, keys);
                        for issue in issues {
                            assert_eq!(issue["field"], "query");
                            assert_eq!(issue.as_object().unwrap().len(), 3);
                        }
                    } else {
                        assert_eq!(body.get("details"), Some(&Value::Null));
                    }
                    assert!(!body.to_string().contains("credential"));
                }
            }
        };
        for (request, expected, code, keys) in [
            ("candidate-a?useIpHint=%FF", 400, "bad_request", &[][..]),
            (
                "candidate-a?unknown=x&useIpHint=%",
                400,
                "bad_request",
                &[][..],
            ),
            (
                "candidate-a?network_type=wifi",
                422,
                "invalid_input",
                &[("network_type", "unknown")][..],
            ),
            (
                "candidate-a?useIpHint=true&use%49pHint=false",
                422,
                "invalid_input",
                &[("useIpHint", "invalid")][..],
            ),
            (
                "candidate-a?hasSystemProxy=False",
                422,
                "invalid_input",
                &[("hasSystemProxy", "invalid")][..],
            ),
            // 旧 snake_case 键不保留别名：按未知键回显后拒绝。
            (
                "candidate-a?use_ip_hint=true&has_system_proxy=true",
                422,
                "invalid_input",
                &[("use_ip_hint", "unknown"), ("has_system_proxy", "unknown")][..],
            ),
            // 微信开发者工具在 redirect=manual 时自动追加的参数，真机不带。
            (
                "candidate-a?_wx_redirect=manual",
                422,
                "invalid_input",
                &[("_wx_redirect", "unknown")][..],
            ),
            (
                "candidate-a?_wx_redirect=manual&network_type=wifi",
                422,
                "invalid_input",
                &[("_wx_redirect", "unknown"), ("network_type", "unknown")][..],
            ),
            ("candidate-platform?useIpHint=%", 404, "not_found", &[][..]),
            ("candidate-disabled", 404, "not_found", &[][..]),
            ("candidate-unknown", 404, "not_found", &[][..]),
            ("candidate-a", 503, "service_unavailable", &[][..]),
            (
                "candidate-a?useIpHint=true&hasSystemProxy=false",
                503,
                "service_unavailable",
                &[][..],
            ),
            ("candidate-a", 429, "too_many_requests", &[][..]),
            ("candidate-b", 503, "service_unavailable", &[][..]),
        ] {
            fetch(Method::GET, request, false, expected, code, keys).await;
        }
        fetch(Method::HEAD, "candidate-a", true, 429, "", &[]).await;
        fetch(Method::HEAD, "candidate-b", true, 503, "", &[]).await;
        let login = router
            .clone()
            .oneshot(
                Request::post("/api/v1/apps/candidate-b/platform/auth/sessions")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"code":"candidate-fixture-login"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(login.status(), 201);
        let login: Value =
            serde_json::from_slice(&to_bytes(login.into_body(), 4096).await.unwrap()).unwrap();
        let token = format!("Bearer {}", login["token"].as_str().unwrap());
        let call = |suffix: &str| {
            router.clone().oneshot(
                Request::get(format!("/api/v1/apps/candidate-a/{suffix}"))
                    .header(header::AUTHORIZATION, &token)
                    .body(Body::empty())
                    .unwrap(),
            )
        };
        // 跨应用令牌必须被拒。`/me` 已随平台下移退役（404），失去区分「令牌无效」与
        // 「路径不存在」的能力，改用同组仍存在的本人入口。
        assert_eq!(call("platform/auth/me").await.unwrap().status(), 401);
        let anonymous = call("precision-speed/candidates").await.unwrap();
        assert_eq!(anonymous.status(), 429);
        assert!(!anonymous.headers().contains_key(header::WWW_AUTHENTICATE));
        assert_eq!(wechat.exchanges(), 1);
        let removed = router
            .oneshot(
                Request::builder()
                    .uri("/api/v1/apps/candidate-a/speed-test-candidates")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(removed.status(), 404);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn unknown_query_keys_are_echoed_within_the_echo_budget() {
    crate::common::db::Scope::run(async |scope| {
        let (router, _) = fixture::router(scope.db().clone(), fixture::settings(2)).await?;
        let many = (0..20)
            .map(|index| format!("k{index}=1"))
            .collect::<Vec<_>>()
            .join("&");
        for (raw, expected_len, expected_first) in [
            // 超长键名截断到 64 字节并以 `...` 标记，不让客户端用长键放大响应。
            (
                format!("{}=1", "k".repeat(200)),
                1usize,
                format!("{}...", "k".repeat(61)),
            ),
            // NUL、换行和 DEL 都不是可打印 ASCII，回显时换成 `?`，不原样注入。
            ("%00%0A%7F=1".to_owned(), 1, "???".to_owned()),
            // 未知键回显最多 16 条。
            (many, 16, "k0".to_owned()),
        ] {
            let response = router
                .clone()
                .oneshot(
                    Request::get(format!(
                        "/api/v1/apps/candidate-a/precision-speed/candidates?{raw}"
                    ))
                    .body(Body::empty())
                    .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), 422, "{raw}");
            let body: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 16 * 1024).await.unwrap())
                    .unwrap();
            let issues = body["details"]["issues"].as_array().unwrap();
            assert_eq!(issues.len(), expected_len, "{raw}");
            assert_eq!(issues[0]["key"], expected_first, "{raw}");
            assert_eq!(issues[0]["field"], "query");
            assert_eq!(issues[0]["reason"], "unknown");
        }
        Ok(())
    })
    .await
    .unwrap();
}

/// 三个产品分组各自受一个门控制：社区部署开关关闭时整组不存在，成绩缺部署秘密时只关成绩组。
///
/// 候选组在这里只用来证明「路由仍在」：夹具没有装配候选运行时，请求走到处理器后按 `503` 结束，
/// 与「路径不存在」的 `404` 区分得开。
#[tokio::test]
async fn product_gates_open_and_close_their_own_group_only() {
    use axum::http::StatusCode;
    use serde_json::json;

    crate::common::db::Scope::run(async |scope| {
        let status = |router: axum::Router, method: Method, path: String| async move {
            router
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap()
                .status()
        };
        let base = "/api/v1/apps/candidate-a/precision-speed";

        // 默认夹具：社区开、成绩组缺 `results_deployment_env`。
        let (router, _) = fixture::router(scope.db().clone(), fixture::settings(2)).await?;
        assert_eq!(
            status(router.clone(), Method::GET, format!("{base}/candidates")).await,
            StatusCode::SERVICE_UNAVAILABLE,
            "候选组路由必须存在"
        );
        assert_eq!(
            status(
                router.clone(),
                Method::GET,
                format!("{base}/community/posts")
            )
            .await,
            StatusCode::OK
        );
        for (method, suffix) in [
            (Method::GET, "/leaderboard"),
            (Method::GET, "/me/results"),
            (Method::POST, "/comparisons"),
            (Method::POST, "/guest-credentials"),
        ] {
            assert_eq!(
                status(router.clone(), method, format!("{base}{suffix}")).await,
                StatusCode::SERVICE_UNAVAILABLE,
                "缺 results_deployment_env 时成绩组必须 503：{suffix}"
            );
        }

        // 社区部署开关关闭：整组不挂载，其余分组不受影响。
        let mut settings = fixture::settings(2);
        settings["products"]["precision_speed"]["community"] = json!({"enabled": false});
        let (router, _) = fixture::router(scope.db().clone(), settings).await?;
        for suffix in [
            "/community/posts",
            "/community/topics",
            "/community/me/context",
            "/community/me/drafts/d/images",
        ] {
            assert_eq!(
                status(router.clone(), Method::GET, format!("{base}{suffix}")).await,
                StatusCode::NOT_FOUND,
                "社区关闭时整组必须 404：{suffix}"
            );
        }
        assert_eq!(
            status(router.clone(), Method::GET, format!("{base}/candidates")).await,
            StatusCode::SERVICE_UNAVAILABLE,
            "社区关闭不得连带影响候选组"
        );
        Ok(())
    })
    .await
    .unwrap();
}
