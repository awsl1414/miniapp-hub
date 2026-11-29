use std::sync::Arc;

use async_trait::async_trait;
use loco_rs::{
    Error, Result,
    app::Hooks,
    boot::{self, BootResult, StartMode},
    config::{LocalStorageConfig, StorageConfig},
    environment::Environment,
};
use migration::{Migrator, MigratorTrait};
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    platform::auth::Dependencies,
};
use sea_orm::{ConnectOptions, ConnectionTrait, Database, DatabaseConnection, prelude::Uuid};
use serde_json::json;

struct Wechat;
impl SecretReader for Wechat {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        (name == "F1_FIXTURE")
            .then(|| "synthetic".into())
            .ok_or(SecretReadError)
    }
}
#[async_trait]
impl CodeSessionExchange for Wechat {
    async fn exchange(
        &self,
        _: &WechatCredentials,
        code: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        match code {
            "alpha" | "beta" => CodeSession::new(format!("synthetic-{code}")),
            _ => Err(ExchangeError::InvalidCode),
        }
    }
}

pub struct Fixture {
    admin: DatabaseConnection,
    schema: String,
    pub db: DatabaseConnection,
    pub root: tempfile::TempDir,
    uri: String,
}
impl Fixture {
    pub async fn new() -> Result<Self> {
        let invalid = || Error::string("需要独享无查询参数的回环 F1 测试库");
        let uri = std::env::var("TEST_DATABASE_URL").map_err(|_| invalid())?;
        let url = reqwest::Url::parse(&uri).map_err(|_| invalid())?;
        if !matches!(url.scheme(), "postgres" | "postgresql")
            || !matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
            || url.query().is_some()
            || url.fragment().is_some()
            || !(url.path() == "/miniapp_hub_private_f1_implementation_test"
                || cfg!(test) && url.path() == "/miniapp_hub_test")
        {
            return Err(invalid());
        }
        let root = tempfile::tempdir()?;
        let mut opts = ConnectOptions::new(uri.clone());
        opts.sqlx_logging(false).max_connections(8);
        let admin = Database::connect(opts.clone())
            .await
            .map_err(|_| invalid())?;
        let current: Option<String> = admin
            .query_one_raw(sea_orm::Statement::from_string(
                sea_orm::DbBackend::Postgres,
                "SELECT current_database() AS db",
            ))
            .await
            .map_err(|_| invalid())?
            .and_then(|r| r.try_get("", "db").ok());
        if current.as_deref() != url.path().strip_prefix('/') {
            return Err(invalid());
        }
        let schema = format!("f1_wire_{}", Uuid::new_v4().simple());
        admin
            .execute_unprepared(&format!("CREATE SCHEMA {schema}"))
            .await
            .map_err(|_| invalid())?;
        let scoped = async {
            let db = Database::connect(opts.set_schema_search_path(&schema).clone())
                .await
                .map_err(|_| invalid())?;
            let found = db
                .query_one_raw(sea_orm::Statement::from_string(
                    sea_orm::DbBackend::Postgres,
                    "SELECT current_schema() AS name",
                ))
                .await
                .map_err(|_| invalid())?
                .and_then(|r| r.try_get::<String>("", "name").ok());
            if found.as_deref() != Some(&schema) {
                return Err(invalid());
            }
            Migrator::up(&db, None)
                .await
                .map_err(|_| Error::string("F1 schema 迁移失败"))?;
            Ok(db)
        }
        .await;
        match scoped {
            Ok(db) => Ok(Self {
                admin,
                schema,
                db,
                root,
                uri,
            }),
            Err(err) => {
                let _ = admin
                    .execute_unprepared(&format!("DROP SCHEMA {schema} CASCADE"))
                    .await;
                Err(err)
            }
        }
    }
    pub async fn start(&self, enabled: bool, timeout: u64) -> Result<BootResult> {
        let env = Environment::Test;
        let mut config = App::load_config(&env).await?;
        config.database.uri.clone_from(&self.uri);
        config.database.enable_logging = false;
        config
            .server
            .middlewares
            .timeout_request
            .as_mut()
            .unwrap()
            .timeout = timeout;
        config.storage = StorageConfig::Local(LocalStorageConfig {
            path: Some(self.root.path().to_string_lossy().into_owned()),
        });
        let apps=["alpha","beta"].map(|key|json!({"key":key,"id":Uuid::new_v4(),"enabled":true,"wechat_app_id":format!("fixture-{key}"),"secret_env":"F1_FIXTURE"}));
        config.settings = Some(
            json!({"miniapp_sessions":{"apps":apps,"wechat_timeout_ms":5},"private_files":{"enabled":false}}),
        );
        let mut ctx = boot::create_context::<App>(&env, config)
            .await
            .map_err(|_| Error::string("F1 上下文初始化失败"))?;
        ctx.db = self.db.clone();
        ctx.config.settings.as_mut().unwrap()["private_files"]["enabled"] = json!(enabled);
        ctx.shared_store.insert(Dependencies {
            secrets: Arc::new(Wechat),
            exchange: Arc::new(Wechat),
            unix_millis: Arc::new(|| 0),
        });
        let ctx = App::after_context(ctx).await?;
        boot::run_app::<App>(&StartMode::ServerOnly, ctx).await
    }
    pub async fn close(self) -> Result<()> {
        self.db
            .close()
            .await
            .map_err(|_| Error::string("无法关闭 F1 连接池"))?;
        self.admin
            .execute_unprepared(&format!("DROP SCHEMA {} CASCADE", self.schema))
            .await
            .map_err(|_| Error::string("无法清理 F1 schema"))?;
        Ok(())
    }
}
