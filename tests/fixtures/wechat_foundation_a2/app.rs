use std::sync::Arc;

use async_trait::async_trait;
use aws_lc_rs::digest;
use loco_rs::{
    Error, Result,
    app::Hooks,
    boot::{self, StartMode},
    environment::Environment,
};
use miniapp_hub::platform::runtime::ControlledDependencies;
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
        callback::{CallbackConsumer, CallbackHandlers, CallbackOutcome, VerifiedCallback},
    },
    platform::{applications::AppId, auth::Dependencies},
};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DbBackend, Statement, TransactionTrait, prelude::Uuid,
};
use serde_json::{Value, json};

use super::vectors::{OFFICIAL_APP, OFFICIAL_KEY};

pub const MAIN: &str = "a2-fixture-main";
pub const OTHER: &str = "a2-fixture-other";
pub const DISABLED: &str = "a2-fixture-disabled";

struct Wechat;

impl SecretReader for Wechat {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        Ok(match name {
            "A2_SESSION_SECRET" => "fixture-unused-session-secret",
            "A2_TOKEN_MAIN" => "AAAAA",
            "A2_KEY_MAIN" => OFFICIAL_KEY,
            "A2_TOKEN_OTHER" => "FixtureTokenOther",
            "A2_KEY_OTHER" => "ERERERERERERERERERERERERERERERERERERERERERE",
            _ => return Err(SecretReadError),
        }
        .into())
    }
}

#[async_trait]
impl CodeSessionExchange for Wechat {
    async fn exchange(
        &self,
        _: &WechatCredentials,
        _: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        panic!("回调不应调用微信会话兑换")
    }
}

pub struct Isolation {
    pub db: DatabaseConnection,
}

impl Isolation {
    pub async fn open(scope: &crate::common::db::Scope) -> Result<Self> {
        let db = scope.db().clone();
        db.execute_unprepared(include_str!("consumer.sql"))
            .await
            .map_err(|_| Error::string("无法创建合成消费者表"))?;
        Ok(Self { db })
    }

    pub async fn router(
        &self,
        callbacks: Option<Value>,
        handlers: Option<CallbackHandlers>,
    ) -> Result<axum::Router> {
        let env = Environment::Test;
        let mut config = App::load_config(&env)
            .await
            .map_err(|_| Error::string("无法加载回调测试配置"))?;
        config.database.enable_logging = false;
        config.settings = Some(callbacks.unwrap_or_else(default_settings));
        let ctx = crate::common::db::context::<App>(config, self.db.clone())
            .await
            .map_err(|_| Error::string("无法初始化回调测试上下文"))?;
        ControlledDependencies::new(Dependencies {
            secrets: Arc::new(Wechat),
            exchange: Arc::new(Wechat),
            unix_millis: Arc::new(|| 0),
        })
        .with_callbacks(handlers.unwrap_or_default())
        .stage(&ctx)?;
        boot::run_app::<App>(&StartMode::ServerOnly, ctx)
            .await?
            .router
            .ok_or_else(|| Error::string("未生成回调 HTTP 路由"))
    }

    pub fn handlers(&self) -> Result<CallbackHandlers> {
        let mut handlers = CallbackHandlers::default();
        let consumer = Arc::new(Consumer(self.db.clone()));
        handlers.register(app_id(), "event", Some("debug_demo"), consumer.clone())?;
        handlers.register(
            other_app_id(),
            "event",
            Some("debug_demo"),
            consumer.clone(),
        )?;
        handlers.register(app_id(), "event", Some("synthetic_other"), consumer)?;
        handlers.ignore(app_id(), "event", Some("synthetic_ignore"))?;
        Ok(handlers)
    }
}

#[allow(dead_code)]
pub fn app_id() -> AppId {
    AppId::new(Uuid::from_u128(1)).unwrap()
}

pub fn other_app_id() -> AppId {
    AppId::new(Uuid::from_u128(2)).unwrap()
}

fn default_settings() -> Value {
    json!({"platform": {"apps": [
        app_setting(1, MAIN, OFFICIAL_APP, true),
        app_setting(2, OTHER, "wxA2FixtureOther", true),
        app_setting(3, DISABLED, "wxA2FixtureDisabled", false),
    ]}})
}

pub fn settings() -> Value {
    let mut settings = default_settings();
    settings["platform"]["apps"][0]["wechat"]["callback"] =
        json!({"token_env":"A2_TOKEN_MAIN","encoding_aes_key_env":"A2_KEY_MAIN"});
    settings["platform"]["apps"][1]["wechat"]["callback"] =
        json!({"token_env":"A2_TOKEN_OTHER","encoding_aes_key_env":"A2_KEY_OTHER"});
    settings
}

fn app_setting(id: u128, key: &str, app_id: &str, enabled: bool) -> Value {
    json!({"key":key, "id":Uuid::from_u128(id).to_string(), "enabled":enabled,
        "wechat":{"secret_env":"A2_SESSION_SECRET", "app_id":app_id}})
}

#[derive(serde::Deserialize)]
struct DebugEvent {
    debug_str: String,
}

struct Consumer(DatabaseConnection);

#[async_trait]
impl CallbackConsumer for Consumer {
    async fn receive(&self, event: VerifiedCallback<AppId>) -> CallbackOutcome {
        let Ok(payload) = serde_json::from_slice::<DebugEvent>(event.payload_json()) else {
            return CallbackOutcome::Malformed;
        };
        let digest = digest::digest(&digest::SHA256, payload.debug_str.as_bytes());
        self.persist(event.app(), digest.as_ref())
            .await
            .unwrap_or(CallbackOutcome::Unavailable)
    }
}

impl Consumer {
    async fn persist(
        &self,
        app: AppId,
        digest: &[u8],
    ) -> std::result::Result<CallbackOutcome, sea_orm::DbErr> {
        let txn = self.0.begin().await?;
        let app = app.as_uuid();
        let claimed = txn.execute_raw(statement(
            "INSERT INTO callback_receipts (app, fingerprint) VALUES ($1, $2) ON CONFLICT (app) DO NOTHING",
            [app.into(), digest.to_vec().into()],
        )).await?.rows_affected() == 1;
        let result = if claimed {
            txn.execute_raw(statement(
                "INSERT INTO callback_advances (app) VALUES ($1)",
                [app.into()],
            ))
            .await?;
            CallbackOutcome::Committed
        } else {
            let same = txn
                .query_one_raw(statement(
                    "SELECT fingerprint = $2 AS same FROM callback_receipts WHERE app = $1",
                    [app.into(), digest.to_vec().into()],
                ))
                .await?
                .ok_or_else(|| sea_orm::DbErr::RecordNotFound("缺少回调回执".into()))?
                .try_get::<bool>("", "same")?;
            if !same {
                txn.execute_raw(statement(
                    "INSERT INTO callback_conflicts (app, fingerprint) VALUES ($1, $2) ON CONFLICT DO NOTHING",
                    [app.into(), digest.to_vec().into()],
                )).await?;
                CallbackOutcome::Malformed
            } else {
                CallbackOutcome::Duplicate
            }
        };
        txn.commit().await?;
        Ok(result)
    }
}

pub fn statement(sql: &str, values: impl IntoIterator<Item = sea_orm::Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, sql, values)
}
