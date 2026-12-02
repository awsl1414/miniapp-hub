//! 发帖附件 `scoreReport` 的隔离集成测试。
//!
//! 只在 `TEST_DATABASE_URL` 指向的独享回环专库运行；每个用例创建随机 schema，
//! 从完整迁移启动。成绩域只经狭接口给事实，帖子只保存提交时固化的读数快照。

#[path = "common/mod.rs"]
mod common;

#[path = "fixtures/precision_speed/community/text/app.rs"]
mod fixture;
#[path = "fixtures/precision_speed/community/text/review.rs"]
mod review;

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use loco_rs::TestServer;
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement, prelude::Uuid};
use serde_json::{Value, json};

const COMMUNITY: &str = "/api/v1/apps/precision-speed/precision-speed/community";
const RESULTS: &str = "/api/v1/apps/precision-speed/precision-speed";

macro_rules! check {
    ($response:expr, $status:expr) => {{
        let response = $response;
        let status = $status;
        assert_eq!(
            response.status_code().as_u16(),
            status,
            "{}",
            response.text()
        );
        response.json::<Value>()
    }};
}

struct Test {
    db: DatabaseConnection,
    server: TestServer,
    reviewer: Arc<review::Reviewer>,
}

impl Test {
    async fn start(scope: &common::db::Scope) -> Self {
        Self::build(scope, true).await
    }

    /// `results = false` 时部署没有装配成绩域：纯文字提交仍要能用。
    async fn build(scope: &common::db::Scope, results: bool) -> Self {
        let isolated = fixture::Isolation::open(scope).unwrap();
        let clock = Arc::new(AtomicU64::new(fixture::NOW));
        let reviewer = Arc::new(review::Reviewer::default());
        let router = if results {
            isolated.router(clock, reviewer.clone(), true).await
        } else {
            isolated.without_results(clock, reviewer.clone()).await
        }
        .unwrap();
        let server = TestServer::builder()
            .mock_transport()
            .build(router)
            .unwrap();
        Self {
            db: isolated.db,
            server,
            reviewer,
        }
    }

    async fn login(&self, app: &str, code: &str) -> Value {
        let response = self
            .server
            .post(&format!("/api/v1/apps/{app}/sessions"))
            .json(&json!({"code":code}))
            .await;
        assert_eq!(response.status_code().as_u16(), 201, "{}", response.text());
        response.json()
    }

    async fn get(&self, path: &str, status: u16) -> Value {
        let response = self.server.get(path).await;
        check!(&response, status)
    }

    async fn post(
        &self,
        path: &str,
        viewer: &Value,
        key: &str,
        body: &Value,
        status: u16,
    ) -> Value {
        let response = self
            .server
            .post(path)
            .authorization_bearer(token(viewer))
            .add_header("Idempotency-Key", key)
            .add_header("X-Mutation-Started-At-Ms", fixture::NOW.to_string())
            .json(body)
            .await;
        check!(&response, status)
    }

    /// 帖子当前版的附件快照；没有附件时为 `None`。
    async fn stored(&self, post_id: &str) -> Option<(i64, i64, i64)> {
        let row = self
            .db
            .query_one_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "SELECT attachment_download_bps, attachment_upload_bps, attachment_latency_ms
                 FROM precision_speed_community_text_posts WHERE id=$1",
                [Uuid::parse_str(post_id).unwrap().into()],
            ))
            .await
            .unwrap()
            .expect("帖子行存在");
        let readings = (
            row.try_get("", "attachment_download_bps").unwrap(),
            row.try_get("", "attachment_upload_bps").unwrap(),
            row.try_get("", "attachment_latency_ms").unwrap(),
        );
        match readings {
            (Some(download), Some(upload), Some(latency)) => Some((download, upload, latency)),
            (None, None, None) => None,
            partial => panic!("附件三列必须同生同灭，实际 {partial:?}"),
        }
    }

    async fn count(&self, sql: &str) -> i64 {
        let row = self
            .db
            .query_one_raw(Statement::from_string(DbBackend::Postgres, sql))
            .await
            .unwrap()
            .unwrap();
        row.try_get("", "n").unwrap()
    }
}

fn token(viewer: &Value) -> &str {
    viewer["token"].as_str().unwrap()
}

fn user_id(viewer: &Value) -> Uuid {
    viewer["user"]["id"].as_str().unwrap().parse().unwrap()
}

