use std::sync::Mutex;

use sea_orm::DatabaseConnection;
use serde_json::{Value, json};

use super::*;
use crate::{
    integrations::wechat::{SecretReadError, SecretReader, WechatClient},
    miniapps::precision_speed::community::Community,
    platform::{auth::Dependencies, runtime::ControlledDependencies},
};

#[derive(Default)]
struct Reader {
    cursor: Option<&'static str>,
    reads: Mutex<Vec<String>>,
}

impl SecretReader for Reader {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        self.reads.lock().unwrap().push(name.to_owned());
        match name {
            "SYNTHETIC_APP_SECRET" => Ok("synthetic-wechat".into()),
            "SYNTHETIC_CURSOR" => self.cursor.map(str::to_owned).ok_or(SecretReadError),
            _ => Err(SecretReadError),
        }
    }
}

pub(crate) fn stage_synthetic_auth(ctx: &AppContext) {
    ControlledDependencies::new(Dependencies {
        secrets: Arc::new(Reader::default()),
        exchange: Arc::new(WechatClient::new(std::time::Duration::from_secs(1)).unwrap()),
        unix_millis: Arc::new(|| 0),
    })
    .stage(ctx)
    .unwrap();
}

async fn context(settings: Value, reader: Arc<Reader>) -> AppContext {
    let mut config = App::load_config(&Environment::Test).await.unwrap();
    config.settings = Some(settings);
    let ctx = AppContext::builder(Environment::Test, DatabaseConnection::default(), config).build();
    let ctx = App::after_context(ctx).await.unwrap();
    ControlledDependencies::new(Dependencies {
        secrets: reader,
        exchange: Arc::new(WechatClient::new(std::time::Duration::from_secs(1)).unwrap()),
        unix_millis: Arc::new(|| 0),
    })
    .stage(&ctx)
    .unwrap();
    ctx
}

#[tokio::test]
async fn unbound_start_never_reads_cursor_and_publishes_an_empty_catalog() {
    let reader = Arc::new(Reader::default());
    let ctx = context(
        json!({"products":{"precision_speed":{"community_cursor_key_env":"SYNTHETIC_CURSOR"}}}),
        reader.clone(),
    )
    .await;
    assert!(resolve_community(&ctx, "example").is_err());
    App::before_run(&ctx).await.unwrap();
    assert!(resolve_community(&ctx, "example").unwrap().is_none());
    assert!(Community::get(&ctx).is_none());
    assert!(reader.reads.lock().unwrap().is_empty());
}

#[tokio::test]
async fn invalid_cursor_value_prevents_registration_and_publication() {
    for cursor in [None, Some("not-base64-secret-marker!"), Some("c2hvcnQ=")] {
        let reader = Arc::new(Reader {
            cursor,
            ..Reader::default()
        });
        let ctx = context(
            json!({"platform":{"apps":[{
                "id":"00000000-0000-0000-0000-000000000001", "key":"example",
                "enabled":true, "product":"precision-speed",
                "wechat":{"app_id":"wxSynthetic", "secret_env":"SYNTHETIC_APP_SECRET"}
            }]}, "products":{"precision_speed":{"community_cursor_key_env":"SYNTHETIC_CURSOR"}}}),
            reader.clone(),
        )
        .await;
        let error = App::before_run(&ctx).await.unwrap_err();
        assert!(
            error
                .to_string()
                .contains("游标签名秘密不可用或不足 32 字节")
        );
        assert!(!error.to_string().contains("secret-marker"));
        assert!(resolve_community(&ctx, "example").is_err());
        assert!(Community::get(&ctx).is_none());
        assert_eq!(
            *reader.reads.lock().unwrap(),
            ["SYNTHETIC_APP_SECRET", "SYNTHETIC_CURSOR"]
        );
        assert!(
            App::before_run(&ctx)
                .await
                .unwrap_err()
                .to_string()
                .contains("禁止热重绑")
        );
    }
}

/// 社区默认开启：不写 `community` 时路由照旧按标准装配登记。
#[tokio::test]
async fn community_routes_stay_registered_by_default() {
    let ctx = context(
        json!({"products":{"precision_speed":{"community_cursor_key_env":"SYNTHETIC_CURSOR"}}}),
        Arc::new(Reader::default()),
    )
    .await;
    let paths: Vec<String> = App::routes(&ctx)
        .collect()
        .into_iter()
        .map(|route| route.uri)
        .collect();
    assert!(
        paths
            .iter()
            .any(|uri| uri == &format!("{}/posts", precision_speed_community::PREFIX))
    );
}

/// 关闭社区时整组路由不登记：`/community/**` 走真实路由是 404，而不是 503 或 403。
#[tokio::test]
async fn disabled_community_registers_no_path_and_answers_404() {
    let ctx = context(
        json!({"products":{"precision_speed":{"community":{"enabled":false}}}}),
        Arc::new(Reader::default()),
    )
    .await;
    assert!(
        !precision_speed_settings(&ctx.config)
            .unwrap()
            .community_enabled()
    );

    let registered = App::routes(&ctx).collect();
    assert!(
        registered
            .iter()
            .all(|route| !route.uri.starts_with(precision_speed_community::PREFIX)),
        "关闭社区后仍有 /community 路径登记"
    );

    // 只装业务路由，不经框架中间件：证明的是「路径不存在」，不是被某一层拦下。
    let mut router = axum::Router::new();
    for route in registered {
        router = router.route(&route.uri, route.method);
    }
    for (method, path) in [
        ("GET", "/posts"),
        ("POST", "/posts"),
        ("GET", "/me/context"),
    ] {
        let request = axum::http::Request::builder()
            .method(method)
            .uri(format!(
                "{}{path}",
                precision_speed_community::PREFIX.replace("{app}", "example")
            ))
            .body(axum::body::Body::empty())
            .unwrap();
        let response = tower::ServiceExt::oneshot(router.clone().with_state(ctx.clone()), request)
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            axum::http::StatusCode::NOT_FOUND,
            "{method} {path}"
        );
    }
}
