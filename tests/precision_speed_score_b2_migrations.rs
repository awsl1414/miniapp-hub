mod common;

use common::db::Scope;
use migration::{MigrationTrait, Migrator, MigratorTrait};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, DbErr, Statement};
use serde_json::{Value, json};

const B2: &[&str] = &[
    "m20261129_030556_miniapp_applications",
    "m20261129_030601_miniapp_identities",
    "m20261129_030606_miniapp_sessions",
    "m20261129_042222_precision_speed_snapshots",
    "m20261129_042326_precision_speed_catalogs",
    "m20261129_042326_precision_speed_admissions",
    "m20261129_044511_precision_speed_community_text_profiles",
    "m20261129_044515_precision_speed_community_text_posts",
    "m20261129_044518_precision_speed_community_text_replies",
    "m20261129_044520_precision_speed_community_text_receipts",
    "m20261129_051142_precision_speed_community_moderation_maintainers",
    "m20261129_051142_precision_speed_community_moderation_cases",
    "m20261129_051142_precision_speed_community_moderation_reports",
    "m20261129_051143_precision_speed_community_moderation_actions",
    "m20261129_062334_miniapp_profile_privacy",
    "m20261129_065351_miniapp_customer_service_inboxes",
    "m20261129_065352_miniapp_private_files",
    "m20261129_154444_private_file_references",
    "m20261129_170706_miniapp_media_reviews",
    "m20261129_174538_precision_speed_probe_budgets",
    "m20261129_180001_miniapp_phone_claims",
    "m20261129_180002_miniapp_phone_bindings",
    "m20261129_184009_miniapp_profile_avatars",
    "m20261130_120425_miniapp_trusted_job_clean",
    "m20261130_112725_precision_speed_community_text_no_pending",
    "m20261201_020019_precision_speed_community_topics",
    "m20261201_020856_precision_speed_publication_facts",
    "m20261201_023912_precision_speed_community_topic_submissions",
];
const SCORE: &[&str] = &[
    "m20261201_014642_create_precision_speed_private_results",
    "m20261201_021151_scope_precision_speed_private_claims",
    "m20261201_024618_store_precision_speed_public_results",
    "m20261201_025205_precision_speed_domain_missing",
    "m20261201_110000_scope_precision_speed_public_cohorts",
];
// 目录采集账本与旧目录退役排在成绩迁移之后。
const WEB: &[&str] = &[
    "m20261201_121500_precision_speed_web_job",
    "m20261201_121600_retire_precision_speed_catalog_legacy",
];
// 社区媒体四笔只向前：回退会拒绝丢弃已交付的预留、受理与图片公开事实。
const MEDIA: &[&str] = &[
    "m20261202_000100_precision_speed_community_media_reservations",
    "m20261202_000200_precision_speed_community_media_admission",
    "m20261202_000300_precision_speed_community_forum_claim",
    "m20261202_000400_precision_speed_community_image_publication_fact",
];
// 发布证据三表可回退：它们是候选投影的读取证据，尚未接入真实健康/计量写口。
const EVIDENCE: &[&str] = &["m20261202_010000_precision_speed_publication_evidence"];
// 成绩用途登记只建结构、可回退；排在社区媒体与发布证据之后。
const RESULT_REGISTRATION: &[&str] = &["m20261202_010000_precision_speed_result_registration"];
// 健康测量的尝试账本在成绩登记之后追加，可回退且不进入候选投影。
const HEALTH_ATTEMPTS: &[&str] = &["m20261202_020000_precision_speed_health_attempts"];
// 成绩登记表退役：删除旧登记表并移除私有行上的同意代次列，可回退。
const REPORTING_PREFS: &[&str] = &["m20261202_030000_precision_speed_result_reporting_prefs"];
// 用户级上报开关作废：撤除 030000 建出的偏好表，回退时按原定义重建。
const DROP_REPORTING_PREFS: &[&str] =
    &["m20261202_040000_drop_precision_speed_result_reporting_prefs"];