/// 夹具应用 `precision-speed` 的 id 来自 `app_settings` 的枚举位置。
fn app_id() -> Uuid {
    Uuid::from_u128(1)
}

fn deployment() -> Uuid {
    fixture::DEPLOYMENT.parse().unwrap()
}

async fn current_ms(db: &DatabaseConnection) -> i64 {
    let row = db
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS now",
        ))
        .await
        .unwrap()
        .unwrap();
    row.try_get("", "now").unwrap()
}

/// 一条私存成绩的合成事实；`readings` 的顺序是下载、上传、时延。
struct Round {
    app: Uuid,
    user: Uuid,
    result: Uuid,
    revision: Uuid,
    readings: [u64; 3],
    deleted_at_ms: Option<i64>,
    retained_until_ms: Option<i64>,
}

impl Round {
    fn new(app: Uuid, user: Uuid) -> Self {
        Self {
            app,
            user,
            result: Uuid::new_v4(),
            revision: Uuid::new_v4(),
            readings: [100_000_000, 20_000_000, 20],
            deleted_at_ms: None,
            retained_until_ms: None,
        }
    }

    fn readings(mut self, readings: [u64; 3]) -> Self {
        self.readings = readings;
        self
    }

    fn deleted(mut self, at_ms: i64) -> Self {
        self.deleted_at_ms = Some(at_ms);
        self
    }

    fn retained_until(mut self, at_ms: i64) -> Self {
        self.retained_until_ms = Some(at_ms);
        self
    }

    fn reference(&self) -> Value {
        json!({
            "resultId": self.result.to_string(),
            "expectedRevision": self.revision.to_string(),
        })
    }

    /// 只读结果域的原始事实，模拟撤榜、删除与到期这些不经过社区的变化。
    async fn mutate(&self, db: &DatabaseConnection, sql: &str) {
        db.execute_unprepared(&sql.replace("__RESULT__", &self.result.to_string()))
            .await
            .unwrap();
    }

    async fn insert(&self, db: &DatabaseConnection) {
        let now = current_ms(db).await;
        let saved = now - 60_000;
        let retained = self.retained_until_ms.unwrap_or(now + 86_400_000);
        let [download_bps, upload_bps, latency_ms] = self.readings;
        let summary = json!({
            "nodeId": "fixture-site-a",
            "methodId": "fixture-method-a",
            "completedAtMs": saved - 1_000,
            "downloadBps": download_bps,
            "uploadBps": upload_bps,
            "latencyMs": latency_ms,
        });
        let deleted = self
            .deleted_at_ms
            .map(|at| at.to_string())
            .unwrap_or_else(|| "NULL".into());
        // 删除态按库上的不变量清空摘要与比较键：删除/到期都必须不再给事实。
        let (summary, method, comparison) = if self.deleted_at_ms.is_some() {
            ("NULL".to_owned(), "NULL".to_owned(), "NULL".to_owned())
        } else {
            (
                format!("'{}'", summary),
                "'fixture-method-rev-1'".to_owned(),
                "gen_random_uuid()".to_owned(),
            )
        };
        db.execute_unprepared(&format!(
            "WITH subject AS (
                INSERT INTO precision_speed_reporting_subjects
                    (deployment_id, app_id, subject_kind, subject_id)
                VALUES ('{deployment}', '{app}', 2, '{user}')
                ON CONFLICT (deployment_id, app_id, subject_kind, subject_id) DO UPDATE
                    SET subject_id = EXCLUDED.subject_id
                RETURNING id
             ) INSERT INTO precision_speed_private_rounds
                (deployment_id, app_id, origin_id, owner_id, round_id, result_id,
                 private_revision, summary_digest, summary, method_revision,
                 comparison_key, saved_at_ms, retained_until_ms, replay_until_ms,
                 receipt_until_ms, deleted_at_ms)
             SELECT '{deployment}', '{app}', id, id, gen_random_uuid(), '{result}',
                 '{revision}', decode(repeat('00',32), 'hex'), {summary}, {method},
                 {comparison}, {saved}, {retained}, {retained}, {retained}, {deleted}
             FROM subject",
            deployment = deployment(),
            app = self.app,
            user = self.user,
            result = self.result,
            revision = self.revision,
            saved = saved,
            retained = retained,
        ))
        .await
        .unwrap();
    }
}

