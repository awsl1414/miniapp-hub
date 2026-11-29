use std::{
    collections::HashSet,
    net::Ipv4Addr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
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
    miniapps::precision_speed::community::{Community, moderation::text::TextReviewer},
    platform::{applications::AppId, auth::Dependencies},
};
use reqwest::Url;
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement,
    prelude::Uuid,
};
use serde_json::json;

pub const NOW: u64 = 1_800_000_000_000;
const DATABASES: [&str; 2] = ["miniapp_hub_community_text_test", "miniapp_hub_test"];
const APPS: [(&str, &str, bool); 4] = [
    ("precision-speed", "text-fixture-a", true),
    ("text-other", "text-fixture-b", true),
    ("text-disabled", "text-fixture-c", false),
    ("text-no-capability", "text-fixture-d", true),
];

#[derive(Default)]
struct Wechat(Mutex<HashSet<(&'static str, &'static str)>>);

impl SecretReader for Wechat {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        (name == "TEXT_FIXTURE_SECRET")
            .then(|| "synthetic-text".into())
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
        let (key, action, identity) = match (credentials.app_id(), credentials.secret(), code) {
            ("text-fixture-a", "synthetic-text", "text-login-a") => {
                ("a", "login-a", "text-same-open-id")
            }
            ("text-fixture-a", "synthetic-text", "text-login-a-again") => {
                ("a", "login-a-again", "text-same-open-id")
            }
            ("text-fixture-a", "synthetic-text", "text-login-b") => {
                ("a", "login-b", "text-other-open-id")
            }
            ("text-fixture-b", "synthetic-text", "text-login-other") => {
                ("b", "login-other", "text-same-open-id")
            }
            _ => return Err(ExchangeError::InvalidCode),
        };
        if !self
            .0
            .lock()
            .map_err(|_| ExchangeError::Busy)?
            .insert((key, action))
        {
            return Err(ExchangeError::InvalidCode);
        }
        CodeSession::new(identity.into())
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
        let database_name = parsed
            .path()
            .strip_prefix('/')
            .filter(|name| DATABASES.contains(name))
            .ok_or_else(database_required)?;
        if !matches!(parsed.scheme(), "postgres" | "postgresql")
            || parsed
                .host_str()
                .and_then(|host| host.parse::<Ipv4Addr>().ok())
                != Some(Ipv4Addr::LOCALHOST)
            || parsed.query().is_some()
        {
            return Err(database_required());
        }
        let schema = format!("community_text_{}", Uuid::new_v4().simple());
        let mut options = ConnectOptions::new(uri.clone());
        options.sqlx_logging(false);
        let admin = connect(options.clone()).await?;
        let database = admin
            .query_one_raw(Statement::from_string(
                DbBackend::Postgres,
                "SELECT current_database() AS name",
            ))
            .await
            .map_err(|_| database_required())?
            .and_then(|row| row.try_get::<String>("", "name").ok());
        if database.as_deref() != Some(database_name) {
            return Err(database_required());
        }
        admin
            .execute_unprepared(&format!("CREATE SCHEMA {schema}"))
            .await
            .map_err(|_| Error::string("无法创建社区专用 schema"))?;
        let db = connect(options.set_schema_search_path(&schema).clone()).await?;
        Migrator::up(&db, None)
            .await
            .map_err(|_| Error::string("社区专用 schema 迁移失败"))?;
        Ok(Self {
            uri,
            schema,
            admin,
            db,
        })
    }

    pub async fn router(
        &self,
        clock: Arc<AtomicU64>,
        reviewer: Arc<dyn TextReviewer>,
        enable: bool,
    ) -> Result<axum::Router> {
        let environment = Environment::Test;
        let mut config = App::load_config(&environment)
            .await
            .map_err(|_| Error::string("无法加载测试配置"))?;
        config.database.uri = self.uri.clone();
        config.database.enable_logging = false;
        config.settings = Some(
            json!({"miniapp_sessions": {"apps": APPS.iter().enumerate().map(|(i, (key, appid, enabled))| json!({
            "key": key, "id": Uuid::from_u128(i as u128 + 1).to_string(), "wechat_app_id": appid,
            "secret_env": "TEXT_FIXTURE_SECRET", "enabled": enabled,
        })).collect::<Vec<_>>()}}),
        );
        let mut ctx = boot::create_context::<App>(&environment, config)
            .await
            .map_err(|_| Error::string("无法初始化社区测试应用"))?;
        ctx.db = self.db.clone();
        let clock: miniapp_hub::platform::auth::Clock =
            Arc::new(move || clock.load(Ordering::Acquire));
        let wechat = Arc::new(Wechat::default());
        ctx.shared_store.insert(Dependencies {
            secrets: wechat.clone(),
            exchange: wechat,
            unix_millis: clock.clone(),
        });
        if enable {
            let apps =
                [1, 2].map(|id| AppId::new(Uuid::from_u128(id)).expect("合成应用 UUID 非 nil"));
            let mut cursor_secret = [0; 32];
            getrandom::fill(&mut cursor_secret)
                .map_err(|_| Error::string("无法生成社区测试游标密钥"))?;
            ctx.shared_store.insert(Arc::new(Community::controlled(
                apps,
                clock,
                cursor_secret,
                reviewer,
                Duration::from_millis(700),
            )));
        }
        boot::run_app::<App>(&StartMode::ServerOnly, ctx)
            .await?
            .router
            .ok_or_else(|| Error::string("未生成社区 HTTP 路由"))
    }

    pub async fn close(self) -> Result<()> {
        self.db
            .close()
            .await
            .map_err(|_| Error::string("无法关闭社区连接池"))?;
        self.admin
            .execute_unprepared(&format!("DROP SCHEMA {} CASCADE", self.schema))
            .await
            .map_err(|_| Error::string("无法清理社区专用 schema"))?;
        self.admin
            .close()
            .await
            .map_err(|_| Error::string("无法关闭社区管理连接池"))?;
        Ok(())
    }
}

fn database_required() -> Error {
    Error::string(
        "TEST_DATABASE_URL 必须显式指向 127.0.0.1 的 miniapp_hub_test 或 miniapp_hub_community_text_test 专库",
    )
}

async fn connect(options: ConnectOptions) -> Result<DatabaseConnection> {
    Database::connect(options)
        .await
        .map_err(|_| Error::string("无法连接社区专库"))
}