// 社区图票只存摘要与截止，可回退：回退即让未过期票失效。
const GRANTS: &[&str] = &["m20261202_050000_precision_speed_community_image_grants"];
// 帖子附件列可回退：回退即丢弃已公开帖子的附件快照（读数事实变更）。
const POST_ATTACHMENT: &[&str] = &["m20261202_060000_precision_speed_community_post_attachment"];
// 测试小程序 b 的条目表排在最后，可回退：回退只丢靶子数据，不影响任何产品能力。
const DEMO_B: &[&str] = &["m20261203_000000_demo_b_items"];
// 榜单排序键的生成列追加在末尾，可回退：回退即回到按完成时间排序。
const DOWNLOAD_ORDER: &[&str] = &["m20261203_010000_precision_speed_public_results_download_order"];
// 成绩行记下行来源列追加在末尾，可回退：回退只丢这一列，不丢成绩。
const DOWNLOAD_SOURCE: &[&str] = &["m20261203_020000_precision_speed_round_download_source"];
// 下行来源多出 Apple：只放宽已登记的 CHECK 取值，可回退。
const APPLE_SOURCE: &[&str] = &["m20261204_010000_precision_speed_apple_download_source"];
// 下行来源按下载方式命名：旧供应商取值归为 direct 并收窄 CHECK，可回退。
const DOWNLOAD_SOURCE_KIND: &[&str] = &["m20261204_020000_precision_speed_download_source_kind"];

/// 已应用与待应用的迁移名必须与实际写入顺序一致。
async fn assert_ledger(db: &DatabaseConnection, applied_tail: &[&str], pending_tail: &[&str]) {
    let expected = [B2, applied_tail].concat();
    let actual: Vec<String> = scalar(
        db,
        // 隔离测试的账本仅顺序插入，不能用时间戳或版本字典序替代写入顺序。
        "SELECT ARRAY(SELECT version FROM seaql_migrations ORDER BY ctid)",
    )
    .await;
    assert_eq!(actual, expected);
    let applied = Migrator::get_applied_migrations(db).await.unwrap();
    assert_eq!(
        applied.iter().map(|m| m.name()).collect::<Vec<_>>(),
        expected
    );
    let pending = Migrator::get_pending_migrations(db).await.unwrap();
    assert_eq!(
        pending.iter().map(|m| m.name()).collect::<Vec<_>>(),
        pending_tail
    );
}

/// 可回退的账本段：成绩登记可回退，社区媒体四笔不能。
fn reversible_tail() -> Vec<&'static str> {
    [SCORE, WEB].concat()
}

/// B2 之后的完整账本，含只向前的社区媒体四笔、发布证据三表与可回退的成绩登记。
fn full_tail() -> Vec<&'static str> {
    [
        SCORE,
        WEB,
        MEDIA,
        EVIDENCE,
        RESULT_REGISTRATION,
        HEALTH_ATTEMPTS,
        REPORTING_PREFS,
        DROP_REPORTING_PREFS,
        GRANTS,
        POST_ATTACHMENT,
        DEMO_B,
        DOWNLOAD_ORDER,
        DOWNLOAD_SOURCE,
        APPLE_SOURCE,
        DOWNLOAD_SOURCE_KIND,
    ]
    .concat()
}

struct Empty;

impl MigratorTrait for Empty {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![]
    }
}

