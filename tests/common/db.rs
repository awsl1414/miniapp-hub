#![allow(dead_code)]

use std::{env, ops::AsyncFnOnce, panic::AssertUnwindSafe, time::Duration};

use futures_util::FutureExt;
use loco_rs::{Error, Result};
use migration::{Migrator, MigratorTrait};
use reqwest::Url;
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DbBackend, SqlxPostgresConnector, Statement,
    TransactionTrait,
    prelude::Uuid,
    sqlx::{
        AssertSqlSafe, ConnectOptions,
        postgres::{PgConnectOptions, PgPoolOptions},
    },
};

pub(crate) const TARGET_ERROR: &str = "必须显式提供 TEST_DATABASE_URL：带端口和密码的回环 PostgreSQL，库名 miniapp_hub_test，角色 miniapp_hub_test_runner，不得带查询参数、片段或 PG* 环境变量";
const AUTH_ERROR: &str = "数据库护栏拒绝服务端身份、权限或 schema 归属";
const ROLE_CHECK: &str = "current_database() = 'miniapp_hub_test'
    AND current_user = 'miniapp_hub_test_runner' AND current_user = session_user
    AND pg_catalog.inet_server_addr() IN ('127.0.0.1'::inet, '::1'::inet)
    AND pg_catalog.inet_client_addr() IN ('127.0.0.1'::inet, '::1'::inet)
    AND EXISTS (SELECT FROM pg_catalog.pg_roles r WHERE r.rolname = current_user AND r.rolcanlogin
        AND NOT (r.rolsuper OR r.rolcreatedb OR r.rolcreaterole OR r.rolreplication OR r.rolbypassrls)
        AND NOT EXISTS (SELECT FROM pg_catalog.pg_auth_members m WHERE m.member = r.oid)
        AND NOT EXISTS (SELECT FROM pg_catalog.pg_database d WHERE d.datname = current_database() AND d.datdba = r.oid))
    AND pg_catalog.has_database_privilege(current_database(), 'CREATE')
    AND NOT EXISTS (SELECT FROM pg_catalog.pg_namespace n
        WHERE n.nspname !~ '^verify_[0-9a-f]{32}$'
        AND pg_catalog.has_schema_privilege(n.oid, 'CREATE'))";

pub async fn context<H: loco_rs::app::Hooks>(
    config: loco_rs::config::Config,
    db: DatabaseConnection,
) -> Result<loco_rs::app::AppContext> {
    let storage = loco_rs::storage::create_storage_provider(&config)?;
    let cache = loco_rs::cache::create_cache_provider_with_db(&config, &db).await?;
    let queue = loco_rs::bgworker::create_queue_provider(&config).await?;
    let mut ctx =
        loco_rs::app::AppContext::builder(loco_rs::environment::Environment::Test, db, config)
            .storage(storage.into())
            .cache(cache)
            .build();
    ctx.queue_provider = queue;
    H::after_context(ctx).await
}

pub(crate) fn options(uri: Option<&str>, ambient_pg: bool) -> Result<PgConnectOptions> {
    let invalid = || Error::string(TARGET_ERROR);
    let uri = uri
        .filter(|uri| !uri.chars().any(char::is_control))
        .ok_or_else(invalid)?;
    let url = Url::parse(uri).map_err(|_| invalid())?;
    if ambient_pg
        || uri.trim() != uri
        || !matches!(url.scheme(), "postgres" | "postgresql")
        || !matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
        || url.port().is_none_or(|port| port == 0)
        || url.username() != "miniapp_hub_test_runner"
        || url.password().is_none_or(str::is_empty)
        || url.path() != "/miniapp_hub_test"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    uri.parse::<PgConnectOptions>()
        .map(ConnectOptions::disable_statement_logging)
        .map_err(|_| invalid())
}

fn target() -> Result<PgConnectOptions> {
    options(
        env::var("TEST_DATABASE_URL").ok().as_deref(),
        env::vars_os().any(|(key, _)| key.as_encoded_bytes().starts_with(b"PG")),
    )
}

pub struct Scope {
    options: PgConnectOptions,
    name: String,
    oid: i64,
    db: DatabaseConnection,
}

impl Scope {
    pub fn db(&self) -> &DatabaseConnection {
        &self.db
    }

    pub fn schema(&self) -> &str {
        &self.name
    }

    pub async fn run<T>(body: impl AsyncFnOnce(&Self) -> Result<T>) -> Result<T> {
        Self::run_with::<Migrator, T>(body).await
    }

    pub async fn run_with<M: MigratorTrait, T>(
        body: impl AsyncFnOnce(&Self) -> Result<T>,
    ) -> Result<T> {
        Self::run_target::<M, T>(target(), body).await
    }

