mod common;
#[path = "common/db_cases.rs"]
mod db_cases;

use std::{panic::AssertUnwindSafe, sync::Mutex};

use common::db::Scope;
use futures_util::FutureExt;
use loco_rs::Error;
use migration::{MigrationName, MigrationTrait, MigratorTrait, SchemaManager};
use sea_orm::{ConnectionTrait, DbBackend, DbErr, Statement};

static FAILED_SCHEMA: Mutex<Option<String>> = Mutex::new(None);

struct BrokenMigrator;
impl MigratorTrait for BrokenMigrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![Box::new(BrokenMigration)]
    }
}

struct BrokenMigration;
impl MigrationName for BrokenMigration {
    fn name(&self) -> &str {
        "verification_intentionally_broken"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for BrokenMigration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        db.execute_unprepared("CREATE TABLE verification_sentinel (value int)")
            .await?;
        let schema: String = db
            .query_one_raw(Statement::from_string(
                DbBackend::Postgres,
                "SELECT current_schema()::text AS name",
            ))
            .await?
            .unwrap()
            .try_get("", "name")?;
        *FAILED_SCHEMA.lock().unwrap() = Some(schema);
        Err(DbErr::Custom("合成迁移失败".into()))
    }
}

async fn sentinel(scope: &Scope, value: i32) {
    scope
        .db()
        .execute_unprepared("CREATE TABLE verification_sentinel (value int)")
        .await
        .unwrap();
    scope
        .db()
        .execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO verification_sentinel VALUES ($1)",
            [value.into()],
        ))
        .await
        .unwrap();
}

async fn assert_value(scope: &Scope, value: i32) {
    let row = scope
        .db()
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT value FROM verification_sentinel",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.try_get::<i32>("", "value").unwrap(), value);
}

async fn assert_removed(protected: &Scope, previous: &str) {
    let row = protected
        .db()
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT EXISTS (SELECT FROM pg_catalog.pg_namespace WHERE nspname = $1) AS present",
            [previous.into()],
        ))
        .await
        .unwrap()
        .unwrap();
    assert!(!row.try_get::<bool>("", "present").unwrap());
    assert_value(protected, 17).await;
}

#[tokio::test]
async fn parallel_scopes_isolate_writes_and_every_exit_keeps_protected_rows() {
    let barrier = tokio::sync::Barrier::new(2);
    let (a, b) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(
            Scope::run(async |scope| {
                sentinel(scope, 17).await;
                barrier.wait().await;
                assert_value(scope, 17).await;
                let mut failed = String::new();
                let result = Scope::run::<()>(async |temporary| {
                    failed = temporary.schema().to_owned();
                    sentinel(temporary, 91).await;
                    Err(Error::string("合成用例失败"))
                })
                .await;
                assert!(result.is_err());
                assert_removed(scope, &failed).await;

                let mut panicked = String::new();
                let result = AssertUnwindSafe(Scope::run::<()>(async |temporary| {
                    panicked = temporary.schema().to_owned();
                    panic!("合成断言失败");
                }))
                .catch_unwind()
                .await;
                assert!(result.is_err());
                assert_removed(scope, &panicked).await;

                let migration = Scope::run_with::<BrokenMigrator, ()>(async |_| {
                    panic!("迁移失败后不能运行用例");
                })
                .await;
                assert_eq!(migration.unwrap_err().to_string(), "隔离 schema 迁移失败");
                let failed_schema = FAILED_SCHEMA
                    .lock()
                    .unwrap()
                    .take()
                    .expect("已进入合成迁移");
                assert_removed(scope, &failed_schema).await;
                Ok(scope.schema().to_owned())
            }),
            Scope::run(async |scope| {
                sentinel(scope, 46).await;
                barrier.wait().await;
                assert_value(scope, 46).await;
                Ok(scope.schema().to_owned())
            }),
        )
    })
    .await
    .expect("等待并行 schema 超时");
    let a = a.unwrap();
    let b = b.unwrap();
    assert_ne!(a, b);
    Scope::run(async |scope| {
        sentinel(scope, 17).await;
        assert_removed(scope, &a).await;
        assert_removed(scope, &b).await;
        Ok(())
    })
    .await
    .unwrap();
}
