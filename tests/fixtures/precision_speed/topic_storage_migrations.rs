use migration::{MigrationName, MigrationTrait, Migrator, MigratorTrait, SchemaManager};
use sea_orm::{ConnectionTrait, DbErr};

pub struct BeforeTopics;

impl MigratorTrait for BeforeTopics {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut migrations = Migrator::migrations();
        if let Some(index) = migrations.iter().position(|m| m.name() == Topics.name()) {
            migrations.truncate(index);
        }
        migrations
    }
}

pub struct ThroughTopics;

impl MigratorTrait for ThroughTopics {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut migrations = BeforeTopics::migrations();
        migrations.push(Box::new(Topics));
        migrations
    }
}

pub struct ThroughSubmissions;

impl MigratorTrait for ThroughSubmissions {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut migrations = ThroughTopics::migrations();
        migrations.push(Box::new(Submissions));
        migrations
    }
}

// 组合验证用正式 R7 账本及原迁移 SQL，不另造 R7 约束或维护表定义。
macro_rules! migration_sql {
    ($ty:ident, $name:literal) => {
        struct $ty;

        impl MigrationName for $ty {
            fn name(&self) -> &str {
                $name
            }
        }

        #[async_trait::async_trait]
        impl MigrationTrait for $ty {
            async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
                manager
                    .get_connection()
                    .execute_unprepared(include_str!(concat!(
                        "../../../migration/src/",
                        $name,
                        ".up.sql"
                    )))
                    .await?;
                Ok(())
            }

            async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
                manager
                    .get_connection()
                    .execute_unprepared(include_str!(concat!(
                        "../../../migration/src/",
                        $name,
                        ".down.sql"
                    )))
                    .await?;
                Ok(())
            }
        }
    };
}

migration_sql!(Topics, "m20261201_020019_precision_speed_community_topics");
migration_sql!(
    Submissions,
    "m20261201_023912_precision_speed_community_topic_submissions"
);