    pub(crate) async fn run_target<M: MigratorTrait, T>(
        validated: Result<PgConnectOptions>,
        body: impl AsyncFnOnce(&Self) -> Result<T>,
    ) -> Result<T> {
        let options = validated?;
        let admin = connect(options.clone(), None).await?;
        let name = format!("verify_{}", Uuid::new_v4().simple());
        let txn = admin.begin().await.map_err(|_| Error::string(AUTH_ERROR))?;
        txn.execute_unprepared(&format!("CREATE SCHEMA {name}"))
            .await
            .map_err(|_| Error::string("无法创建本轮隔离 schema"))?;
        let oid = owner_oid(&txn, &name).await?;
        txn.commit()
            .await
            .map_err(|_| Error::string("无法提交本轮隔离 schema"))?;

        // 迁移和用例共用清理边界；断言 panic 不应让下一个工作树继承本轮数据。
        let checked = AssertUnwindSafe(async {
            let db = connect(options.clone(), Some((&name, oid))).await?;
            let scope = Self {
                options,
                name: name.clone(),
                oid,
                db,
            };
            let result = async {
                M::up(scope.db(), None)
                    .await
                    .map_err(|_| Error::string("隔离 schema 迁移失败"))?;
                body(&scope).await
            }
            .await;
            scope
                .db
                .close()
                .await
                .map_err(|_| Error::string("无法关闭隔离连接池"))?;
            result
        })
        .catch_unwind()
        .await;
        let cleanup = cleanup(&admin, &name, oid).await;
        match checked {
            Ok(result) => {
                cleanup?;
                result
            }
            Err(panic) => {
                if let Err(error) = cleanup {
                    eprintln!("{error}");
                }
                std::panic::resume_unwind(panic);
            }
        }
    }

    pub async fn reconnect(&self) -> Result<DatabaseConnection> {
        connect(self.options.clone(), Some((&self.name, self.oid))).await
    }
}

async fn connect(
    options: PgConnectOptions,
    schema: Option<(&str, i64)>,
) -> Result<DatabaseConnection> {
    let path = schema.map_or("pg_catalog", |(name, _)| name).to_owned();
    let schema = schema.map(|(name, oid)| (name.to_owned(), oid));
    let check_role = format!("SELECT {ROLE_CHECK}");
    // 先在系统路径查验角色；不能依赖服务端角色或数据库的默认 search_path。
    let options = options.options([("search_path", "pg_catalog"), ("lock_timeout", "5000")]);
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(3))
        .after_connect(move |conn, _| {
            let path = path.clone();
            let schema = schema.clone();
            let check_role = check_role.clone();
            Box::pin(async move {
                let denied = || sea_orm::sqlx::Error::Protocol(AUTH_ERROR.into());
                let allowed = sea_orm::sqlx::query_scalar::<_, bool>(AssertSqlSafe(check_role.as_str()))
                    .fetch_one(&mut *conn).await?;
                if !allowed { return Err(denied()); }
                sea_orm::sqlx::query_scalar::<_, String>("SELECT pg_catalog.set_config('search_path', $1, false)")
                    .bind(path).fetch_one(&mut *conn).await?;
                if let Some((name, oid)) = schema {
                    let owned = sea_orm::sqlx::query_scalar::<_, bool>(
                        "SELECT EXISTS (SELECT FROM pg_catalog.pg_namespace
                           WHERE oid::bigint = $1 AND nspname = $2 AND nspowner = current_user::regrole)
                         AND current_schema() = $2 AND current_schemas(false)::text[] = ARRAY[$2]"
                    ).bind(oid).bind(name).fetch_one(conn).await?;
                    if !owned { return Err(denied()); }
                }
                Ok(())
            })
        })
        .connect_with(options)
        .await.map_err(|_| Error::string("无法建立通过护栏验证的专库连接（连接失败或身份/权限不符）"))?;
    Ok(SqlxPostgresConnector::from_sqlx_postgres_pool(pool))
}

async fn owner_oid(db: &impl ConnectionTrait, name: &str) -> Result<i64> {
    db.query_one_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT oid::bigint AS oid FROM pg_catalog.pg_namespace WHERE nspname = $1 AND nspowner = current_user::regrole",
        [name.into()],
    )).await.map_err(|_| Error::string(AUTH_ERROR))?
        .and_then(|row| row.try_get("", "oid").ok())
        .ok_or_else(|| Error::string(AUTH_ERROR))
}

/// 清理本轮隔离 schema。
///
/// 先取会话级 advisory lock 再 `DROP SCHEMA ... CASCADE`：CASCADE 要为 schema 内
/// 每个对象各取一把锁，单个 schema 已有 70 余个对象，超过
/// `max_locks_per_transaction` 的默认 64。并发用例若同时 CASCADE，会一起耗尽
/// 共享锁表，报 `53200 out of shared memory`，并把 schema 漏在库里持续累积。
/// 串行化清理后，任一时刻只有一个 CASCADE 在消耗锁表。
async fn cleanup(admin: &DatabaseConnection, name: &str, oid: i64) -> Result<()> {
    let failure = || Error::Message(format!("无法清理本轮隔离 schema：{name}"));
    // 固定键：所有测试工作树共用同一个清理锁，跨进程也串行。
    const CLEANUP_LOCK: i64 = 0x6d69_6e69_7070_2026;
    let txn = admin.begin().await.map_err(|_| failure())?;
    if owner_oid(&txn, name).await? != oid {
        return Err(failure());
    }
    // 事务级 advisory lock 随提交释放，不会遗留到下一个用例。
    txn.query_all_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT pg_advisory_xact_lock($1)",
        [CLEANUP_LOCK.into()],
    ))
    .await
    .map_err(|_| failure())?;
    txn.execute_unprepared(&format!("DROP SCHEMA {name} CASCADE"))
        .await
        .map_err(|_| failure())?;
    txn.commit().await.map_err(|_| failure())
}
