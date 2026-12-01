//! 双栏同步任务的标准 CLI 验收：注册、参数拒绝、无绑定应用时不外呼。
//!
//! 用例只走任务注册与调用，不启动调度进程；没有绑定应用时任务在建立微信
//! 客户端之前返回，因此不会产生外部请求。

use loco_rs::{
    app::Hooks,
    environment::Environment,
    task::{Tasks, Vars},
};
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    platform::{auth::Dependencies, runtime::ControlledDependencies},
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

/// 合成微信端口：只提供设置里的秘密名，不访问任何外部服务。
#[derive(Default)]
struct Secrets(AtomicUsize);

impl SecretReader for Secrets {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        match name {
            "DOMAIN_SYNC_TEST_SECRET" => Ok("synthetic-secret".into()),
            _ => Err(SecretReadError),
        }
    }
}

#[async_trait::async_trait]
impl CodeSessionExchange for Secrets {
    async fn exchange(
        &self,
        _: &WechatCredentials,
        _: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Err(ExchangeError::InvalidCode)
    }
}

fn settings() -> serde_json::Value {
    serde_json::json!({
        "platform": {
            "apps": [],
            "code_exchange_timeout_ms": 2000
        }
    })
}

async fn context(scope: &crate::common::db::Scope) -> loco_rs::Result<loco_rs::app::AppContext> {
    let mut config = App::load_config(&Environment::Test).await?;
    config.settings = Some(settings());
    let ctx = crate::common::db::context::<App>(config, scope.db().clone()).await?;
    let secrets = Arc::new(Secrets::default());
    ControlledDependencies::new(Dependencies {
        secrets: secrets.clone(),
        exchange: secrets,
        unix_millis: Arc::new(|| 0),
    })
    .stage(&ctx)?;
    Ok(ctx)
}

#[tokio::test]
async fn registered_task_is_idle_without_bindings_and_rejects_arguments() {
    crate::common::db::Scope::run(async |scope| {
        let ctx = context(scope).await?;
        let mut tasks = Tasks::default();
        App::register_tasks(&mut tasks);
        let run = async |vars: Vars| tasks.run(&ctx, "precision_speed_domain_sync", &vars).await;
        // 任务不接受调用方指定应用范围。
        assert!(
            run(Vars::from_args(vec!["app:alpha".into()]))
                .await
                .is_err()
        );
        // 没有绑定应用：任务在建立微信客户端前返回成功，不产生外部请求。
        run(Vars::default()).await?;
        Ok(())
    })
    .await
    .unwrap();
}

#[test]
fn task_name_is_registered() {
    let mut tasks = Tasks::default();
    App::register_tasks(&mut tasks);
    assert!(
        tasks
            .names()
            .iter()
            .any(|name| name == "precision_speed_domain_sync")
    );
}
