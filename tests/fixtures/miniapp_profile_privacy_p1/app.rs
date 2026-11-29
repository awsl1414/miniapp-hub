use std::sync::Arc;

use async_trait::async_trait;
use loco_rs::{
    Error, Result,
    app::Hooks,
    boot::{self, BootResult, StartMode},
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
use reqwest::Url;
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement,
};
use serde_json::{Value, json};

use miniapp_hub::platform::content_safety::text::TextSafety;

pub const DATABASE_NAME: &str = "miniapp_hub_profile_p1_implementation_test";

struct Wechat;

impl SecretReader for Wechat {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        (name == "PROFILE_FIXTURE")
            .then(|| "synthetic".into())
            .ok_or(SecretReadError)
    }
}

#[async_trait]
impl CodeSessionExchange for Wechat {
    async fn exchange(
        &self,
        credentials: &WechatCredentials,
        code: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        let open_id = match (credentials.app_id(), code) {
            ("fixture-a", "alpha") | ("fixture-b", "gamma") => "shared-synthetic-openid",
            ("fixture-a", "beta") => "other-synthetic-openid",
            ("fixture-off", "unconfigured") => "unconfigured-synthetic-openid",
            _ => return Err(ExchangeError::InvalidCode),
        };
        CodeSession::new(open_id.into())
    }
}

pub struct Isolation {
    admin: DatabaseConnection,
    pub db: DatabaseConnection,
    uri: String,
    schema: String,
}

impl Isolation {
    pub async fn new() -> Result<Self> {
        let required = || Error::string("TEST_DATABASE_URL 必须显式指向 P1 实施专库");
        let uri = std::env::var("TEST_DATABASE_URL").map_err(|_| required())?;
        let parsed = Url::parse(&uri).map_err(|_| required())?;
        let database = parsed.path().strip_prefix('/').ok_or_else(required)?;
        let local_workspace_test =
            cfg!(test) && database == "miniapp_hub_test" && parsed.host_str() == Some("127.0.0.1");
        if !matches!(parsed.scheme(), "postgres" | "postgresql")
            || (database != DATABASE_NAME && !local_workspace_test)
            || parsed
                .query_pairs()
                .any(|(key, _)| matches!(key.as_ref(), "database" | "dbname"))
        {
            return Err(required());
        }
        let mut options = ConnectOptions::new(uri.clone());
        options.sqlx_logging(false);
        let admin = Database::connect(options.clone())
            .await
            .map_err(|_| required())?;
        let current = admin
            .query_one_raw(Statement::from_string(
                DbBackend::Postgres,
                "SELECT current_database() AS name",
            ))
            .await
            .map_err(|_| required())?
            .and_then(|row| row.try_get::<String>("", "name").ok());
        if current.as_deref() != Some(database) {
            return Err(required());
        }
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| Error::string("无法生成 P1 schema 名称"))?;
        let schema = format!(
            "profile_p1_{}",
            sea_orm::prelude::Uuid::from_bytes(random).simple()
        );
        admin
            .execute_unprepared(&format!("CREATE SCHEMA {schema}"))
            .await
            .map_err(|_| Error::string("无法创建 P1 schema"))?;
        let db = Database::connect(options.set_schema_search_path(&schema).clone())
            .await
            .map_err(|_| Error::string("无法连接 P1 schema"))?;
        Migrator::up(&db, None)
            .await
            .map_err(|_| Error::string("P1 schema 迁移失败"))?;
        Ok(Self {
            admin,
            db,
            uri,
            schema,
        })
    }

    pub async fn start(
        &self,
        version: &str,
        description: &str,
        reviewer: Option<Arc<dyn TextSafety>>,
    ) -> Result<BootResult> {
        let environment = Environment::Test;
        let mut config = App::load_config(&environment).await?;
        config.database.uri.clone_from(&self.uri);
        config.database.enable_logging = false;
        let apps = ["a", "b", "off"].into_iter().enumerate().map(|(i, key)| json!({
            "key": key, "id": sea_orm::prelude::Uuid::from_u128((i + 1) as u128), "enabled": true,
            "wechat_app_id": format!("fixture-{key}"), "secret_env": "PROFILE_FIXTURE"
        })).collect::<Vec<Value>>();
        let notice = json!({"version": version, "purposes": [{"id":"nickname", "description": description, "dataTypes": ["nickname"]}]});
        config.settings = Some(
            json!({"miniapp_sessions": {"apps": apps}, "miniapp_profile_privacy": {"a": notice, "b": notice}}),
        );
        let mut ctx = boot::create_context::<App>(&environment, config)
            .await
            .map_err(|_| Error::string("无法初始化 P1 上下文"))?;
        ctx.db = self.db.clone();
        ctx.shared_store.insert(Dependencies {
            secrets: Arc::new(Wechat),
            exchange: Arc::new(Wechat),
            unix_millis: Arc::new(|| 0),
        });
        if let Some(reviewer) = reviewer {
            ctx.shared_store.insert(reviewer);
        }
        boot::run_app::<App>(&StartMode::ServerOnly, ctx).await
    }

    pub async fn close(self) -> Result<()> {
        self.db
            .close()
            .await
            .map_err(|_| Error::string("无法关闭 P1 连接池"))?;
        self.admin
            .execute_unprepared(&format!("DROP SCHEMA {} CASCADE", self.schema))
            .await
            .map_err(|_| Error::string("无法清理 P1 schema"))?;
        Ok(())
    }
}
