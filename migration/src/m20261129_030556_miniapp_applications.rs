use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();
        db.execute_unprepared(
            r#"
CREATE TABLE miniapp_applications (
    id uuid PRIMARY KEY CHECK (id <> '00000000-0000-0000-0000-000000000000'),
    key text COLLATE "C" NOT NULL UNIQUE CHECK (
        octet_length(key) <= 63 AND key ~ '^[a-z0-9]+(-[a-z0-9]+)*$'
    ),
    wechat_app_id text COLLATE "C" NOT NULL UNIQUE CHECK (wechat_app_id <> '')
)
"#,
        )
        .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.drop_table(
            Table::drop()
                .table(Alias::new("miniapp_applications"))
                .to_owned(),
        )
        .await
    }
}
