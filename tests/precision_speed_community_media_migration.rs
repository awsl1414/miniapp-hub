//! 社区配图待审状态与读投影字段的迁移验收。
//!
//! 基线迁移已经加了 `media_pending_v1` 状态、零计数约束、`(应用, 帖子, 版本)` 出处外键与
//! 生成列；本用例验证放开新写之前的库存口径：旧文字帖不受影响，无出处、错版、伪指针与
//! 非零计数的脏行一律由库拒绝，而不是等到读路径才暴露。

mod common;

use sea_orm::prelude::Uuid;
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement, TransactionTrait};

const APP: Uuid = Uuid::from_u128(1);
const USER: Uuid = Uuid::from_u128(2);
const POST: Uuid = Uuid::from_u128(3);
/// 非公开文字帖：`published_at_ms` 为空，可以走到「待审出处」这条约束上。
const DRAFTED: Uuid = Uuid::from_u128(6);
const SLOT: Uuid = Uuid::from_u128(4);
const WORK: Uuid = Uuid::from_u128(5);

fn sql(text: impl Into<String>) -> Statement {
    Statement::from_string(DbBackend::Postgres, text.into())
}

/// 一条已公开的纯文字帖：迁移后它的可见性与字段都不变。
async fn seed(db: &DatabaseConnection) {
    for statement in [
        format!("INSERT INTO miniapp_applications VALUES ('{APP}','dirty','wxDirtyFixture')"),
        format!(
            "INSERT INTO miniapp_identities (id,app_id,open_id) VALUES ('{USER}','{APP}','open-dirty')"
        ),
        format!(
            "INSERT INTO precision_speed_community_text_profiles VALUES ('{APP}','{USER}','合成昵称')"
        ),
        format!(
            "INSERT INTO precision_speed_community_text_posts
                (id,app_id,user_id,draft_id,draft_digest,category,title,body,revision,state,
                 submitted_at_ms,published_at_ms,reply_count,review_fields)
             VALUES ('{POST}','{APP}','{USER}','d',decode(repeat('00',32),'hex'),'networkExperience','旧标题','旧正文',1,
                 'published',1000,2000,0,'[]'::jsonb)"
        ),
        format!(
            "INSERT INTO precision_speed_community_text_posts
                (id,app_id,user_id,draft_id,draft_digest,category,title,body,revision,state,
                 submitted_at_ms,published_at_ms,reply_count,review_fields)
             VALUES ('{DRAFTED}','{APP}','{USER}','drafted',decode(repeat('01',32),'hex'),'networkExperience','驳回标题','驳回正文',1,
                 'rejected',1000,NULL,0,'[]'::jsonb)"
        ),
    ] {
        db.execute_unprepared(&statement).await.unwrap();
    }
}

/// 已公开文字帖在迁移后没有待审出处，两个生成列保持空。
async fn text_post_is_untouched(db: &DatabaseConnection) {
    let row = db
        .query_one_raw(sql(format!(
            "SELECT media_pending_revision IS NULL AND media_pending_approved IS NULL AS clean,
                    state = 'published' AND published_at_ms = 2000 AS public,
                    reply_count = 0 AS zero
             FROM precision_speed_community_text_posts WHERE id='{POST}'"
        )))
        .await
        .unwrap()
        .unwrap();
    for field in ["clean", "public", "zero"] {
        let value: bool = row.try_get("", field).unwrap();
        assert!(value, "{field}");
    }
    let admissions = db
        .query_one_raw(sql(format!(
            "SELECT count(*) AS n FROM precision_speed_community_media_admissions WHERE post_id='{POST}'"
        )))
        .await
        .unwrap()
        .unwrap();
    let recorded: i64 = admissions.try_get("", "n").unwrap();
    assert_eq!(recorded, 0, "旧帖没有配图受理记录");
}

/// 立即约束的拒绝在语句上就发生，事务不会进入「已提交但脏」的状态。
async fn immediate_rejection(db: &DatabaseConnection, statement: &str) {
    assert!(
        db.execute_unprepared(statement).await.is_err(),
        "库必须拒绝：{statement}"
    );
}

