use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// 帖子附件是提交时就固化的读数快照，只含公开投影需要的三个读数。
///
/// 三列同生同灭：部分写入会让公开投影无法判断「有没有附件」，因此用一条 CHECK
/// 约束要求全空或全非空。这里不存成绩的 `resultId`、节点、方法或原报告：
/// 快照一旦固化就与成绩域脱钩，撤榜/删除不会回写到帖子，也不会经由帖子泄露
/// 成绩身份。可回退：回退即删除附件快照，属已公开内容的事实变更。
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                "ALTER TABLE precision_speed_community_text_posts
                    ADD COLUMN attachment_download_bps bigint,
                    ADD COLUMN attachment_upload_bps bigint,
                    ADD COLUMN attachment_latency_ms bigint,
                    ADD CONSTRAINT ps_community_attachment_readings CHECK (
                        (attachment_download_bps IS NULL AND attachment_upload_bps IS NULL
                            AND attachment_latency_ms IS NULL)
                        OR (attachment_download_bps BETWEEN 1 AND 9007199254740991
                            AND attachment_upload_bps BETWEEN 1 AND 9007199254740991
                            AND attachment_latency_ms BETWEEN 0 AND 9007199254740991))",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(
                "ALTER TABLE precision_speed_community_text_posts
                    DROP CONSTRAINT ps_community_attachment_readings,
                    DROP COLUMN attachment_latency_ms,
                    DROP COLUMN attachment_upload_bps,
                    DROP COLUMN attachment_download_bps",
            )
            .await?;
        Ok(())
    }
}
