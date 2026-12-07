//! 冷启动并发验收：四个单环节作业同时启动时，未就绪的环节必须跳过而不是写坏数据。
//!
//! 调度器给每个 `run_on_start` 作业各起一个子进程且不等待完成（Loco 1.3.1 的
//! `spawn_job`），所以四段会在启动瞬间并发。这里用同一个进程内的并发调用作等价场景：
//! 三个写发布事实或证据的作业同时起跑，前置自查必须让它们各自跳过并成功退出。
//!
//! 采集作业不在并发集合里：它是链头、没有前置，且要访问外部接口，无法在隔离用例里
//! 复现「采集还没落地」这一冷启动状态。它的下游正是这里被验证的三个作业。

#[path = "../../tests/common/db.rs"]
#[allow(
    clippy::duplicate_mod,
    reason = "复用独享 PostgreSQL 护栏，不注册生产迁移"
)]
mod db;

use std::{sync::Arc, sync::atomic::AtomicUsize};

use loco_rs::{
    app::Hooks,
    environment::Environment,
    task::{Tasks, Vars},
};
use sea_orm::ConnectionTrait as _;
use tracing::instrument::WithSubscriber;

use crate::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    platform::runtime::PlatformRuntime,
    platform::{auth::Dependencies, runtime::ControlledDependencies},
};

/// 合成微信端口：只提供设置里的秘密名，不访问任何外部服务。
#[derive(Default)]
struct Secrets(AtomicUsize);

impl SecretReader for Secrets {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        match name {
            "COLD_START_SECRET" => Ok("synthetic-secret".into()),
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
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Err(ExchangeError::InvalidCode)
    }
}

/// 一个启用并绑定 `precision-speed` 的应用，其余保持空库：这就是冷启动时的形状。
fn settings() -> serde_json::Value {
    serde_json::json!({
        "platform": {
            "apps": [{
                "key": "cold-start-app",
                "id": "00000000-0000-4000-8000-000000000040",
                "enabled": true,
                "product": "precision-speed",
                "wechat": {"app_id": "wx-cold-start", "secret_env": "COLD_START_SECRET"}
            }]
        },
        "products": {
            "precision_speed": {
                "candidates": {"adapters": ["speedtest-cn-v3"], "download_source": "node"},
                // 有效期必须大于「作业周期 30 分钟 + 续期余量 10 分钟」。
                "health": {"timeout_ms": 2000, "max_nodes": 2, "ttl_ms": 2700000}
            }
        }
    })
}

async fn context(scope: &db::Scope) -> loco_rs::Result<loco_rs::app::AppContext> {
    let mut config = App::load_config(&Environment::Test).await?;
    config.settings = Some(settings());
    let ctx = db::context::<App>(config, scope.db().clone()).await?;
    let secrets = Arc::new(Secrets::default());
    ControlledDependencies::new(Dependencies {
        secrets: secrets.clone(),
        exchange: secrets,
        unix_millis: Arc::new(|| 0),
    })
    .stage(&ctx)?;
    Ok(ctx)
}

/// 捕获日志行，用来断言「跳过」而不是「跑了但没数据」。
#[derive(Clone, Default)]
struct LogCapture(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for LogCapture {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .expect("日志缓冲可锁")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl LogCapture {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().expect("日志缓冲可锁")).into_owned()
    }
}

fn subscriber(capture: &LogCapture) -> impl tracing::Subscriber + Send + Sync {
    let writer = capture.clone();
    tracing_subscriber::fmt()
        .json()
        .with_writer(move || writer.clone())
        .finish()
}

/// 三张表一起数：任何一张写出记录都说明前置自查没拦住。
async fn written_rows(db: &sea_orm::DatabaseConnection) -> loco_rs::Result<i64> {
    db.query_one_raw(sea_orm::Statement::from_string(
        sea_orm::DbBackend::Postgres,
        "SELECT (SELECT count(*) FROM precision_speed_fact_heads)
              + (SELECT count(*) FROM precision_speed_node_health)
              + (SELECT count(*) FROM precision_speed_node_metering) AS rows",
    ))
    .await
    .map_err(loco_rs::Error::wrap)?
    .ok_or_else(|| loco_rs::Error::string("计数查询必须有结果行"))?
    .try_get("", "rows")
    .map_err(loco_rs::Error::wrap)
}

/// 冷启动并发：桥接、双栏、健康测量同时起跑，三者都必须跳过并成功退出。
#[tokio::test]
async fn concurrent_startup_skips_every_stage_that_is_not_ready() {
    db::Scope::run(async |scope| {
        let ctx = context(scope).await?;
        // 平台登记是进程级的一次性装配；真实冷启动里三个作业是三个进程，各自装配自己的，
        // 这里先装配一次，避免用例把「同进程并发装配」的竞争当成被测行为。
        PlatformRuntime::assemble(&ctx).await?;

        let mut tasks = Tasks::default();
        App::register_tasks(&mut tasks);
        let logs = LogCapture::default();
        let vars = Vars::default();
        let bridge = tasks
            .run(&ctx, "precision_speed_catalog_bridge", &vars)
            .with_subscriber(subscriber(&logs));
        let domains = tasks
            .run(&ctx, "precision_speed_domain_sync", &vars)
            .with_subscriber(subscriber(&logs));
        let health = tasks
            .run(&ctx, "precision_speed_health_measure", &vars)
            .with_subscriber(subscriber(&logs));
        // 并发起跑：前置未就绪是正常状态，因此三者都必须成功而不是报错。
        let (bridge, domains, health) = tokio::join!(bridge, domains, health);
        bridge?;
        domains?;
        health?;

        let captured = logs.text();
        for event in [
            "bridge_skipped",
            "domain_sync_skipped",
            "health_measure_skipped",
        ] {
            assert!(captured.contains(event), "缺少 {event}：{captured}");
        }
        // 跳过原因要点名缺的那一环，便于冷启动时一眼看出卡在哪。
        assert!(
            captured.contains(r#""reason":"no_complete_batch""#),
            "{captured}"
        );
        assert!(
            captured.contains(r#""reason":"catalog_not_current""#),
            "{captured}"
        );
        assert!(captured.contains(r#""reason":"catalog""#), "{captured}");
        // 冷启动窗口里一条证据都不该写出：健康测量没有目录可绑就会作废。
        assert_eq!(written_rows(scope.db()).await?, 0);
        Ok(())
    })
    .await
    .unwrap();
}
