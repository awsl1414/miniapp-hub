//! 干净库验收：事实表迁移必须在标准 Migrator 里登记并真的建表，
//! 候选入口的 503 必须来自「无合格发布」，而不是缺表或查询失败。

#[path = "fixtures/precision_speed/candidates.rs"]
mod candidates;
mod common;
#[allow(
    dead_code,
    reason = "复用未注册的产品内核：验收直接调用快照入口读事实表"
)]
#[path = "../src/miniapps/precision_speed/catalog/publication_gate.rs"]
mod publication_gate;

use axum::{
    body::{Body, to_bytes},
    http::{Request, header},
};
use migration::{Migrator, MigratorTrait};
use miniapp_hub::{log_warn, miniapps, platform, telemetry};
use platform::applications::{AppId, Binding};
use publication_gate::{
    publication_facts::StoreError,
    publication_snapshot::{CertifiedView, EvidenceReader, TrustedSource, ViewScope, current},
};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, Statement, prelude::Uuid,
};
use serde_json::Value;
use tower::ServiceExt;

const CANDIDATES: &str = "/api/v1/apps/candidate-a/precision-speed/speed-tests/candidates";
const NOW_MS: u64 = 1_000;
const FACT_TABLES: [&str; 3] = [
    "precision_speed_domain_missing",
    "precision_speed_fact_batches",
    "precision_speed_fact_heads",
];
/// 2026-12-02 批次（社区媒体四笔 + 发布证据三表）的账本顺序必须与时间戳一致。
const COMMUNITY_MEDIA_MIGRATIONS: [&str; 5] = [
    "m20261202_000100_precision_speed_community_media_reservations",
    "m20261202_000200_precision_speed_community_media_admission",
    "m20261202_000300_precision_speed_community_forum_claim",
    "m20261202_000400_precision_speed_community_image_publication_fact",
    "m20261202_010000_precision_speed_publication_evidence",
];
const COMMUNITY_MEDIA_TABLES: [&str; 6] = [
    "precision_speed_community_image_publication_facts",
    "precision_speed_community_media_admissions",
    "precision_speed_community_media_grant_images",
    "precision_speed_community_media_grants",
    "precision_speed_community_media_private_images",
    "precision_speed_community_media_reservations",
];

/// 事实头为空时快照入口在取出成员前就返回，不应触达证据读取。
struct NoEvidence;

#[async_trait::async_trait]
impl EvidenceReader for NoEvidence {
    async fn read(
        &self,
        _: &DatabaseTransaction,
        _: &ViewScope,
        _: u64,
    ) -> std::result::Result<Option<CertifiedView>, StoreError> {
        panic!("无事实头时不得读取证据")
    }
}

fn strings(db: &DatabaseConnection, sql: &str) -> impl std::future::Future<Output = Vec<String>> {
    let statement = Statement::from_string(DbBackend::Postgres, sql.to_owned());
    let query = db.query_one_raw(statement);
    async move {
        query
            .await
            .unwrap()
            .unwrap()
            .try_get_by_index::<Vec<String>>(0)
            .unwrap()
    }
}

fn count(db: &DatabaseConnection, sql: &str) -> impl std::future::Future<Output = i64> {
    let statement = Statement::from_string(DbBackend::Postgres, sql.to_owned());
    let query = db.query_one_raw(statement);
    async move { query.await.unwrap().unwrap().try_get_by_index(0).unwrap() }
}