async fn scalar<T: sea_orm::TryGetable>(db: &DatabaseConnection, sql: &str) -> T {
    db.query_one_raw(Statement::from_string(DbBackend::Postgres, sql))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

async fn seed_b2(db: &DatabaseConnection) {
    db.execute_unprepared(
        r#"
INSERT INTO miniapp_applications VALUES ('00000000-0000-4000-8000-000000000001', 'score-b2', 'synthetic');
INSERT INTO miniapp_identities (app_id,id,open_id) VALUES
    ('00000000-0000-4000-8000-000000000001','00000000-0000-4000-8000-000000000002','synthetic');
INSERT INTO precision_speed_community_text_profiles SELECT app_id,id,'合成昵称' FROM miniapp_identities;
INSERT INTO precision_speed_community_text_posts
    (app_id,id,user_id,draft_id,draft_digest,category,title,body,revision,state,submitted_at_ms,published_at_ms,reply_count,review_fields)
    SELECT app_id,'00000000-0000-4000-8000-000000000003',id,'migration-draft',sha256(uuid_send(id)),
        'experience','合成标题','B2 合成正文',1,'published',1000,1000,0,'[]'
    FROM miniapp_identities;
INSERT INTO precision_speed_community_topic_names
    SELECT app_id,'00000000-0000-4000-8000-000000000004','migration','Migration',1,1000
    FROM precision_speed_community_text_posts;
INSERT INTO precision_speed_community_topic_links (app_id,post_id,topic_id,revision,position,published_at_ms)
    SELECT p.app_id,p.id,t.id,p.revision,0,p.published_at_ms
    FROM precision_speed_community_text_posts p JOIN precision_speed_community_topic_names t USING(app_id);
INSERT INTO precision_speed_community_topic_snapshots (app_id,post_id,revision,reviewed_choices,submitted_choices_v1)
    SELECT l.app_id,l.post_id,l.revision,jsonb_build_array(choice),
        jsonb_build_array(jsonb_build_object('requested',jsonb_build_object('name',t.display_name),'resolved',choice))
    FROM precision_speed_community_topic_links l JOIN precision_speed_community_topic_names t ON t.app_id=l.app_id AND t.id=l.topic_id
    CROSS JOIN LATERAL (SELECT jsonb_build_object('position',l.position,'key',t.normalized_name,'display',t.display_name,'source','NewName') AS choice) c;
INSERT INTO precision_speed_community_text_receipts (app_id,user_id,operation,action_key,payload_digest,result,purge_at_ms)
    SELECT app_id,user_id,'submit','migration-receipt',draft_digest,
        jsonb_build_object('SubmissionVersion',jsonb_build_object('post_id',id,'revision',revision)),5000
    FROM precision_speed_community_text_posts;
"#,
    )
    .await
    .unwrap();
}

async fn b2_rows(db: &DatabaseConnection) -> Value {
    scalar(
        db,
        // 000200 给帖子表补两个媒体生成列、060000 补三列附件（都默认 NULL）；
        // 快照只比 B2 字段，减列后各阶段可比。
        "SELECT jsonb_build_array(to_jsonb(p) - 'media_pending_revision' - 'media_pending_approved'
                - 'attachment_download_bps' - 'attachment_upload_bps' - 'attachment_latency_ms',
            to_jsonb(t),to_jsonb(l),to_jsonb(s),to_jsonb(r))
         FROM precision_speed_community_text_posts p
         JOIN precision_speed_community_topic_links l ON l.app_id=p.app_id AND l.post_id=p.id
         JOIN precision_speed_community_topic_names t ON t.app_id=l.app_id AND t.id=l.topic_id
         JOIN precision_speed_community_topic_snapshots s ON s.app_id=l.app_id AND s.post_id=l.post_id
         JOIN precision_speed_community_text_receipts r ON r.app_id=p.app_id AND r.user_id=p.user_id",
    )
    .await
}

