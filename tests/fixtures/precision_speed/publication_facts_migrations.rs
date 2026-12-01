use migration::{MigrationName, MigrationTrait, MigratorTrait, SchemaManager};
use sea_orm::{ConnectionTrait, DbErr};

pub struct PublicationFacts;

impl MigratorTrait for PublicationFacts {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![Box::new(Facts)]
    }
}

struct Facts;

impl MigrationName for Facts {
    fn name(&self) -> &str {
        "m20261201_020856_precision_speed_publication_facts"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for Facts {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(include_str!(
                "../../../migration/src/precision_speed_publication_facts_up.sql"
            ))
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(include_str!(
                "../../../migration/src/precision_speed_publication_facts_down.sql"
            ))
            .await?;
        Ok(())
    }
}