#[tokio::test]
async fn clean_migrator_registers_fact_tables_and_reports_no_publication() {
    common::db::Scope::run(async |scope| {
        let db = scope.db();
        let registered = strings(
            db,
            "SELECT ARRAY(SELECT version FROM seaql_migrations WHERE version IN (
                'm20261201_020856_precision_speed_publication_facts',
                'm20261201_025205_precision_speed_domain_missing') ORDER BY ctid)",
        )
        .await;
        assert_eq!(
            registered,
            [
                "m20261201_020856_precision_speed_publication_facts",
                "m20261201_025205_precision_speed_domain_missing",
            ]
        );
        assert!(
            Migrator::get_pending_migrations(db)
                .await
                .unwrap()
                .is_empty()
        );
        let tables = strings(
            db,
            "SELECT ARRAY(SELECT tablename::text FROM pg_tables
                WHERE schemaname = current_schema()
                AND tablename IN ('precision_speed_fact_batches',
                    'precision_speed_fact_heads', 'precision_speed_domain_missing')
                ORDER BY tablename)",
        )
        .await;
        assert_eq!(tables, FACT_TABLES);
        assert_eq!(
            count(db, "SELECT count(*) FROM precision_speed_fact_heads").await,
            0
        );

        // 表存在且无事实头时，快照入口读到的是「没有可发布的当前事实」。
        let app = Binding::new(
            AppId::new(Uuid::from_u128(1)).unwrap(),
            "candidate-a".into(),
            "candidate-a".into(),
        )
        .unwrap();
        let source = TrustedSource {
            catalog: "catalog-fixture".into(),
            domains: "domains-fixture".into(),
            hub_url: "https://hub.example.invalid".into(),
        };
        let publication = current(db, &source, &NoEvidence, &app, None, NOW_MS).await;
        assert!(matches!(publication, Ok(None)));
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn clean_migrator_registers_community_media_tables() {
    common::db::Scope::run(async |scope| {
        let db = scope.db();
        // 000100–000400 是社区媒体四笔，050000 是社区图票，060000 是帖子附件列；010000 是成绩用途登记，
        // 020000 是健康尝试账本，030000／040000 是上报开关的建表与撤表，同样在 20261202 下。
        let registered = strings(
            db,
            "SELECT ARRAY(SELECT version FROM seaql_migrations
                WHERE version LIKE 'm20261202_%' ORDER BY ctid)",
        )
        .await;
        let expected = [
            COMMUNITY_MEDIA_MIGRATIONS.as_slice(),
            &[
                "m20261202_010000_precision_speed_result_registration",
                "m20261202_020000_precision_speed_health_attempts",
                "m20261202_030000_precision_speed_result_reporting_prefs",
                "m20261202_040000_drop_precision_speed_result_reporting_prefs",
                "m20261202_050000_precision_speed_community_image_grants",
                "m20261202_060000_precision_speed_community_post_attachment",
            ],
        ]
        .concat();
        assert_eq!(registered, expected);
        // 用户级上报开关已作废：全新迁移不得留下偏好表，接收与否只由部署配置决定。
        let prefs: bool = db
            .query_one_raw(Statement::from_string(
                DbBackend::Postgres,
                "SELECT to_regclass('precision_speed_result_reporting_prefs') IS NOT NULL",
            ))
            .await
            .unwrap()
            .unwrap()
            .try_get_by_index(0)
            .unwrap();
        assert!(!prefs, "上报偏好表应已被 040000 迁移撤除");
        assert!(
            Migrator::get_pending_migrations(db)
                .await
                .unwrap()
                .is_empty()
        );
        let tables = strings(
            db,
            "SELECT ARRAY(SELECT tablename::text FROM pg_tables
                WHERE schemaname = current_schema()
                AND tablename IN ('precision_speed_community_media_reservations',
                    'precision_speed_community_media_admissions',
                    'precision_speed_community_media_private_images',
                    'precision_speed_community_image_publication_facts',
                    'precision_speed_community_media_grants',
                    'precision_speed_community_media_grant_images')
                ORDER BY tablename)",
        )
        .await;
        assert_eq!(tables, COMMUNITY_MEDIA_TABLES);
        // 000300 只加列不建表，用两处领取列确认它也真的执行了。
        let claim_columns = strings(
            db,
            "SELECT ARRAY(SELECT table_name || '.' || column_name
                FROM information_schema.columns
                WHERE table_schema = current_schema()
                AND (table_name, column_name) IN (
                    ('precision_speed_community_media_admissions', 'forum_group_seal'),
                    ('miniapp_media_review_attempts', 'forum_claim_until_ms'))
                ORDER BY 1)",
        )
        .await;
        assert_eq!(
            claim_columns,
            [
                "miniapp_media_review_attempts.forum_claim_until_ms",
                "precision_speed_community_media_admissions.forum_group_seal",
            ]
        );
        // 健康尝试账本自身不进入候选投影，但表必须真实建立，轮换才能读到。
        let attempt_table = strings(
            db,
            "SELECT ARRAY(SELECT tablename::text FROM pg_tables
                WHERE schemaname = current_schema()
                AND tablename = 'precision_speed_health_attempts')",
        )
        .await;
        assert_eq!(attempt_table, ["precision_speed_health_attempts"]);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn clean_candidates_endpoint_answers_standard_service_unavailable() {
    common::db::Scope::run(async |scope| {
        let (router, wechat) =
            candidates::router(scope.db().clone(), candidates::settings(60)).await?;
        let response = router
            .oneshot(Request::get(CANDIDATES).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), 503);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap();
        assert_eq!(body.as_object().unwrap().len(), 3);
        assert_eq!(body["code"], "service_unavailable");
        assert!(body["message"].as_str().is_some_and(|m| !m.is_empty()));
        assert_eq!(body.get("details"), Some(&Value::Null));
        // 数据库错误会经 503 转发引擎原文；标准信封不得携带任何驱动细节。
        for marker in [
            "PostgreSQL",
            "SQLSTATE",
            "sqlx",
            "does not exist",
            "relation",
        ] {
            assert!(!body.to_string().contains(marker), "{marker}: {body}");
        }
        // 匿名候选不登录，无合格发布时也不得发起小程序登录换取。
        assert_eq!(wechat.exchanges(), 0);
        Ok(())
    })
    .await
    .unwrap();
}
