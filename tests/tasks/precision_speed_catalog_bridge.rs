//! 桥接作业的前置自查验收：没有完整采集批次时跳过、返回成功、不写发布事实。
//!
//! 用例只走任务注册与调用，不启动调度进程也不访问网络：采集账本为空时任务在
//! 建立任何外部客户端之前就跳过，因此这里断言的是「跳过」而不是「跑了但没数据」。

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
use sea_orm::ConnectionTrait;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use tracing::instrument::WithSubscriber;

/// 合成微信端口：只提供设置里的秘密名，不访问任何外部服务。
#[derive(Default)]
struct Secrets(AtomicUsize);

impl SecretReader for Secrets {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        match name {
            "BRIDGE_TEST_SECRET" => Ok("synthetic-secret".into()),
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

/// 绑定了 `precision-speed` 的应用：桥接只处理这类应用，所以必须有一个，
/// 否则任务会因为「没有可推进的对象」提前返回，测不到批次缺口这条分支。
fn settings() -> serde_json::Value {
    serde_json::json!({
        "platform": {
            "apps": [{
                "key": "bridge-app",
                "id": "00000000-0000-4000-8000-000000000030",
                "enabled": true,
                "product": "precision-speed",
                "wechat": {"app_id": "wx-bridge-app", "secret_env": "BRIDGE_TEST_SECRET"}
            }]
        },
        "products": {
            "precision_speed": {
                // 启用 precision-speed 应用后候选下行方式必须显式选择，桥接的启动预检也读它。
                "candidates": {"adapters": ["speedtest-cn-v3"], "download_source": "node"}
            }
        }
    })
}

/// 冷启动的第二种形状：账本里有完整批次，但它是很久以前的（调度进程停了几个小时）。
///
/// `precision_speed_web_job_heads` 只在完整批次落库时前进，所以它不能单独回答「这一批
/// 还能不能用」。过期批次必须跳过，而不是推进成一个已过期的当前代。
#[tokio::test]
async fn skips_an_expired_batch_instead_of_publishing_it() {
    crate::common::db::Scope::run(async |scope| {
        let ctx = context(scope).await?;
        // 目录有效期 60 分钟；这里写一批比它早一小时的采集结果，模拟长时间停机的重启。
        // `source` 必须与 `web_job::source::SOURCE` 一致：集成用例看不到 crate 内部常量，
        // 常量改名时这条用例会因为「找不到批次」而失败，不会静默放过。
        let stale = 1_000_000_i64;
        scope
            .db()
            .execute_unprepared(&format!(
                "INSERT INTO precision_speed_web_job_batches
                   (source, generation, batch_id, classification, failure, attempts, raw_digest,
                    content_digest, reported_nodes, accepted_nodes, observed_at_ms, recorded_at_ms,
                    payload)
                 VALUES ('speedtest.cn/nodes-api', 1, 'batch-1', 'complete', NULL,
                         '[{{\"parameterSet\":\"p\",\"rawDigest\":null,\"outcome\":\"ok\"}}]'::jsonb,
                         decode(repeat('00', 32), 'hex'), decode(repeat('00', 32), 'hex'), 0, 0, {stale}, {stale},
                         '[]'::jsonb);
                 INSERT INTO precision_speed_web_job_heads (source, generation, updated_at_ms)
                 VALUES ('speedtest.cn/nodes-api', 1, {stale});"
            ))
            .await
            .map_err(loco_rs::Error::wrap)?;

        let mut tasks = Tasks::default();
        App::register_tasks(&mut tasks);
        let logs = crate::tasks::log_capture::LogCapture::default();
        tasks
            .run(&ctx, "precision_speed_catalog_bridge", &Vars::default())
            .with_subscriber(crate::tasks::log_capture::subscriber(&logs))
            .await?;

        let captured = logs.text();
        assert!(captured.contains("bridge_skipped"), "{captured}");
        assert!(
            captured.contains(r#""reason":"batch_expired""#),
            "过期批次的跳过原因要能与「还没采到」区分：{captured}"
        );
        assert_eq!(published_streams(scope).await?, 0);
        Ok(())
    })
    .await
    .unwrap();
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

async fn published_streams(scope: &crate::common::db::Scope) -> loco_rs::Result<i64> {
    scope
        .db()
        .query_one_raw(sea_orm::Statement::from_string(
            sea_orm::DbBackend::Postgres,
            "SELECT count(*)::bigint AS rows FROM precision_speed_fact_heads",
        ))
        .await
        .map_err(loco_rs::Error::wrap)?
        .ok_or_else(|| loco_rs::Error::string("计数查询必须有结果行"))?
        .try_get("", "rows")
        .map_err(loco_rs::Error::wrap)
}

/// 冷启动的第一种形状：采集账本还没有任何完整批次。
///
/// 公平的做法是跳过并记 `bridge_skipped`，让证据链作业按顺序补齐；若在这里返回
/// `Err`，调度器会把「还没轮到」当成失败告警，而它其实是正常状态。
#[tokio::test]
async fn skips_without_a_complete_batch_and_publishes_nothing() {
    crate::common::db::Scope::run(async |scope| {
        let ctx = context(scope).await?;
        let mut tasks = Tasks::default();
        App::register_tasks(&mut tasks);
        let logs = crate::tasks::log_capture::LogCapture::default();
        tasks
            .run(&ctx, "precision_speed_catalog_bridge", &Vars::default())
            .with_subscriber(crate::tasks::log_capture::subscriber(&logs))
            .await?;

        let captured = logs.text();
        assert!(captured.contains("bridge_skipped"), "{captured}");
        assert!(
            captured.contains(r#""reason":"no_complete_batch""#),
            "跳过原因必须是闭集里的字面量：{captured}"
        );
        // 没有本轮输入时一条发布事实都不该出现，否则候选会读到上一代或空目录。
        assert_eq!(published_streams(scope).await?, 0);
        Ok(())
    })
    .await
    .unwrap();
}
