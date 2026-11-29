use sea_orm::{ConnectionTrait, DbBackend, DbErr, QueryResult, Statement, Value};

pub(crate) const CLOCK_MS: &str = "floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint";

pub(crate) async fn clock(
    db: &impl ConnectionTrait,
    session: Option<i64>,
) -> Result<Option<i64>, DbErr> {
    row(
        db,
        "WITH timing AS MATERIALIZED (SELECT clock_timestamp() AS now)
        SELECT floor(extract(epoch FROM now) * 1000)::bigint AS ms FROM timing
        WHERE $1::bigint IS NULL OR EXISTS (SELECT 1 FROM miniapp_sessions WHERE id=$1
            AND revoked_at IS NULL AND expires_at > timing.now)",
        vec![session.into()],
    )
    .await?
    .map(|r| r.try_get("", "ms"))
    .transpose()
}

pub(crate) async fn row(
    db: &impl ConnectionTrait,
    sql: &str,
    args: Vec<Value>,
) -> Result<Option<QueryResult>, DbErr> {
    db.query_one_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        args,
    ))
    .await
}

pub(crate) async fn change(
    db: &impl ConnectionTrait,
    sql: &str,
    args: Vec<Value>,
) -> Result<(), DbErr> {
    db.execute_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        args,
    ))
    .await?;
    Ok(())
}
