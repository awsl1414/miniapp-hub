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
        let fetch = |method: Method, app_and_query: &str, auth: bool, expected: u16, code: &str| {
            let (app, query) = app_and_query.split_once('?').unwrap_or((app_and_query, ""));
            let mut request = Request::builder()
                .method(method.clone())
                .uri(format!(
                    "/api/v1/apps/{app}/precision-speed/speed-tests/candidates?{query}"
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
                    assert_eq!(body.get("details"), Some(&Value::Null));
                    assert!(!body.to_string().contains("credential"));
                }
            }
        };
        for (request, expected, code) in [
            ("candidate-a?use_ip_hint=%FF", 400, "bad_request"),
            ("candidate-a?unknown=x&use_ip_hint=%", 400, "bad_request"),
            ("candidate-a?network_type=wifi", 422, "invalid_input"),
            (
                "candidate-a?use_ip_hint=true&use%5fip_hint=false",
                422,
                "invalid_input",
            ),
            ("candidate-a?has_system_proxy=False", 422, "invalid_input"),
            ("candidate-platform?use_ip_hint=%", 404, "not_found"),
            ("candidate-disabled", 404, "not_found"),
            ("candidate-unknown", 404, "not_found"),
            ("candidate-a", 503, "service_unavailable"),
            (
                "candidate-a?use_ip_hint=true&has_system_proxy=false",
                503,
                "service_unavailable",
            ),
            ("candidate-a", 429, "too_many_requests"),
            ("candidate-b", 503, "service_unavailable"),
        ] {
            fetch(Method::GET, request, false, expected, code).await;
        }
        fetch(Method::HEAD, "candidate-a", true, 429, "").await;
        fetch(Method::HEAD, "candidate-b", true, 503, "").await;
        let login = router
            .clone()
            .oneshot(
                Request::post("/api/v1/apps/candidate-b/sessions")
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
        assert_eq!(call("me").await.unwrap().status(), 401);
        let anonymous = call("precision-speed/speed-tests/candidates")
            .await
            .unwrap();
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
