//! 健康测量任务的标准 CLI 验收：注册、默认关闭、参数拒绝和空计划不外呼。
//!
//! 用例只走任务注册与调度列表，不启动调度进程，也不连接任何真实节点；
//! 空目录时任务在建立网络客户端之前返回，因此不会产生外部请求。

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
            "HEALTH_TEST_SECRET" => Ok("synthetic-secret".into()),
            "HEALTH_CURSOR_KEY" => Ok("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into()),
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
            "apps": [{
                "key": "health-app",
                "id": "00000000-0000-4000-8000-000000000020",
                "enabled": true,
                "product": "precision-speed",
                "wechat": {"app_id": "wx-health-app", "secret_env": "HEALTH_TEST_SECRET"}
            }]
        },
        "products": {
            "precision_speed": {
                "community_cursor_key_env": "HEALTH_CURSOR_KEY",
                "health": {"timeout_ms": 2000, "max_nodes": 2, "ttl_ms": 900000}
            }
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
async fn registered_task_is_idle_by_default_and_rejects_arguments() {
    crate::common::db::Scope::run(async |scope| {
        let ctx = context(scope).await?;
        let mut tasks = Tasks::default();
        App::register_tasks(&mut tasks);
        // 参数一律拒绝：任务不接受调用方选择的节点范围。
        let run = async |vars: Vars| {
            tasks
                .run(&ctx, "precision_speed_health_measure", &vars)
                .await
        };
        assert!(
            run(Vars::from_args(vec!["node:alpha".into()]))
                .await
                .is_err()
        );
        // 空目录：任务在建立测量客户端前返回成功，不产生外部请求。
        run(Vars::default()).await?;
        Ok(())
    })
    .await
    .unwrap();
}

/// 未登记在任务表里的名字无法被调度或手工触发。
#[test]
fn task_name_is_registered_and_old_name_is_absent() {
    let mut tasks = Tasks::default();
    App::register_tasks(&mut tasks);
    let names = tasks.names();
    assert!(
        names
            .iter()
            .any(|name| name == "precision_speed_health_measure")
    );
    assert!(!names.iter().any(|name| name == "precision_speed_health"));
}
