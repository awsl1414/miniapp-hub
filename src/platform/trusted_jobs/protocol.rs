use sea_orm::{DatabaseConnection, DatabaseTransaction};

use crate::models::{
    miniapp_customer_service_inboxes::trusted_clean as inbox,
    miniapp_trusted_jobs::{self as ledger, Binding, Denied},
};

pub(super) struct Qualification<'a> {
    db: &'a DatabaseConnection,
    proof: [u8; 32],
}

pub(super) async fn redeem<'db>(
    db: &'db DatabaseConnection,
    proof: [u8; 32],
    binding: Binding<'_>,
) -> Result<Qualification<'db>, Denied> {
    redeem_with_commit(db, proof, binding, ledger::commit).await
}

pub(super) async fn redeem_with_commit<'db>(
    db: &'db DatabaseConnection,
    proof: [u8; 32],
    binding: Binding<'_>,
    commit: impl AsyncFnOnce(DatabaseTransaction) -> Result<(), Denied>,
) -> Result<Qualification<'db>, Denied> {
    let txn = ledger::begin(db).await?;
    ledger::claim(&txn, &proof, binding).await?;
    commit(txn).await?;
    Ok(Qualification { db, proof })
}

impl Qualification<'_> {
    pub(super) async fn clean(self, cancelled: impl Fn() -> bool) -> Result<i32, Denied> {
        if cancelled() {
            return Err(Denied::Rejected);
        }
        let txn = ledger::begin(self.db).await?;
        inbox::prepare(&txn, &self.proof).await?;
        if cancelled() {
            return Err(Denied::Rejected);
        }
        let count = inbox::finish(&txn, &self.proof).await?;
        inbox::confirm(&txn, &self.proof).await?;
        if cancelled() {
            return Err(Denied::Rejected);
        }
        // 发出 COMMIT 后等待确认；之后的取消不能证明无效果。
        ledger::commit(txn).await?;
        Ok(count)
    }
}