#[tokio::test]
async fn clean_standard_migrator_has_exact_composed_ledger() {
    Scope::run(async |scope| {
        assert_ledger(scope.db(), &full_tail(), &[]).await;
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn standard_migrator_preserves_b2_through_score_upgrade_down_and_reapply() {
    Scope::run_with::<Empty, _>(async |scope| {
        let db = scope.db();
        Migrator::up(db, Some(B2.len().try_into().unwrap())).await?;
        assert_ledger(db, &[], &full_tail()).await;
        seed_b2(db).await;
        let original = b2_rows(db).await;
        assert_eq!(original[0]["body"], "B2 合成正文");
        assert_eq!(original[1]["public_post_count"], 1);
        assert_eq!(original[4]["result"]["SubmissionVersion"]["revision"], 1);

        // 只向前的社区媒体四笔不进回退步数，回退前先只应用到可逆段。
        Migrator::up(db, Some(reversible_tail().len().try_into().unwrap())).await?;
        assert_ledger(
            db,
            &reversible_tail(),
            &[
                MEDIA,
                EVIDENCE,
                RESULT_REGISTRATION,
                HEALTH_ATTEMPTS,
                REPORTING_PREFS,
                DROP_REPORTING_PREFS,
                GRANTS,
                POST_ATTACHMENT,
                DEMO_B,
                DOWNLOAD_ORDER,
                DOWNLOAD_SOURCE,
                APPLE_SOURCE,
                DOWNLOAD_SOURCE_KIND,
            ]
            .concat(),
        )
        .await;
        assert_eq!(b2_rows(db).await, original);
        assert!(score_tables_present(db).await);

        Migrator::down(db, Some(reversible_tail().len().try_into().unwrap())).await?;
        assert_ledger(db, &[], &full_tail()).await;
        assert_eq!(b2_rows(db).await, original);
        assert!(!score_tables_present(db).await);

        Migrator::up(db, None).await?;
        assert_ledger(db, &full_tail(), &[]).await;
        assert_eq!(b2_rows(db).await, original);
        assert!(score_tables_present(db).await);
        Ok(())
    })
    .await
    .unwrap();
}

async fn score_tables_present(db: &DatabaseConnection) -> bool {
    let count: i64 = scalar(
        db,
        "SELECT count(*) FROM pg_tables WHERE schemaname=current_schema() AND tablename IN (
            'precision_speed_reporting_subjects','precision_speed_private_rounds','precision_speed_private_actions',
            'precision_speed_guest_credentials','precision_speed_claim_tickets','precision_speed_claim_actions',
            'precision_speed_public_results','precision_speed_public_actions')",
    )
    .await;
    assert!(matches!(count, 0 | 8), "成绩表残留或缺失：{count}");
    count == 8
}

async fn seed_old_score(db: &DatabaseConnection) {
    db.execute_unprepared(
        r#"
INSERT INTO precision_speed_reporting_subjects (deployment_id,app_id,subject_kind,subject_id)
    SELECT '00000000-0000-4000-8000-000000000005',app_id,1,user_id FROM precision_speed_community_text_posts;
INSERT INTO precision_speed_private_rounds
    (origin_id,round_id,owner_id,consent_generation,consent_revision,summary_digest,summary,
     method_revision,saved_at_ms,retained_until_ms,replay_until_ms,receipt_until_ms,deployment_id,app_id)
    SELECT id,gen_random_uuid(),id,1,revision,sha256(uuid_send(revision)),
        '{"nodeId":"n","methodId":"m"}','v1',1000,2000,2000,2000,deployment_id,app_id
    FROM precision_speed_reporting_subjects;
INSERT INTO precision_speed_public_results
    (deployment_id,app_id,result_id,generation,publication_id,source_revision,material,completed_at_ms,published_at_ms)
    SELECT deployment_id,app_id,result_id,gen_random_uuid(),gen_random_uuid(),private_revision,
        jsonb_build_object('summary',summary),1000,1000
    FROM precision_speed_private_rounds;
"#,
    )
    .await
    .unwrap();
}

async fn score_state(db: &DatabaseConnection) -> Value {
    scalar(
        db,
        "SELECT jsonb_build_array((SELECT to_jsonb(r) FROM precision_speed_private_rounds r),
            (SELECT to_jsonb(r) FROM precision_speed_public_results r),
            ARRAY(SELECT pg_get_constraintdef(oid) FROM pg_constraint WHERE conrelid IN
                ('precision_speed_private_rounds'::regclass,'precision_speed_public_results'::regclass) ORDER BY conname),
            ARRAY(SELECT indexdef FROM pg_indexes WHERE schemaname=current_schema() AND tablename IN
                ('precision_speed_private_rounds','precision_speed_public_results') ORDER BY indexname))",
    )
    .await
}

#[tokio::test]
async fn standard_cohort_migration_rejects_dirty_old_rows_atomically() {
    Scope::run_with::<Empty, _>(async |scope| {
        let db = scope.db();
        Migrator::up(db, Some(B2.len().try_into().unwrap())).await?;
        seed_b2(db).await;
        let community = b2_rows(db).await;
        Migrator::up(db, Some(3)).await?;
        assert_ledger(
            db,
            &SCORE[..3],
            &[
                &SCORE[3..],
                WEB,
                MEDIA,
                EVIDENCE,
                RESULT_REGISTRATION,
                HEALTH_ATTEMPTS,
                REPORTING_PREFS,
                DROP_REPORTING_PREFS,
                GRANTS,
                POST_ATTACHMENT,
                DEMO_B,
                DOWNLOAD_ORDER,
                DOWNLOAD_SOURCE,
                APPLE_SOURCE,
                DOWNLOAD_SOURCE_KIND,
            ]
            .concat(),
        )
        .await;
        seed_old_score(db).await;
        for (corrupt, repair, code, constraint) in [
            (
                "UPDATE precision_speed_private_rounds SET summary=summary-'methodId'",
                "UPDATE precision_speed_private_rounds SET summary=summary || '{\"methodId\":\"m\"}'",
                "23514", "precision_speed_private_rounds_cohort_shape",
            ),
            (
                "UPDATE precision_speed_public_results SET material=material #- '{summary,nodeId}'",
                "UPDATE precision_speed_public_results SET material=jsonb_set(material,'{summary,nodeId}','\"n\"')",
                "23514", "precision_speed_public_results_cohort_shape",
            ),
            (
                "UPDATE precision_speed_public_results SET material=jsonb_set(material,'{summary,nodeId}','\"other\"')",
                "UPDATE precision_speed_public_results SET material=jsonb_set(material,'{summary,nodeId}','\"n\"')",
                "23503", "precision_speed_public_results_cohort_parent",
            ),
        ] {
            db.execute_unprepared(corrupt).await?;
            let before = score_state(db).await;
            let failure = Migrator::up(db, None).await.unwrap_err();
            let (DbErr::Exec(sea_orm::RuntimeErr::SqlxError(driver))
                | DbErr::Query(sea_orm::RuntimeErr::SqlxError(driver))) = failure
            else {
                panic!("{failure:?}");
            };
            let sea_orm::sqlx::Error::Database(error) = driver.as_ref() else {
                panic!("{driver:?}");
            };
            assert_eq!(error.code().as_deref(), Some(code));
            assert_eq!(error.constraint(), Some(constraint));
            // 迁移逐笔独立提交：排在前面的域名缺失建表已落库，失败的候选口径迁移自身回滚。
            assert_ledger(
                db,
                &SCORE[..4],
                &[
                    &SCORE[4..],
                    WEB,
                    MEDIA,
                    EVIDENCE,
                    RESULT_REGISTRATION,
                    HEALTH_ATTEMPTS,
                    REPORTING_PREFS,
                    DROP_REPORTING_PREFS,
                    GRANTS,
                    POST_ATTACHMENT,
                    DEMO_B,
                    DOWNLOAD_ORDER,
                    DOWNLOAD_SOURCE,
                    APPLE_SOURCE,
                    DOWNLOAD_SOURCE_KIND,
                ]
                .concat(),
            )
            .await;
            assert_eq!(score_state(db).await, before);
            assert_eq!(b2_rows(db).await, community);
            db.execute_unprepared(repair).await?;
        }

        let old_score = score_state(db).await;
        Migrator::up(db, None).await?;
        assert_ledger(db, &full_tail(), &[]).await;
        let mut new_score = score_state(db).await;
        let mut old_score = old_score;
        for index in 0..=1 {
            // 分组迁移新增生成列；退役登记迁移又删除了同意代次列。
            let added = ["sample_node", "sample_method"];
            let dropped = ["consent_generation", "consent_revision"];
            let expected = old_score[index].as_object_mut().unwrap();
            for column in dropped {
                expected.remove(column);
            }
            let row = new_score[index].as_object_mut().unwrap();
            for column in added {
                assert_eq!(
                    row.remove(column),
                    Some(json!(if column == "sample_node" { "n" } else { "m" }))
                );
            }
            // 下行来源是后加的审计列：升级前写下的行没有这个事实，只能为 NULL。
            if index == 0 {
                assert_eq!(row.remove("download_source"), Some(Value::Null));
            }
            // 榜单排序键是 material 上的生成列：值等于材料里的下行速率，旧行材料没有该读数时为 NULL。
            if index == 1 {
                let download = row["material"]["summary"]
                    .get("downloadBps")
                    .cloned()
                    .unwrap_or(Value::Null);
                assert_eq!(row.remove("download_bps"), Some(download));
            }
            assert_eq!(new_score[index], old_score[index]);
        }
        assert_eq!(b2_rows(db).await, community);
        Ok(())
    })
    .await
    .unwrap();
}

/// 断言一条 UPDATE 被指定名字的 CHECK 约束拒绝（23514）。
fn assert_check_violation(err: &DbErr, constraint: &str) {
    let (DbErr::Exec(sea_orm::RuntimeErr::SqlxError(driver))
    | DbErr::Query(sea_orm::RuntimeErr::SqlxError(driver))) = err
    else {
        panic!("{err:?}");
    };
    let sea_orm::sqlx::Error::Database(error) = driver.as_ref() else {
        panic!("{driver:?}");
    };
    assert_eq!(error.code().as_deref(), Some("23514"));
    assert_eq!(error.constraint(), Some(constraint));
}

/// 010000 把 `download_source` 的允许集合放宽到三个取值：放宽之前 `apple` 写不进去，
/// 放宽之后能写，未知取值仍被拒；回退把 apple 读数退回 NULL 而不是伪记成另一个来源。
///
/// 这条回归盯的是数据库约束本身：只改 Rust 枚举而忘改 CHECK，会让部署在保存成绩时才
/// 失败，而那时客户端已经测完了一整轮。T124 的收窄迁移叠在它之上，所以这里停在收窄
/// 之前。
#[tokio::test]
async fn download_source_check_accepts_apple_only_after_the_widening_migration() {
    const CONSTRAINT: &str = "precision_speed_private_rounds_download_source_check";
    let set = |value: &str| {
        format!("UPDATE precision_speed_private_rounds SET download_source='{value}'")
    };
    Scope::run_with::<Empty, _>(async |scope| {
        let db = scope.db();
        // 先把成绩行种在它还带 consent_* 列的那个阶段（同上面脏行用例），再往后推进：
        // 行一路保留，列则按后续迁移的定义增删。
        Migrator::up(db, Some(B2.len().try_into().unwrap())).await?;
        seed_b2(db).await;
        Migrator::up(db, Some(3)).await?;
        seed_old_score(db).await;
        // 停在收窄迁移之前：此时已放宽过一次，三个取值都能写。
        Migrator::up(db, Some((full_tail().len() - 4).try_into().unwrap())).await?;
        for accepted in ["tuna", "node", "apple"] {
            db.execute_unprepared(&set(accepted)).await?;
        }
        // 放宽取值不等于放开校验。
        let unknown = db.execute_unprepared(&set("mirror")).await.unwrap_err();
        assert_check_violation(&unknown, CONSTRAINT);

        // 回退这一步放宽：apple 读数退回 NULL，约束收回 tuna/node。
        db.execute_unprepared(&set("apple")).await?;
        Migrator::down(db, Some(1)).await?;
        db.execute_unprepared(&set("apple")).await.unwrap_err();
        let recorded: Option<String> = scalar(
            db,
            "SELECT download_source FROM precision_speed_private_rounds",
        )
        .await;
        assert_eq!(
            recorded, None,
            "回退后 apple 读数应退回 NULL，而不是被改写成别的来源"
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// T124：下行来源按下载方式命名，旧供应商取值在迁移里归并为 `direct`，约束同时收窄到
/// 两个取值；回退把 `direct` 退回 NULL 并恢复旧取值集合。
///
/// 回退不给 `direct` 猜一个供应商名：回退本身就丢掉「当时用的是哪个地址」这个事实，
/// NULL 表示「没有可信的来源记录」，比伪记一个来源准确。
#[tokio::test]
async fn download_source_kind_migration_renames_supplier_values_and_narrows_the_check() {
    const CONSTRAINT: &str = "precision_speed_private_rounds_download_source_check";
    let set = |value: &str| {
        format!("UPDATE precision_speed_private_rounds SET download_source='{value}'")
    };
    async fn recorded(db: &DatabaseConnection) -> Option<String> {
        scalar(
            db,
            "SELECT download_source FROM precision_speed_private_rounds",
        )
        .await
    }
    Scope::run_with::<Empty, _>(async |scope| {
        let db = scope.db();
        Migrator::up(db, Some(B2.len().try_into().unwrap())).await?;
        seed_b2(db).await;
        Migrator::up(db, Some(3)).await?;
        seed_old_score(db).await;
        // 停在收窄迁移之前：010000 已放宽过一次，两个旧供应商取值都能写进历史行。
        Migrator::up(db, Some((full_tail().len() - 4).try_into().unwrap())).await?;
        for supplier in ["tuna", "apple"] {
            db.execute_unprepared(&set(supplier)).await?;
            Migrator::up(db, Some(1)).await?;
            assert_eq!(
                recorded(db).await.as_deref(),
                Some("direct"),
                "{supplier} 历史行应改写成 direct"
            );
            // 收窄取值不等于放开校验：旧值不再被接受，新值都能写。
            for accepted in ["direct", "node"] {
                db.execute_unprepared(&set(accepted)).await?;
            }
            for rejected in ["tuna", "apple"] {
                let error = db.execute_unprepared(&set(rejected)).await.unwrap_err();
                assert_check_violation(&error, CONSTRAINT);
            }

            db.execute_unprepared(&set("direct")).await?;
            Migrator::down(db, Some(1)).await?;
            assert_eq!(
                recorded(db).await,
                None,
                "回退后 direct 读数应退回 NULL，而不是伪记一个供应商"
            );
            let error = db.execute_unprepared(&set("direct")).await.unwrap_err();
            assert_check_violation(&error, CONSTRAINT);
            for restored in ["tuna", "apple", "node"] {
                db.execute_unprepared(&set(restored)).await?;
            }
        }
        Ok(())
    })
    .await
    .unwrap();
}
