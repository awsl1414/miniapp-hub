use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, Statement, TryGetable};

use crate::models::miniapp_trusted_jobs::Denied;

async fn check<T: TryGetable>(
    txn: &DatabaseTransaction,
    proof: &[u8; 32],
    sql: &'static str,
) -> Result<T, Denied> {
    txn.query_one_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        [proof.to_vec().into()],
    ))
    .await
    .map_err(|_| Denied::Storage)?
    .ok_or(Denied::Storage)?
    .try_get("", "result")
    .map_err(|_| Denied::Storage)
}

pub(crate) async fn prepare(txn: &DatabaseTransaction, proof: &[u8; 32]) -> Result<(), Denied> {
    if check::<bool>(txn, proof, "SELECT prepare_trusted_clean($1) AS result").await? {
        Ok(())
    } else {
        Err(Denied::Rejected)
    }
}

pub(crate) async fn finish(txn: &DatabaseTransaction, proof: &[u8; 32]) -> Result<i32, Denied> {
    check::<Option<i32>>(txn, proof, "SELECT finish_trusted_clean($1) AS result")
        .await?
        .ok_or(Denied::Rejected)
}

pub(crate) async fn confirm(txn: &DatabaseTransaction, proof: &[u8; 32]) -> Result<(), Denied> {
    if check::<bool>(txn, proof, "SELECT confirm_trusted_clean($1) AS result").await? {
        Ok(())
    } else {
        Err(Denied::Rejected)
    }
}
