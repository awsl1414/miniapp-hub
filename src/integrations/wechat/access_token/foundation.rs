use std::sync::Arc;

use async_trait::async_trait;
use axum::http::{HeaderMap, HeaderValue, header::AUTHORIZATION};
use loco_rs::{app::Hooks, boot, config::Config, environment::Environment};
use migration::{Migrator, MigratorTrait};
use sea_orm::{ConnectOptions, ConnectionTrait, Database, DatabaseConnection, prelude::Uuid};
use serde_json::{Value, json};

use super::{A, B, BUDGET, SECRET_A, SECRET_B, Server, TOKEN_A, TOKEN_B, id};
use crate::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
        access_token::{AppAccessTokens, LoopbackFixture, TokenError},
    },
    platform::auth::{AuthError, Dependencies, Sessions, bearer},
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
    json!({
        "miniapp_sessions": {"apps": [
            {"key":"a1-a", "id":id(A).as_uuid(), "wechat_app_id":"a1-fixture-a", "secret_env":"A1_SYNTHETIC_SECRET_A", "enabled":true},
            {"key":"a1-b", "id":id(B).as_uuid(), "wechat_app_id":"a1-fixture-b", "secret_env":"A1_SYNTHETIC_SECRET_B", "enabled":true},
            {"key":"a1-off", "id":id(3).as_uuid(), "wechat_app_id":"a1-fixture-c", "secret_env":"A1_SYNTHETIC_NOT_SET", "enabled":false}
        ]},
        "wechat": {"stable_token_apps": stable_apps}
    })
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
    let uri = std::env::var("TEST_DATABASE_URL").expect("必须显式提供 A1 测试数据库");
    assert!(!uri.trim().is_empty());
    let mut config = App::load_config(&Environment::Test).await.unwrap();
    config.database.uri = uri.clone();
    let mut options = ConnectOptions::new(uri);
    options.sqlx_logging(false);
    let admin = Database::connect(options.clone())
        .await
        .expect("无法连接 A1 测试数据库");
    let schema = format!("wechat_a1_{}", Uuid::new_v4().simple());
    admin
        .execute_unprepared(&format!("CREATE SCHEMA {schema}"))
        .await
        .expect("无法创建 A1 测试 schema");
    options.set_schema_search_path(schema.clone());

    // 在断言失败时也先回收本次创建的 schema，再恢复原测试失败。
    let result = tokio::spawn(async move {
        let db = Database::connect(options)
            .await
            .expect("无法连接 A1 测试 schema");
        Migrator::up(&db, None).await.unwrap();
        verify_foundation(config, db).await;
    })
    .await;
    let cleanup = admin
        .execute_unprepared(&format!("DROP SCHEMA {schema} CASCADE"))
        .await;
    if let Err(error) = result {
        if error.is_panic() {
            std::panic::resume_unwind(error.into_panic());
        }
        panic!("A1 测试执行被取消");
    }
    cleanup.expect("无法回收 A1 测试 schema");
}

async fn verify_foundation(mut config: Config, db: DatabaseConnection) {
    let mut server = Server::start().await;

    for apps in [&["a1-off"][..], &["a1-unknown"], &["a1-a", "a1-a"]] {
        config.settings = Some(settings(apps));
        let mut ctx = boot::create_context::<App>(&Environment::Test, config.clone())
            .await
            .unwrap();
        ctx.db = db.clone();
        assert!(App::before_run(&ctx).await.is_err());
        assert!(ctx.shared_store.get::<Arc<AppAccessTokens>>().is_none());
    }

    for stable_apps in [&["a1-a", "a1-b"][..], &["a1-a"], &[]] {
        let mut candidate = settings(stable_apps);
        if stable_apps.is_empty() {
            candidate.as_object_mut().unwrap().remove("wechat");
        }
        config.settings = Some(candidate);
        let mut ctx = boot::create_context::<App>(&Environment::Test, config.clone())
            .await
            .unwrap();
        ctx.db = db.clone();
        ctx.shared_store.insert(Dependencies {
            secrets: Arc::new(SyntheticWechat),
            exchange: Arc::new(SyntheticWechat),
            unix_millis: Arc::new(|| 0),
        });
        ctx.shared_store.insert(LoopbackFixture(server.addr));
        App::before_run(&ctx).await.unwrap();
        assert_eq!(
            ctx.shared_store.get::<Arc<AppAccessTokens>>().is_some(),
            !stable_apps.is_empty()
        );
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
