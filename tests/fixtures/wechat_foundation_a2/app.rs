use std::{net::Ipv4Addr, sync::Arc};

use async_trait::async_trait;
use aws_lc_rs::digest;
use loco_rs::{
    Error, Result,
    app::Hooks,
    boot::{self, StartMode},
    environment::Environment,
};
use migration::{Migrator, MigratorTrait};
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
        callback::{CallbackConsumer, CallbackHandlers, CallbackOutcome, VerifiedCallback},
    },
    platform::{applications::AppId, auth::Dependencies},
};
use reqwest::Url;
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement,
    TransactionTrait, prelude::Uuid,
};
use serde_json::{Value, json};

use super::vectors::{OFFICIAL_APP, OFFICIAL_KEY};

const A2_DATABASE: &str = "miniapp_hub_wechat_a2_implementation_test";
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
    uri: String,
    schema: String,
    admin: DatabaseConnection,
    pub db: DatabaseConnection,
}

impl Isolation {
    pub async fn open() -> Result<Self> {
        let uri = std::env::var("TEST_DATABASE_URL").map_err(|_| database_required())?;
        let parsed = Url::parse(&uri).map_err(|_| database_required())?;
        let database = parsed
            .path()
            .strip_prefix('/')
            .ok_or_else(database_required)?;
        if !matches!(parsed.scheme(), "postgres" | "postgresql")
            || parsed
                .query_pairs()
                .any(|(key, _)| matches!(key.as_ref(), "dbname" | "database" | "host" | "port"))
            || !(database == A2_DATABASE
                || database == "miniapp_hub_test"
                    && parsed
                        .host_str()
                        .and_then(|host| host.parse::<Ipv4Addr>().ok())
                        == Some(Ipv4Addr::LOCALHOST)
                    && parsed.query().is_none())
        {
            return Err(database_required());
        }
        let schema = format!("wechat_a2_{}", Uuid::new_v4().simple());
        let mut options = ConnectOptions::new(uri.clone());
        options.sqlx_logging(false).max_connections(8);
        let admin = connect(options.clone()).await?;
        let actual = admin
            .query_one_raw(statement("SELECT current_database() AS name", []))
            .await
            .map_err(|_| database_required())?
            .and_then(|row| row.try_get::<String>("", "name").ok());
        if actual.as_deref() != Some(database) {
            return Err(database_required());
        }
        admin
            .execute_unprepared(&format!("CREATE SCHEMA {schema}"))
            .await
            .map_err(|_| Error::string("无法创建回调测试 schema"))?;
        let isolated = async {
            let db = connect(options.set_schema_search_path(&schema).clone()).await?;
            Migrator::up(&db, None)
                .await
                .map_err(|_| Error::string("回调测试 schema 迁移失败"))?;
            db.execute_unprepared(include_str!("consumer.sql"))
                .await
                .map_err(|_| Error::string("无法创建合成消费者表"))?;
            Ok(db)
        }
        .await;
        match isolated {
            Ok(db) => Ok(Self {
                uri,
                schema,
                admin,
                db,
            }),
            Err(error) => {
                let _ = admin
                    .execute_unprepared(&format!("DROP SCHEMA {schema} CASCADE"))
                    .await;
                Err(error)
            }
        }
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
        config.database.uri = self.uri.clone();
        config.database.enable_logging = false;
        let mut settings = json!({"miniapp_sessions": {"apps": [
            app_setting(1, MAIN, OFFICIAL_APP, true),
            app_setting(2, OTHER, "wxA2FixtureOther", true),
            app_setting(3, DISABLED, "wxA2FixtureDisabled", false),
        ]}});
        if let Some(callbacks) = callbacks {
            settings["wechat_callbacks"] = callbacks;
        }
        config.settings = Some(settings);
        let mut ctx = boot::create_context::<App>(&env, config)
            .await
            .map_err(|_| Error::string("无法初始化回调测试上下文"))?;
        ctx.db = self.db.clone();
        ctx.shared_store.insert(Dependencies {
            secrets: Arc::new(Wechat),
            exchange: Arc::new(Wechat),
            unix_millis: Arc::new(|| 0),
        });
        if let Some(handlers) = handlers {
            ctx.shared_store.insert(handlers);
        }
        boot::run_app::<App>(&StartMode::ServerOnly, ctx)
            .await?
            .router
            .ok_or_else(|| Error::string("未生成回调 HTTP 路由"))
    }

    pub fn handlers(&self) -> Result<CallbackHandlers> {
        let mut handlers = CallbackHandlers::default();
        let consumer = Arc::new(Consumer(self.db.clone()));
        for app in [MAIN, OTHER] {
            handlers.register(app, "event", Some("debug_demo"), consumer.clone())?;
            handlers.ignore(app, "event", Some("synthetic_ignore"))?;
        }
        Ok(handlers)
    }

    pub async fn close(self) -> Result<()> {
        self.db
            .close()
            .await
            .map_err(|_| Error::string("无法关闭回调测试连接池"))?;
        self.admin
            .execute_unprepared(&format!("DROP SCHEMA {} CASCADE", self.schema))
            .await
            .map_err(|_| Error::string("无法清理回调测试 schema"))?;
        self.admin
            .close()
            .await
            .map_err(|_| Error::string("无法关闭回调测试管理连接池"))?;
        Ok(())
    }
}

#[allow(dead_code)]
pub fn app_id() -> AppId {
    AppId::new(Uuid::from_u128(1)).unwrap()
}

pub fn settings() -> Value {
    json!({"apps":[
        {"key":MAIN,"token_env":"A2_TOKEN_MAIN","encoding_aes_key_env":"A2_KEY_MAIN"},
        {"key":OTHER,"token_env":"A2_TOKEN_OTHER","encoding_aes_key_env":"A2_KEY_OTHER"}
    ]})
}

fn app_setting(id: u128, key: &str, app_id: &str, enabled: bool) -> Value {
    json!({"key":key, "id":Uuid::from_u128(id).to_string(), "enabled":enabled, "secret_env":"A2_SESSION_SECRET", "wechat_app_id":app_id})
}

fn database_required() -> Error {
    Error::string("TEST_DATABASE_URL 必须显式指向 A2 专库或独占回环工作区测试库")
}

async fn connect(options: ConnectOptions) -> Result<DatabaseConnection> {
    Database::connect(options)
        .await
        .map_err(|_| Error::string("无法连接回调测试专库"))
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
                CallbackOutcome::Committed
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
