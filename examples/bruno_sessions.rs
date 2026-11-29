use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

use async_trait::async_trait;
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
    },
    platform::auth::Dependencies,
};
use reqwest::Url;
use sea_orm::{ConnectOptions, ConnectionTrait, Database, DatabaseConnection};
use serde_json::json;
use tokio::net::TcpListener;

const DATABASE_NAME: &str = "miniapp_hub_bruno_implementation_test";
const APPS: [(&str, &str, &str, bool); 3] = [
    ("bruno-a", "bruno-fixture-a", "BRUNO_FIXTURE_A", true),
    ("bruno-b", "bruno-fixture-b", "BRUNO_FIXTURE_B", true),
    ("bruno-c", "bruno-fixture-c", "BRUNO_FIXTURE_C", false),
];

#[derive(Default)]
struct Fixture(Mutex<HashSet<&'static str>>);

impl SecretReader for Fixture {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        match name {
            "BRUNO_FIXTURE_A" => Ok("synthetic-a".into()),
            "BRUNO_FIXTURE_B" => Ok("synthetic-b".into()),
            _ => Err(SecretReadError),
        }
    }
}

#[async_trait]
impl CodeSessionExchange for Fixture {
    async fn exchange(
        &self,
        credentials: &WechatCredentials,
        code: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        let one_time = match (credentials.app_id(), credentials.secret(), code) {
            ("bruno-fixture-a", "synthetic-a", "bruno-login-a") => "a",
            ("bruno-fixture-b", "synthetic-b", "bruno-login-b") => "b",
            _ => return Err(ExchangeError::InvalidCode),
        };
        if !self
            .0
            .lock()
            .map_err(|_| ExchangeError::Busy)?
            .insert(one_time)
        {
            return Err(ExchangeError::InvalidCode);
        }
        CodeSession::new("bruno-shared-open-id".into())
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let uri = std::env::var("TEST_DATABASE_URL").map_err(|_| database_required())?;
    let parsed = Url::parse(&uri).map_err(|_| database_required())?;
    if !matches!(parsed.scheme(), "postgres" | "postgresql")
        || parsed.path().strip_prefix('/') != Some(DATABASE_NAME)
        || parsed
            .query_pairs()
            .any(|(key, _)| matches!(key.as_ref(), "dbname" | "database"))
    {
        return Err(database_required());
    }
    let port = std::env::var("BRUNO_PORT")
        .unwrap_or_else(|_| "0".into())
        .parse::<u16>()
        .map_err(|_| Error::string("BRUNO_PORT 必须是有效端口"))?;
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    let mut nonce = [0; 16];
    getrandom::fill(&mut nonce).map_err(|_| Error::string("无法生成隔离 schema 名称"))?;
    let schema = format!(
        "bruno_{}",
        sea_orm::prelude::Uuid::from_bytes(nonce).simple()
    );
    let mut options = ConnectOptions::new(uri.clone());
    options.sqlx_logging(false);
    let admin = connect(options.clone()).await?;
    let database: Option<String> = admin
        .query_one_raw(sea_orm::Statement::from_string(
            sea_orm::DbBackend::Postgres,
            "SELECT current_database() AS name".to_owned(),
        ))
        .await
        .map_err(|_| database_required())?
        .and_then(|row| row.try_get("", "name").ok());
    if database.as_deref() != Some(DATABASE_NAME) {
        return Err(database_required());
    }
    admin
        .execute_unprepared(&format!("CREATE SCHEMA {schema}"))
        .await
        .map_err(|_| Error::string("无法在 Bruno 专库创建独立 schema"))?;
    let result = run(
        listener,
        uri,
        options.set_schema_search_path(&schema).clone(),
    )
    .await;
    admin
        .execute_unprepared(&format!("DROP SCHEMA {schema} CASCADE"))
        .await
        .map_err(|_| Error::string("无法清理本次 Bruno schema"))?;
    result
}

fn database_required() -> Error {
    Error::string("TEST_DATABASE_URL 必须显式指向 miniapp_hub_bruno_implementation_test 专库")
}

async fn connect(options: ConnectOptions) -> Result<DatabaseConnection> {
    Database::connect(options)
        .await
        .map_err(|_| Error::string("无法连接 Bruno 专库"))
}

async fn run(listener: TcpListener, uri: String, options: ConnectOptions) -> Result<()> {
    let db = connect(options).await?;
    Migrator::up(&db, None)
        .await
        .map_err(|_| Error::string("Bruno 独立 schema 迁移失败"))?;
    let environment = Environment::Test;
    let mut config = App::load_config(&environment)
        .await
        .map_err(|_| Error::string("无法加载测试配置"))?;
    config.database.uri = uri;
    config.database.enable_logging = false;
    config.settings = Some(
        json!({"miniapp_sessions": {"apps": APPS.iter().enumerate().map(|(i, (key, appid, env, enabled))| json!({
        "key": key, "id": sea_orm::prelude::Uuid::from_u128(i as u128 + 1).to_string(),
        "wechat_app_id": appid, "secret_env": env, "enabled": enabled,
    })).collect::<Vec<_>>()}}),
    );
    let mut ctx = boot::create_context::<App>(&environment, config)
        .await
        .map_err(|_| Error::string("无法初始化 Bruno 应用上下文"))?;
    ctx.db = db.clone();
    let fixture = Arc::new(Fixture::default());
    ctx.shared_store.insert(Dependencies {
        secrets: fixture.clone(),
        exchange: fixture,
        unix_millis: Arc::new(|| 0),
    });
    let router = boot::run_app::<App>(&StartMode::ServerOnly, ctx)
        .await?
        .router
        .ok_or_else(|| Error::string("未生成 Bruno HTTP 路由"))?;
    println!("Bruno fixture: http://{}", listener.local_addr()?);
    axum::serve(listener, router)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    db.close()
        .await
        .map_err(|_| Error::string("无法关闭 Bruno 连接池"))?;
    Ok(())
}
