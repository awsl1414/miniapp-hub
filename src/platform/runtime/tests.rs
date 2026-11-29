use loco_rs::{app::Hooks, environment::Environment};
use serde_json::json;

use super::*;
use crate::app::App;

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
