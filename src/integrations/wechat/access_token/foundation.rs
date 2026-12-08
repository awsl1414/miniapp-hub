#[allow(
    clippy::duplicate_mod,
    reason = "内联测试与集成测试共用护栏，不把测试数据库入口加入应用模块"
)]
#[path = "../../../../tests/common/db.rs"]
mod db_guard;

use std::sync::Arc;

use async_trait::async_trait;
use axum::http::{HeaderMap, HeaderValue, header::AUTHORIZATION};
use loco_rs::{
    app::Hooks, config::Config, controller::middleware::timeout::TimeOut, environment::Environment,
};
use sea_orm::DatabaseConnection;
use serde_json::{Value, json};

use super::{A, B, BUDGET, SECRET_A, SECRET_B, Server, TOKEN_A, TOKEN_B, id};
use crate::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials, access_token::TokenError,
    },
    platform::{
        auth::{AuthError, Dependencies, Sessions, bearer},
        runtime::ControlledDependencies,
    },
};
use tokio::time::Instant;

struct SyntheticWechat;
impl SecretReader for SyntheticWechat {
    fn read(&self, name: &str) -> Result<String, SecretReadError> {
        match name {
            "A1_SYNTHETIC_SECRET_A" => Ok(SECRET_A.into()),
            "A1_SYNTHETIC_SECRET_B" => Ok(SECRET_B.into()),
            _ => Err(SecretReadError),
        }
    }
}

#[async_trait]
impl CodeSessionExchange for SyntheticWechat {
    async fn exchange(
        &self,
        credentials: &WechatCredentials,
        code: &str,
    ) -> Result<CodeSession, ExchangeError> {
        match (credentials.app_id(), credentials.secret(), code) {
            ("a1-fixture-a", SECRET_A, "a1-synthetic-a")
            | ("a1-fixture-b", SECRET_B, "a1-synthetic-b") => {
                CodeSession::new("shared-synthetic-open-id".into())
            }
            _ => Err(ExchangeError::InvalidCode),
        }
    }
}

fn settings(stable_apps: &[&str]) -> Value {
    let mut config = json!({
        "platform": {"apps": [
            {"key":"a1-a", "id":id(A).as_uuid(), "wechat":{"app_id":"a1-fixture-a","secret_env":"A1_SYNTHETIC_SECRET_A"}, "enabled":true},
            {"key":"a1-b", "id":id(B).as_uuid(), "wechat":{"app_id":"a1-fixture-b","secret_env":"A1_SYNTHETIC_SECRET_B"}, "enabled":true},
            {"key":"a1-off", "id":id(3).as_uuid(), "wechat":{"app_id":"a1-fixture-c","secret_env":"A1_SYNTHETIC_NOT_SET"}, "enabled":false}
        ]}
    });
    for app in config["platform"]["apps"].as_array_mut().unwrap() {
        app["wechat"]["stable_token"] = json!(stable_apps.contains(&app["key"].as_str().unwrap()));
    }
    config
}

fn header_token(token: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    );
    headers
}

#[tokio::test]
async fn wechat_foundation_a1_assembles_shared_tokens_and_revalidates_same_app_actor() {
    db_guard::Scope::run(async |scope| {
        let config = App::load_config(&Environment::Test).await.unwrap();
        verify_foundation(config, scope.db().clone()).await;
        Ok(())
    })
    .await
    .unwrap();
}

