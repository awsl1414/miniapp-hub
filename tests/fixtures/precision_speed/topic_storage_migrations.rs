use migration::{MigrationTrait, Migrator, MigratorTrait};

pub struct BeforeTopics;

impl MigratorTrait for BeforeTopics {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        ThroughTopics::migrations()
            .into_iter()
            .take_while(|migration| {
                migration.name() != "m20261201_020019_precision_speed_community_topics"
            })
            .collect()
    }
}

pub struct ThroughTopics;

impl MigratorTrait for ThroughTopics {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        Migrator::migrations()
            .into_iter()
            .take_while(|migration| {
                migration.name() != "m20261201_023912_precision_speed_community_topic_submissions"
            })
            .collect()
    }
}

pub struct ThroughSubmissions;

impl MigratorTrait for ThroughSubmissions {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut migrations = Migrator::migrations();
        let last = migrations
            .iter()
            .position(|migration| {
                migration.name() == "m20261201_023912_precision_speed_community_topic_submissions"
            })
            .expect("标准迁移必须登记 B2 提交快照");
        migrations.truncate(last + 1);
        migrations
    }
}
