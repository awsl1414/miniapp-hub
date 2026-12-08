use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TABLE precision_speed_probe_budgets (
                endpoint_hash bytea PRIMARY KEY CHECK (octet_length(endpoint_hash) = 32),
                reserved_at timestamptz[] NOT NULL CHECK (cardinality(reserved_at) BETWEEN 1 AND 6)
            )",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE precision_speed_probe_budgets")
            .await?;
        Ok(())
    }
}
