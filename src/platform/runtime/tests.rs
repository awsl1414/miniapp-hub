use loco_rs::{app::Hooks, environment::Environment};
use serde_json::json;

use super::*;
use crate::{
    app::App,
    integrations::wechat::{SecretReadError, WechatClient},
};

#[tokio::test]
async fn media_review_rejects_incomplete_dependencies_before_publishing() {
    let mut config = App::load_config(&Environment::Test).await.unwrap();
    let good = json!({"platform":{"private_files":{"enabled":true},"apps":[{
        "id":"00000000-0000-0000-0000-000000000001","key":"fixture","enabled":true,
        "wechat":{"app_id":"wxSynthetic","secret_env":"M1_FIXTURE_SECRET","stable_token":true,
            "callback":{"token_env":"M1_FIXTURE_TOKEN","encoding_aes_key_env":"M1_FIXTURE_AES"}},
        "capabilities":{"media_review":{"origin":"https://media.example.invalid"}}
    }]}});
    for (path, bad) in [
        ("/platform/private_files/enabled", json!(false)),
        ("/platform/apps/0/enabled", json!(false)),
        ("/platform/apps/0/wechat/stable_token", json!(false)),
        ("/platform/apps/0/wechat/callback", json!(null)),
        ("/platform/apps/0/capabilities/media_review", json!(null)),
        (
            "/platform/apps/0/capabilities/media_review/origin",
            json!("https://media.example.invalid/never-print"),
        ),
    ] {
        let mut settings = good.clone();
        *settings.pointer_mut(path).unwrap() = bad;
        config.settings = Some(settings);
        let ctx = App::after_context(
            AppContext::builder(
                Environment::Test,
                DatabaseConnection::default(),
                config.clone(),
            )
            .build(),
        )
        .await
        .unwrap();
        let error = PlatformRuntime::assemble_with(&ctx, async |_, _, _| {
            panic!("不完整的审核配置不得登记")
        })
        .await
        .unwrap_err();
        assert!(!format!("{error:?}").contains("never-print"));
        assert!(PlatformRuntime::get(&ctx).is_none());
    }
}

async fn context_with_redis(redis: serde_json::Value, environment: Environment) -> AppContext {
    let mut config = App::load_config(&Environment::Test).await.unwrap();
    config.settings = Some(json!({"platform":{"redis": redis}}));
    let ctx = AppContext::builder(environment, DatabaseConnection::default(), config).build();
    App::after_context(ctx).await.unwrap()
}

struct FixtureSecret(Option<&'static str>);

impl SecretReader for FixtureSecret {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        assert_eq!(name, "REDIS_FIXTURE_URI");
        self.0.map(str::to_owned).ok_or(SecretReadError)
    }
}

fn stage_reader(ctx: &AppContext, secrets: impl SecretReader + 'static) {
    ControlledDependencies::new(Dependencies {
        secrets: Arc::new(secrets),
        exchange: Arc::new(WechatClient::new(Duration::from_secs(1)).unwrap()),
        unix_millis: Arc::new(|| 0),
    })
    .stage(ctx)
    .unwrap();
}

#[tokio::test]
async fn disabled_redis_never_reads_its_secret() {
    let ctx = context_with_redis(
        json!({"enabled":false,"uri_env":"DO_NOT_READ"}),
        Environment::Test,
    )
    .await;
    stage_reader(&ctx, FixtureSecret(None));
    PlatformRuntime::assemble_with(&ctx, async |_, _, _| Ok(()))
        .await
        .unwrap();
    assert!(PlatformRuntime::get(&ctx).unwrap()._redis.is_none());
}

#[tokio::test]
async fn redis_rejects_invalid_shapes_without_publishing_or_exposing_input() {
    let marker = "redis-fixture-untrusted-input";
    for redis in [
        json!(null),
        json!([]),
        json!({"enabled": null}),
        json!({"enabled":true}),
        json!({"uri_env":null}),
        json!({"uri_env":marker}),
        json!({marker: true}),
        json!({"uri_env":"lowercase"}),
    ] {
        let ctx = context_with_redis(redis, Environment::Test).await;
        let error =
            PlatformRuntime::assemble_with(&ctx, async |_, _, _| panic!("配置无效不得登记"))
                .await
                .unwrap_err();
        assert!(!format!("{error} {error:?}").contains(marker));
        assert!(PlatformRuntime::get(&ctx).is_none());
    }
}

#[tokio::test]
async fn only_builtin_development_and_test_allow_plaintext_redis() {
    for (env, secret) in [
        (Environment::Test, None),
        (Environment::Development, Some(" ")),
        (
            Environment::Production,
            Some("redis://probe:fake@127.0.0.1"),
        ),
        (
            Environment::Any("dev".into()),
            Some("redis://probe:fake@127.0.0.1"),
        ),
    ] {
        let ctx =
            context_with_redis(json!({"enabled":true,"uri_env":"REDIS_FIXTURE_URI"}), env).await;
        stage_reader(&ctx, FixtureSecret(secret));
        let error =
            PlatformRuntime::assemble_with(&ctx, async |_, _, _| panic!("配置无效不得登记"))
                .await
                .unwrap_err();
        assert!(
            matches!(error, Error::Any(inner) if inner.downcast_ref() == Some(&RedisFailure::InvalidConfig))
        );
        assert!(PlatformRuntime::get(&ctx).is_none());
    }
}

#[tokio::test]
async fn a_failed_or_unconfirmed_commit_never_publishes_or_retries_in_context() {
    for failed in [Error::string("确定提交失败"), commit_unconfirmed()] {
        let mut config = App::load_config(&Environment::Test).await.unwrap();
        config.settings = Some(json!({"platform":{"apps":[{
            "id":"00000000-0000-0000-0000-000000000001", "key":"r1-disabled", "enabled":false,
            "wechat":{"app_id":"wxSynthetic", "secret_env":"R1_SYNTH_MISSING"}
        }]}}));
        let ctx =
            AppContext::builder(Environment::Test, DatabaseConnection::default(), config).build();
        let ctx = App::after_context(ctx).await.unwrap();
        let expected = failed.to_string();
        let result = PlatformRuntime::assemble_with(&ctx, async |_, bindings, publications| {
            assert_eq!(bindings.len(), 1);
            assert!(publications.is_empty());
            assert!(PlatformRuntime::get(&ctx).is_none());
            Err(failed)
        })
        .await;
        assert_eq!(result.unwrap_err().to_string(), expected);
        assert!(PlatformRuntime::get(&ctx).is_none());
        let ctx = App::after_context(ctx).await.unwrap();
        let result =
            PlatformRuntime::assemble_with(&ctx, async |_, _, _| panic!("不得在原上下文重试提交"))
                .await;
        assert!(result.unwrap_err().to_string().contains("禁止热重绑"));
    }
}
