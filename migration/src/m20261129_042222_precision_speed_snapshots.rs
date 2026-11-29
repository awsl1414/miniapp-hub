use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();
        db.execute_unprepared(
            r#"
CREATE TABLE precision_speed_snapshots (
    source text COLLATE "C" NOT NULL CHECK (source = 'speedtest-cn/CN.csv'),
    id bigint GENERATED ALWAYS AS IDENTITY,
    content_sha256 text COLLATE "C" NOT NULL CHECK (content_sha256 ~ '^[0-9a-f]{64}$'),
    source_ref text NOT NULL CHECK (btrim(source_ref) <> ''),
    synced_at timestamptz NOT NULL,
    nodes jsonb NOT NULL CHECK (jsonb_typeof(nodes) = 'object' AND nodes <> '{}'::jsonb),
    PRIMARY KEY (source, id),
    UNIQUE (source, content_sha256)
)
"#,
        )
        .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.drop_table(
            Table::drop()
                .table(Alias::new("precision_speed_snapshots"))
                .to_owned(),
        )
        .await
    }
}
