use migration::{MigrationName, MigrationTrait, MigratorTrait, SchemaManager};
use sea_orm::{ConnectionTrait, DbErr};

#[path = "publication_facts_migrations.rs"]
mod publication;

pub struct DomainMissing;

impl MigratorTrait for DomainMissing {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut migrations = publication::PublicationFacts::migrations();
        migrations.push(Box::new(Events));
        migrations
    }
}

struct Events;

impl MigrationName for Events {
    fn name(&self) -> &str {
        "m20261201_025205_precision_speed_domain_missing"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for Events {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(include_str!(
                "../../../migration/src/precision_speed_domain_missing_up.sql"
            ))
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(include_str!(
                "../../../migration/src/precision_speed_domain_missing_down.sql"
            ))
            .await?;
        Ok(())
    }
}