fn draft(id: &str, attachment: Option<Value>) -> Value {
    let mut body = json!({
        "draftId": id, "category": "networkExperience", "title": "标题", "body": "正文"
    });
    if let Some(attachment) = attachment {
        body["scoreReport"] = attachment;
    }
    body
}

fn assert_attachment_rejected(response: &Value) {
    assert_eq!(response["code"], "invalid_input", "{response}");
    assert_eq!(
        response["details"],
        json!({"issues":[{"field":"scoreReport","reason":"invalid"}]}),
        "跨应用、非本人、已删除与已过期都不能暴露存在性"
    );
}

/// G34/D.3：本人私存可作附件；公开投影只给读数，不含成绩身份与节点。
#[tokio::test]
async fn self_owned_private_result_becomes_public_attachment_snapshot() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let round = Round::new(app_id(), user_id(&a)).readings([100_000_000, 20_000_000, 20]);
        round.insert(&t.db).await;

        let posts = format!("{COMMUNITY}/posts");
        let created = t
            .post(&posts, &a, "attach", &draft("attach", Some(round.reference())), 201)
            .await;
        let post = format!("{}/{}", posts, created["postId"].as_str().unwrap());

        let detail = t.get(&post, 200).await;
        assert_eq!(
            detail["attachment"],
            json!({"source":"userShare","downloadBps":100_000_000,"uploadBps":20_000_000,"latencyMs":20}),
            "公开投影只有快照读数"
        );
        let serialized = detail.to_string();
        for forbidden in [
            round.result.to_string(),
            round.revision.to_string(),
            "fixture-site-a".to_owned(),
            "fixture-method-a".to_owned(),
        ] {
            assert!(
                !serialized.contains(&forbidden),
                "公开投影泄露了 {forbidden}: {serialized}"
            );
        }
        for absent in ["nodeLabel", "nodeId", "resultId", "roundId", "methodId"] {
            assert!(detail.get(absent).is_none(), "{absent} 不得出现在公开投影");
        }

        // 列表与详情同源：同一份快照。
        let feed = t.get(&format!("{posts}?limit=20"), 200).await;
        let item = feed["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["postId"] == created["postId"])
            .expect("列表包含该帖");
        assert_eq!(item["attachment"], detail["attachment"]);

        // 没有附件的帖子不给该字段。
        let plain = t.post(&posts, &a, "plain", &draft("plain", None), 201).await;
        let plain = t
            .get(&format!("{}/{}", posts, plain["postId"].as_str().unwrap()), 200)
            .await;
        assert!(plain.get("attachment").is_none(), "{plain}");
        Ok(())
    })
    .await
    .unwrap();
}

/// D.2：跨应用、非本人、已删除与已过期都不给事实，且不暴露存在性。
#[tokio::test]
async fn attachment_rejects_foreign_app_other_user_deleted_and_expired() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let b = t.login("precision-speed", "text-login-b").await;
        let now = current_ms(&t.db).await;

        let cases = [
            Round::new(Uuid::from_u128(2), user_id(&a)),
            Round::new(app_id(), user_id(&b)),
            Round::new(app_id(), user_id(&a)).deleted(now - 30_000),
            Round::new(app_id(), user_id(&a)).retained_until(now - 1_000),
        ];
        for round in &cases {
            round.insert(&t.db).await;
        }

        let posts = format!("{COMMUNITY}/posts");
        for (index, round) in cases.iter().enumerate() {
            let response = t
                .post(
                    &posts,
                    &a,
                    &format!("reject-{index}"),
                    &draft("reject", Some(round.reference())),
                    422,
                )
                .await;
            assert_attachment_rejected(&response);
        }
        // 拒绝后不留任何帖子版本：不静默丢字段，也不落空快照。
        assert_eq!(
            t.count("SELECT count(*) AS n FROM precision_speed_community_text_posts")
                .await,
            0
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// D.2：版本不符只对有权本人回 `409` + `revision_conflict`。
#[tokio::test]
async fn attachment_revision_mismatch_is_conflict_with_kind() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let round = Round::new(app_id(), user_id(&a));
        round.insert(&t.db).await;

        let stale = json!({
            "resultId": round.result.to_string(),
            "expectedRevision": Uuid::new_v4().to_string(),
        });
        let posts = format!("{COMMUNITY}/posts");
        let response = t
            .post(&posts, &a, "stale", &draft("stale", Some(stale)), 409)
            .await;
        assert_eq!(response["code"], "conflict");
        assert_eq!(response["details"], json!({"kind":"revision_conflict"}));

        // 同一引用带正确版本才受理。
        t.post(
            &posts,
            &a,
            "fresh",
            &draft("fresh", Some(round.reference())),
            201,
        )
        .await;
        Ok(())
    })
    .await
    .unwrap();
}

