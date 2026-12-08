use migration::{MigrationTrait, Migrator, MigratorTrait};

/// 帖子附件列随帖子存储面前置到回退边界之前。
///
/// 这些夹具只模拟**约束状态**的历史（例如 `no_pending` 尚未建立），不模拟列龄：
/// 当前代码读写帖子行需要实体声明的全部列，缺了附件列连「写一条纯文字帖」都会失败。
/// 附件迁移只改帖子表的列，因此前置不改变各夹具要检验的约束与迁移台账长度。
const POST_ATTACHMENT: &str = "m20261202_060000_precision_speed_community_post_attachment";
const BEFORE_ROLLBACK: &str = "m20261130_120425_miniapp_trusted_job_clean";
const B2_SUBMISSIONS: &str = "m20261201_023912_precision_speed_community_topic_submissions";
const TOPICS: &str = "m20261201_020019_precision_speed_community_topics";

/// 到 `last` 为止的 schema（`inclusive` 为假时不含它），并前置帖子附件列。
fn schema(last: &str, inclusive: bool) -> Vec<Box<dyn MigrationTrait>> {
    let mut migrations = Migrator::migrations();
    let attachment = migrations
        .iter()
        .position(|migration| migration.name() == POST_ATTACHMENT)
        .map(|index| migrations.remove(index))
        .expect("标准迁移必须登记帖子附件列");
    let index = migrations
        .iter()
        .position(|migration| migration.name() == last)
        .unwrap_or_else(|| panic!("标准迁移必须登记 {last}"));
    migrations.truncate(if inclusive { index + 1 } else { index });
    let boundary = migrations
        .iter()
        .position(|migration| migration.name() == BEFORE_ROLLBACK)
        .expect("夹具的回退边界必须存在");
    migrations.insert(boundary, attachment);
    migrations
}

pub struct BeforeTopics;

impl MigratorTrait for BeforeTopics {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        ThroughTopics::migrations()
            .into_iter()
            .take_while(|migration| migration.name() != TOPICS)
            .collect()
    }
}

pub struct ThroughTopics;

pub struct ThroughSubmissions;

impl MigratorTrait for ThroughTopics {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        schema(B2_SUBMISSIONS, false)
    }
}

impl MigratorTrait for ThroughSubmissions {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        schema(B2_SUBMISSIONS, true)
    }
}