async fn verify_foundation(mut config: Config, db: DatabaseConnection) {
    let mut server = Server::start().await;

    // 全仓唯一的网络超时为零等于让每条外部调用立即超时，必须拒启。
    let mut invalid = config.clone();
    invalid.server.middlewares.timeout_request = Some(TimeOut {
        enable: true,
        timeout: 0,
    });
    invalid.settings = Some(settings(&["a1-off"]));
    let ctx = db_guard::context::<App>(invalid, db.clone()).await.unwrap();
    assert!(App::before_run(&ctx).await.is_err());
    assert!(Sessions::get(&ctx).is_none());

    for stable_apps in [&["a1-a", "a1-b"][..], &["a1-a"], &[]] {
        config.settings = Some(settings(stable_apps));
        let ctx = db_guard::context::<App>(config.clone(), db.clone())
            .await
            .unwrap();
        let mut deps = ControlledDependencies::new(Dependencies {
            secrets: Arc::new(SyntheticWechat),
            exchange: Arc::new(SyntheticWechat),
            unix_millis: Arc::new(|| 0),
        });
        deps.stable_token_addr = Some(server.addr);
        deps.stage(&ctx).unwrap();
        App::before_run(&ctx).await.unwrap();
        let sessions = Sessions::get(&ctx).unwrap();
        let (a, b) = (
            sessions.resolve("a1-a").unwrap(),
            sessions.resolve("a1-b").unwrap(),
        );
        assert!(sessions.resolve("a1-off").is_none());
        assert_eq!(a.id(), id(A));
        assert_eq!(b.id(), id(B));
        assert_eq!(sessions.resolve_id(id(A)).map(|app| app.id()), Some(id(A)));
        assert!(sessions.resolve_id(id(3)).is_none());
        assert_eq!(a.stable_token_enabled(), stable_apps.contains(&"a1-a"));
        assert_eq!(b.stable_token_enabled(), stable_apps.contains(&"a1-b"));
        let (token_a, _) = sessions.login(&ctx.db, a, "a1-synthetic-a").await.unwrap();
        let (token_b, _) = sessions.login(&ctx.db, b, "a1-synthetic-b").await.unwrap();
        server.no_more().await;
        let headers_a = header_token(&token_a);
        let headers_b = header_token(&token_b);
        let actor_a = a
            .authenticate(&ctx.db, bearer(&headers_a).unwrap())
            .await
            .unwrap();
        let actor_b = b
            .authenticate(&ctx.db, bearer(&headers_b).unwrap())
            .await
            .unwrap();
        assert_ne!(actor_a.app_id(), actor_b.app_id());
        assert_ne!(actor_a.user_id(), actor_b.user_id());
        assert!(matches!(
            b.authenticate(&ctx.db, bearer(&headers_a).unwrap()).await,
            Err(AuthError::Unauthorized)
        ));
        assert!(matches!(
            b.open_id_for_actor(&ctx.db, &actor_a).await,
            Err(AuthError::Unauthorized)
        ));
        let open_id = a.open_id_for_actor(&ctx.db, &actor_a).await.unwrap();
        assert_eq!(open_id.as_str(), "shared-synthetic-open-id");
        assert!(!format!("{open_id:?}").contains(open_id.as_str()));
        assert!(a.open_id_for_actor(&ctx.db, &actor_b).await.is_err());
        assert!(actor_a.revalidate(&ctx.db).await.is_ok());
        a.revoke(&ctx.db, bearer(&headers_a).unwrap())
            .await
            .unwrap();
        assert!(matches!(
            actor_a.revalidate(&ctx.db).await,
            Err(AuthError::Unauthorized)
        ));
        assert!(matches!(
            a.open_id_for_actor(&ctx.db, &actor_a).await,
            Err(AuthError::Unauthorized)
        ));
        assert!(actor_b.revalidate(&ctx.db).await.is_ok());
        assert!(b.open_id_for_actor(&ctx.db, &actor_b).await.is_ok());

        if stable_apps.len() == 2 {
            let deadline = Instant::now() + BUDGET;
            let (lease_a, lease_b, ()) =
                tokio::join!(a.access_token(deadline), b.access_token(deadline), async {
                    for _ in 0..2 {
                        let call = server.next().await;
                        let body: Value = serde_json::from_slice(&call.body).unwrap();
                        match body["appid"].as_str() {
                            Some("a1-fixture-a") => {
                                call.assert_credentials("a1-fixture-a", SECRET_A);
                                call.token(TOKEN_A, 7200);
                            }
                            Some("a1-fixture-b") => {
                                call.assert_credentials("a1-fixture-b", SECRET_B);
                                call.token(TOKEN_B, 7200);
                            }
                            _ => panic!("未匹配可信应用登记"),
                        }
                    }
                });
            let lease_a = lease_a.unwrap();
            let lease_b = lease_b.unwrap();
            assert!(
                a.token_for_request(&lease_a)
                    .is_ok_and(|value| value == TOKEN_A)
            );
            assert!(
                b.token_for_request(&lease_b)
                    .is_ok_and(|value| value == TOKEN_B)
            );
            assert_eq!(
                b.token_for_request(&lease_a),
                Err(TokenError::UnusableLease)
            );
        } else {
            assert_eq!(
                b.access_token(Instant::now() + BUDGET).await.unwrap_err(),
                TokenError::Disabled
            );
        }
        server.no_more().await;
    }
}
