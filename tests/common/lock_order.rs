use std::time::Duration;

use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, Statement};

pub async fn wait_for_blocker(
    observer: &DatabaseConnection,
    blocker: &DatabaseTransaction,
    statement_prefix: &str,
) -> i32 {
    let pid: i32 = blocker
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT pg_backend_pid()",
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap();
    wait_for_blocked_by(observer, pid, statement_prefix).await
}

#[allow(dead_code, reason = "上传测试只观测会话行锁，不阻塞撤销语句")]
pub async fn pause_revoke(db: &DatabaseConnection, blocker: &DatabaseTransaction) {
    db.execute_unprepared(
        "CREATE TABLE r2_revoke_barrier (id integer PRIMARY KEY);
         INSERT INTO r2_revoke_barrier VALUES (1);
         CREATE FUNCTION r2_pause_revoke() RETURNS trigger LANGUAGE plpgsql AS
         'BEGIN PERFORM id FROM r2_revoke_barrier WHERE id = 1 FOR UPDATE;
          RETURN NEW; END';
         CREATE TRIGGER r2_pause_revoke BEFORE UPDATE OF revoked_at ON miniapp_sessions
         FOR EACH ROW EXECUTE FUNCTION r2_pause_revoke();",
    )
    .await
    .unwrap();
    blocker
        .execute_unprepared("SELECT id FROM r2_revoke_barrier FOR UPDATE")
        .await
        .unwrap();
}

pub async fn wait_for_blocked_by(
    observer: &DatabaseConnection,
    pid: i32,
    statement_prefix: &str,
) -> i32 {
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let waiter = observer
                .query_one_raw(Statement::from_sql_and_values(
                    DbBackend::Postgres,
                    "SELECT pid FROM pg_stat_activity
                     WHERE pid <> pg_backend_pid() AND query LIKE $1
                       AND $2 = ANY(pg_blocking_pids(pid)) LIMIT 1",
                    [format!("{statement_prefix}%").into(), pid.into()],
                ))
                .await
                .unwrap();
            if let Some(waiter) = waiter {
                return waiter.try_get_by_index(0).unwrap();
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("未观察到预期的 PostgreSQL 锁等待：{statement_prefix}"))
}