/// D.1：修订省略继承、`null` 清空、对象替换。
#[tokio::test]
async fn revision_inherits_clears_and_replaces_the_attachment() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let first = Round::new(app_id(), user_id(&a)).readings([100_000_000, 20_000_000, 20]);
        let second = Round::new(app_id(), user_id(&a)).readings([40_000_000, 8_000_000, 31]);
        first.insert(&t.db).await;
        second.insert(&t.db).await;

        let posts = format!("{COMMUNITY}/posts");
        let created = t
            .post(
                &posts,
                &a,
                "rev",
                // 正文触发「审核不可用」，修订才能落在该版本上。
                &{
                    let mut body = draft("rev", Some(first.reference()));
                    body["body"] = json!("不可用样本");
                    body
                },
                503,
            )
            .await;
        assert_eq!(created["details"]["kind"], "review_unavailable");
        let draft_status = t
            .server
            .get(&format!("{COMMUNITY}/me/drafts/rev/submission"))
            .authorization_bearer(token(&a))
            .await;
        let status = check!(&draft_status, 200);
        assert_eq!(status["post"]["state"], "reviewUnavailable");
        let post_id = status["post"]["postId"].as_str().unwrap().to_owned();
        let submissions = format!("{posts}/{post_id}/submissions");
        let expected = Some((100_000_000, 20_000_000, 20));
        assert_eq!(t.stored(&post_id).await, expected, "首次提交就固化快照");

        // 1) 省略 `scoreReport`：继承当前版附件。
        let inherited = t
            .post(
                &submissions,
                &a,
                "inherit",
                &json!({"mode":"revise","expectedRevision":1,"title":"新标题"}),
                503,
            )
            .await;
        assert_eq!(inherited["details"]["kind"], "review_unavailable");
        assert_eq!(t.stored(&post_id).await, expected, "省略表示继承");

        // 2) 显式 `null`：清空本版附件。
        t.post(
            &submissions,
            &a,
            "clear",
            &json!({"mode":"revise","expectedRevision":2,"scoreReport":null}),
            503,
        )
        .await;
        assert_eq!(t.stored(&post_id).await, None, "null 表示清空");

        // 3) 对象：替换成另一条成绩。
        t.post(
            &submissions,
            &a,
            "replace",
            &json!({"mode":"revise","expectedRevision":3,"scoreReport":second.reference()}),
            503,
        )
        .await;
        assert_eq!(
            t.stored(&post_id).await,
            Some((40_000_000, 8_000_000, 31)),
            "对象表示替换"
        );

        // 让正文过审后公开：公开投影带的是最后一次替换的快照。
        t.reviewer.allow_retry.store(true, Ordering::Release);
        t.post(
            &submissions,
            &a,
            "publish",
            &json!({"mode":"retryUnchanged","expectedRevision":4}),
            201,
        )
        .await;
        let detail = t.get(&format!("{posts}/{post_id}"), 200).await;
        assert_eq!(
            detail["attachment"],
            json!({"source":"userShare","downloadBps":40_000_000,"uploadBps":8_000_000,"latencyMs":31})
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// D.3：快照固化后，成绩删除、到期与撤榜都不回写帖子。
///
/// 帖子行只存读数，不存成绩标识，也不引用成绩表；因此成绩域的任何状态变化
/// （删除、到期、撤榜）都只能影响「能不能拿来当新附件」，改不动已公开的快照。
#[tokio::test]
async fn attachment_snapshot_survives_result_deletion_expiry_and_withdrawal() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let posts = format!("{COMMUNITY}/posts");
        let snapshot = json!({
            "source":"userShare","downloadBps":100_000_000,"uploadBps":20_000_000,"latencyMs":20
        });

        // 成绩 A：先软删除，再整行删除。
        let a_round = Round::new(app_id(), user_id(&a)).readings([100_000_000, 20_000_000, 20]);
        a_round.insert(&t.db).await;
        let created = t
            .post(
                &posts,
                &a,
                "fixed",
                &draft("fixed", Some(a_round.reference())),
                201,
            )
            .await;
        let a_post = format!("{}/{}", posts, created["postId"].as_str().unwrap());
        assert_eq!(t.get(&a_post, 200).await["attachment"], snapshot);

        // 成绩 B：先附件成功，随后保留期到期。
        let b_round = Round::new(app_id(), user_id(&a)).readings([100_000_000, 20_000_000, 20]);
        b_round.insert(&t.db).await;
        let created = t
            .post(
                &posts,
                &a,
                "expiring",
                &draft("expiring", Some(b_round.reference())),
                201,
            )
            .await;
        let b_post = format!("{}/{}", posts, created["postId"].as_str().unwrap());

        let mutations = [
            (
                "删除成绩",
                &a_round,
                &a_post,
                "UPDATE precision_speed_private_rounds
                   SET deleted_at_ms = saved_at_ms + 2, summary = NULL,
                       method_revision = NULL, comparison_key = NULL
                 WHERE result_id = '__RESULT__'",
            ),
            (
                "撤榜后删除",
                &a_round,
                &a_post,
                "DELETE FROM precision_speed_private_rounds WHERE result_id = '__RESULT__'",
            ),
            (
                "私存到期",
                &b_round,
                &b_post,
                "UPDATE precision_speed_private_rounds
                   SET retained_until_ms = saved_at_ms + 1
                 WHERE result_id = '__RESULT__'",
            ),
        ];
        for (index, (mutation, round, post, sql)) in mutations.into_iter().enumerate() {
            round.mutate(&t.db, sql).await;
            assert_eq!(
                t.get(post, 200).await["attachment"],
                snapshot,
                "{mutation} 不得回写帖子快照"
            );
            // 帖子仍可读，且不允许再用这条成绩做新附件。
            let retry = t
                .post(
                    &posts,
                    &a,
                    &format!("after-{index}"),
                    &draft("after", Some(round.reference())),
                    422,
                )
                .await;
            assert_attachment_rejected(&retry);
        }
        Ok(())
    })
    .await
    .unwrap();
}

