use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();
        db.execute_unprepared(
            r#"
CREATE TABLE precision_speed_catalogs (
    source text COLLATE "C" PRIMARY KEY CHECK (source = 'speedtest-cn/CN.csv'),
    revision bigint NOT NULL DEFAULT 0 CHECK (revision >= 0),
    snapshot_id bigint,
    last_synced_at timestamptz,
    FOREIGN KEY (source, snapshot_id) REFERENCES precision_speed_snapshots (source, id),
    CHECK ((snapshot_id IS NULL) = (revision = 0))
);
INSERT INTO precision_speed_catalogs (source) VALUES ('speedtest-cn/CN.csv');
"#,
        )
        .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.drop_table(
            Table::drop()
                .table(Alias::new("precision_speed_catalogs"))
                .to_owned(),
        )
        .await
    }
}
