use sea_orm::{
    AccessMode, ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr,
    IsolationLevel, RuntimeErr, Statement, TransactionTrait, prelude::Uuid, sqlx,
};

pub(crate) struct Binding<'a> {
    pub app: Uuid,
    pub principal: &'a str,
    pub issuer: &'a str,
    pub audience: &'a str,
    pub generation: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Denied {
    Rejected,
    Storage,
    RolledBack,
    CommitUnknown,
}

pub(crate) async fn begin(db: &DatabaseConnection) -> Result<DatabaseTransaction, Denied> {
    let txn = db
        .begin_with_config(
            Some(IsolationLevel::ReadCommitted),
            Some(AccessMode::ReadWrite),
        )
        .await
        .map_err(|_| Denied::Storage)?;
    txn.execute_unprepared("SET LOCAL synchronous_commit = on; SET LOCAL lock_timeout = '5s'; SET LOCAL statement_timeout = '10s'")
        .await.map_err(|_| Denied::Storage)?;
    Ok(txn)
}

pub(crate) async fn claim(
    txn: &DatabaseTransaction,
    proof: &[u8; 32],
    binding: Binding<'_>,
) -> Result<(), Denied> {
    let row = txn
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT claim_trusted_clean($1, $2, $3, $4, $5, $6) AS allowed",
            [
                proof.to_vec().into(),
                binding.app.into(),
                binding.principal.into(),
                binding.issuer.into(),
                binding.audience.into(),
                binding.generation.into(),
            ],
        ))
        .await
        .map_err(|_| Denied::Storage)?
        .ok_or(Denied::Storage)?;
    if row
        .try_get::<bool>("", "allowed")
        .map_err(|_| Denied::Storage)?
    {
        Ok(())
    } else {
        Err(Denied::Rejected)
    }
}

pub(crate) async fn commit(txn: DatabaseTransaction) -> Result<(), Denied> {
    txn.commit().await.map_err(|e| {
        if let DbErr::Query(RuntimeErr::SqlxError(e)) = e
            && let sqlx::Error::Database(e) = e.as_ref()
            && e.code().is_some_and(|code| {
                code.starts_with("23") || matches!(code.as_ref(), "40001" | "40P01")
            })
        {
            Denied::RolledBack
        } else {
            Denied::CommitUnknown
        }
    })
}