/// D.2：部署未装配成绩域时，纯文字提交照旧可用，带附件如实报服务不可用。
#[tokio::test]
async fn attachment_needs_the_results_domain_but_text_posts_do_not() {
    common::db::Scope::run(async |scope| {
        let t = Test::build(scope, false).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let posts = format!("{COMMUNITY}/posts");

        t.post(&posts, &a, "text-only", &draft("text-only", None), 201)
            .await;
        let reference = Round::new(app_id(), user_id(&a));
        let response = t
            .post(
                &posts,
                &a,
                "with-attachment",
                &draft("with-attachment", Some(reference.reference())),
                503,
            )
            .await;
        assert_eq!(
            response["code"], "service_unavailable",
            "部署缺口不能冒充用户填写错误"
        );
        // 只有纯文字那一条落库。
        assert_eq!(
            t.count("SELECT count(*) AS n FROM precision_speed_community_text_posts")
                .await,
            1
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// D.3：附件不进入榜单或比较池，榜单与比较只认自己的公开发布。
#[tokio::test]
async fn attachment_never_enters_leaderboard_or_comparison() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let round = Round::new(app_id(), user_id(&a)).readings([100_000_000, 20_000_000, 20]);
        round.insert(&t.db).await;

        let posts = format!("{COMMUNITY}/posts");
        let created = t
            .post(
                &posts,
                &a,
                "board",
                &draft("board", Some(round.reference())),
                201,
            )
            .await;
        let post = format!("{}/{}", posts, created["postId"].as_str().unwrap());
        assert!(t.get(&post, 200).await["attachment"].is_object());

        let completed_at_ms = current_ms(&t.db).await - 1_000;
        let leaderboard = t.get(&format!("{RESULTS}/leaderboard?limit=20"), 200).await;
        assert_eq!(leaderboard["items"], json!([]), "附件不进榜单");
        let comparison = t
            .post(
                &format!("{RESULTS}/leaderboard/comparisons"),
                &a,
                "compare",
                &json!({"summary":{
                    "nodeId":"fixture-site-a","methodId":"fixture-method-a",
                    "completedAtMs":completed_at_ms,
                    "downloadBps":100_000_000,"uploadBps":20_000_000,"latencyMs":20
                }}),
                200,
            )
            .await;
        assert_eq!(comparison["sampleCount"], 0, "附件不进比较池");
        Ok(())
    })
    .await
    .unwrap();
}