#[tokio::test]
async fn media_pending_state_rejects_dirty_rows_and_keeps_text_versions() {
    common::db::Scope::run(async |scope| {
        let db = scope.db();
        seed(db).await;
        text_post_is_untouched(db).await;

        // 无出处的新状态：延迟外键在提交时才拒绝，写入语句本身不报错。
        let tx = db.begin().await.unwrap();
        tx.execute_unprepared(&format!(
            "UPDATE precision_speed_community_text_posts SET state='media_pending_v1' WHERE id='{DRAFTED}'"
        ))
        .await
        .unwrap();
        assert!(
            tx.commit().await.is_err(),
            "无受理出处的待审状态必须整笔提交失败"
        );
        text_post_is_untouched(db).await;

        // 错版：出处指向别的版本，同样不能被待审状态引用。
        let tx = db.begin().await.unwrap();
        tx.execute_unprepared(&format!(
            "INSERT INTO precision_speed_community_media_admissions
                (app_id,post_id,revision,user_id,draft_id,session_id,work_id,approved,deadline_ms,last_position)
             VALUES ('{APP}','{DRAFTED}',2,'{USER}','drafted',1,'{WORK}',true,1000,0)"
        ))
        .await
        .unwrap();
        tx.execute_unprepared(&format!(
            "UPDATE precision_speed_community_text_posts SET state='media_pending_v1' WHERE id='{DRAFTED}'"
        ))
        .await
        .unwrap();
        assert!(tx.commit().await.is_err(), "错版出处必须提交失败");
        text_post_is_untouched(db).await;

        // 待审版必须零计数、零发布时间、空审核字段；任何一项非零都是脏行。
        immediate_rejection(
            db,
            &format!(
                "UPDATE precision_speed_community_text_posts
                 SET state='media_pending_v1', reply_count=1 WHERE id='{DRAFTED}'"
            ),
        )
        .await;
        immediate_rejection(
            db,
            &format!(
                "UPDATE precision_speed_community_text_posts
                 SET state='media_pending_v1', review_fields='[{{\"title\":null}}]'::jsonb
                 WHERE id='{DRAFTED}'"
            ),
        )
        .await;
        immediate_rejection(
            db,
            &format!(
                "UPDATE precision_speed_community_text_posts
                 SET state='media_pending_v1', published_at_ms=2000 WHERE id='{DRAFTED}'"
            ),
        )
        .await;
        // 历史禁令仍在：字面 'pending' 不是合法状态。
        immediate_rejection(
            db,
            &format!("UPDATE precision_speed_community_text_posts SET state='pending' WHERE id='{DRAFTED}'"),
        )
        .await;
        immediate_rejection(
            db,
            &format!("UPDATE precision_speed_community_text_posts SET state='unknown' WHERE id='{DRAFTED}'"),
        )
        .await;
        text_post_is_untouched(db).await;
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn media_candidate_pointers_must_resolve_through_reservations_and_attempts() {
    common::db::Scope::run(async |scope| {
        let db = scope.db();
        seed(db).await;

        // 伪指针：候选引用的槽不在预留表里，外键直接拒绝，读路径不会看到半个公开版。
        let tx = db.begin().await.unwrap();
        tx.execute_unprepared(&format!(
            "INSERT INTO precision_speed_community_media_admissions
                (app_id,post_id,revision,user_id,draft_id,session_id,work_id,approved,deadline_ms,last_position)
             VALUES ('{APP}','{POST}',1,'{USER}','d',1,'{WORK}',true,1000,0)"
        ))
        .await
        .unwrap();
        let fake = tx
            .execute_unprepared(&format!(
                "INSERT INTO precision_speed_community_media_private_images
                    (work_id,app_id,user_id,draft_id,session_id,last_position,position,slot_id,generation,attempt_id)
                 VALUES ('{WORK}','{APP}','{USER}','d',1,0,0,'{SLOT}','{SLOT}',NULL)"
            ))
            .await;
        assert!(fake.is_err(), "未登记的槽不能被候选引用");
        tx.rollback().await.unwrap();

        // 负的位置越过受理记录声明的最末位置：同样在写入时拒绝。
        let tx = db.begin().await.unwrap();
        tx.execute_unprepared(&format!(
            "INSERT INTO precision_speed_community_media_admissions
                (app_id,post_id,revision,user_id,draft_id,session_id,work_id,approved,deadline_ms,last_position)
             VALUES ('{APP}','{POST}',1,'{USER}','d',1,'{WORK}',true,1000,0)"
        ))
        .await
        .unwrap();
        let overflow = tx
            .execute_unprepared(&format!(
                "INSERT INTO precision_speed_community_media_private_images
                    (work_id,app_id,user_id,draft_id,session_id,last_position,position,slot_id,generation,attempt_id)
                 VALUES ('{WORK}','{APP}','{USER}','d',1,0,1,'{SLOT}','{SLOT}',NULL)"
            ))
            .await;
        assert!(overflow.is_err(), "位置超出声明范围必须拒绝");
        tx.rollback().await.unwrap();
        text_post_is_untouched(db).await;
        Ok(())
    })
    .await
    .unwrap();
}
