mod common;

#[path = "common/lock_order.rs"]
mod lock_order;

#[path = "fixtures/precision_speed/community/text/app.rs"]
mod fixture;
#[path = "fixtures/precision_speed/community/text/review.rs"]
mod review;

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use loco_rs::TestServer;
use sea_orm::{ConnectionTrait, DbBackend, Statement, TransactionTrait};
use serde_json::{Value, json};

const ROOT: &str = "/api/v1/apps/precision-speed/precision-speed/community";
const OTHER: &str = "/api/v1/apps/text-other/precision-speed/community";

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
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert!(!response.headers()["x-request-id"].is_empty());
        assert_eq!(
            response
                .headers()
                .get("www-authenticate")
                .map(|value| value.to_str().unwrap()),
            (status == 401).then_some("Bearer")
        );
        response.json::<Value>()
    }};
}

struct Test {
    isolated: fixture::Isolation,
    server: TestServer,
    clock: Arc<AtomicU64>,
}

impl Test {
    async fn start(scope: &common::db::Scope) -> Self {
        let isolated = fixture::Isolation::open(scope).unwrap();
        let clock = Arc::new(AtomicU64::new(fixture::NOW));
        let reviewer = Arc::new(review::Reviewer::default());
        let router = isolated
            .router(clock.clone(), reviewer.clone(), true)
            .await
            .unwrap();
        let server = TestServer::builder()
            .mock_transport()
            .build(router)
            .unwrap();
        Self {
            isolated,
            server,
            clock,
        }
    }

    async fn login(&self, app: &str, code: &str) -> Value {
        let response = self
            .server
            .post(&format!("/api/v1/apps/{app}/platform/auth/sessions"))
            .json(&json!({"code":code}))
            .await;
        assert_eq!(response.status_code().as_u16(), 201);
        let body: Value = response.json();
        assert_eq!(body.as_object().unwrap().len(), 4);
        assert_eq!(body["user"].as_object().unwrap().len(), 1);
        body
    }

    async fn read(&self, path: &str, viewer: Option<&Value>, status: u16) -> Value {
        let request = self.server.get(path);
        let response = match viewer {
            Some(viewer) => request.authorization_bearer(token(viewer)).await,
            None => request.await,
        };
        check!(&response, status)
    }

    async fn write(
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
            .add_header("Idempotency-Key", common::action::action_key(key))
            .add_header("X-Mutation-Started-At-Ms", fixture::NOW.to_string())
            .json(body)
            .await;
        check!(&response, status)
    }

    /// 社区帖子删除：无正文，版本前置条件走 `X-Expected-Revision`。
    async fn remove_post(
        &self,
        path: &str,
        viewer: &Value,
        key: &str,
        revision: i64,
        status: u16,
    ) -> Value {
        let response = self
            .server
            .delete(path)
            .authorization_bearer(token(viewer))
            .add_header("Idempotency-Key", common::action::action_key(key))
            .add_header("X-Expected-Revision", revision.to_string())
            .await;
        check!(&response, status)
    }

    async fn remove(&self, path: &str, viewer: &Value, key: &str, status: u16) -> Value {
        let response = self
            .server
            .delete(path)
            .authorization_bearer(token(viewer))
            .add_header("Idempotency-Key", common::action::action_key(key))
            .add_header("X-Mutation-Started-At-Ms", fixture::NOW.to_string())
            .await;
        check!(&response, status)
    }
}

fn token(viewer: &Value) -> &str {
    viewer["token"].as_str().unwrap()
}

fn draft(id: &str, title: &str, body: &str) -> Value {
    json!({ "draftId": id, "category": "networkExperience", "title": title, "body": body })
}

const REPORTS: &str = "/api/v1/apps/precision-speed/precision-speed/community/reports";
const OTHER_REPORTS: &str = "/api/v1/apps/text-other/precision-speed/community/reports";
const RETIRED_CASES: &str = "/api/v1/apps/precision-speed/test-community-cases";

async fn reply_state(t: &Test, id: &Value) -> String {
    let id = id
        .as_str()
        .unwrap()
        .parse::<sea_orm::prelude::Uuid>()
        .unwrap();
    t.isolated
        .db
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT state FROM precision_speed_community_text_replies WHERE id = $1",
            [id.into()],
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "state")
        .unwrap()
}

fn report_target(kind: &str, target: &Value) -> Value {
    json!({"targetType":kind,"targetId":target,"reason":"spam"})
}

async fn sql(t: &Test, sql: &str) {
    t.isolated.db.execute_unprepared(sql).await.unwrap();
}

async fn role(t: &Test, app: u128, who: &Value) {
    let user = who["user"]["id"].as_str().unwrap();
    sql(
        t,
        &format!(
            "INSERT INTO precision_speed_community_moderation_maintainers VALUES ('{}','{user}')",
            sea_orm::prelude::Uuid::from_u128(app)
        ),
    )
    .await;
}

async fn count(t: &Test, table: &str) -> i64 {
    let sql = format!("SELECT count(*) AS total FROM precision_speed_community_moderation_{table}");
    t.isolated
        .db
        .query_one_raw(sea_orm::Statement::from_string(
            sea_orm::DbBackend::Postgres,
            sql,
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "total")
        .unwrap()
}

#[tokio::test]
async fn report_replay_role_revocation_and_scoped_cursors() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
    let a = t.login("precision-speed", "text-login-a").await;
    let b = t.login("precision-speed", "text-login-b").await;
    let other = t.login("text-other", "text-login-other").await;
    let context = format!("{ROOT}/me/context");
    let posts = format!("{ROOT}/posts");
    let report = REPORTS.to_owned();
    let post = t
        .write(
            &posts,
            &a,
            "a-post",
            &draft("a-post", "合成主题", "合成正文"),
            201,
        )
        .await;
    let id = &post["postId"];
    let payload = report_target("post", id);
    t.write(&report, &a, "self", &payload, 403).await;
    let missing = report_target("post", &json!(sea_orm::prelude::Uuid::new_v4()));
    t.write(&report, &b, "missing", &missing, 404).await;
    t.write(
        OTHER_REPORTS,
        &other,
        "cross-app",
        &payload,
        404,
    )
    .await;
    let first = t.write(&report, &b, "first", &payload, 201).await;
    assert_eq!(first["result"], "submitted");
    assert_eq!(t.write(&report, &b, "first", &payload, 200).await, first);
    let duplicate = t.write(&report, &b, "duplicate", &payload, 200).await;
    assert_eq!(
        duplicate,
        json!({"result":"duplicate","reportId":first["reportId"]})
    );
    let post2 = t
        .write(
            &posts,
            &b,
            "b-post",
            &draft("b-post", "另一个合成主题", "另一个合成正文"),
            201,
        )
        .await;
    t.write(
        &report,
        &a,
        "second",
        &report_target("post", &post2["postId"]),
        201,
    )
    .await;
    t.read(REPORTS, None, 401).await;
    t.read(REPORTS, Some(&b), 403).await;
    t.read(&context, None, 401).await;
    assert_eq!(t.read(&context, Some(&a), 200).await["canModerate"], false);
    assert_eq!(t.read(&context, Some(&b), 200).await["canModerate"], false);
    role(&t, 1, &a).await;
    role(&t, 2, &other).await;
    assert_eq!(t.read(&context, Some(&a), 200).await["canModerate"], true);
    assert_eq!(t.read(&context, Some(&b), 200).await["canModerate"], false);
    t.read(&context, Some(&other), 401).await;
    let list = t
        .read(&format!("{REPORTS}?state=pending&limit=1"), Some(&a), 200)
        .await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    let cursor = list["nextCursor"].as_str().unwrap();
    t.clock.fetch_add(1_800_000, Ordering::Release);
    t.read(
        &format!("{REPORTS}?state=pending&limit=1&cursor={cursor}"),
        Some(&a),
        422,
    )
    .await;
    t.clock.store(fixture::NOW, Ordering::Release);
    let tail = t
        .read(
            &format!("{REPORTS}?state=pending&limit=1&cursor={cursor}"),
            Some(&a),
            200,
        )
        .await;
    assert_ne!(tail["items"], list["items"]);
    assert_eq!(tail["asOfMs"], list["asOfMs"]);
    t.read(
        &format!("{REPORTS}?state=processed&cursor={cursor}"),
        Some(&a),
        422,
    )
    .await;
    t.read(&format!("{posts}?cursor={cursor}"), Some(&a), 422)
        .await;
    // 游标不签名也不绑定应用：换应用重放只是把位置套到另一个应用的列表上，
    // 返回的是那个应用自己的举报行，不会泄露 precision-speed 的数据。
    let foreign = t
        .read(
            &format!("{OTHER_REPORTS}?state=pending&limit=1&cursor={cursor}"),
            Some(&other),
            200,
        )
        .await;
    assert!(foreign["items"].as_array().unwrap().is_empty());
    assert!(
        foreign["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["reportId"] != first["reportId"])
    );
    let detail = format!("{REPORTS}/{}", first["reportId"].as_str().unwrap());
    t.read(&detail.replace(REPORTS, OTHER_REPORTS), Some(&other), 404)
        .await;
    t.read(&detail, Some(&b), 403).await;
    let evidence = t.read(&detail, Some(&a), 200).await;
    assert_eq!(evidence["body"], "合成正文");
    assert!(evidence.get("imageIds").is_none());
    for field in [
        "userId",
        "reporterId",
        "appId",
        "caseId",
        "openId",
        "objectKey",
    ] {
        assert!(evidence.get(field).is_none());
    }
    let resolution = format!("{detail}/resolution");
    t.write(
        &resolution,
        &a,
        "stale",
        &json!({"expectedTargetRevision":2}),
        409,
    )
    .await;
    sql(&t, "DELETE FROM precision_speed_community_moderation_maintainers WHERE app_id = '00000000-0000-0000-0000-000000000001'").await;
    assert_eq!(t.read(&context, Some(&a), 200).await["canModerate"], false);
    t.read(&detail, Some(&a), 403).await;
    t.write(
        &resolution,
        &a,
        "revoked",
        &json!({"expectedTargetRevision":1}),
        403,
    )
    .await;
    assert_eq!(count(&t, "actions").await, 0);
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn takedown_is_atomic_and_reply_evidence_survives_parent() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
    let a = t.login("precision-speed", "text-login-a").await;
    let b = t.login("precision-speed", "text-login-b").await;
    role(&t, 1, &a).await;
    let post = t
        .write(
            &format!("{ROOT}/posts"),
            &a,
            "post",
            &draft("post", "父帖", "父帖证据"),
            201,
        )
        .await;
    let post_id = post["postId"].as_str().unwrap();
    let post_url = format!("{ROOT}/posts/{post_id}");
    let replies = format!("{post_url}/replies");
    let reply = t
        .write(&replies, &b, "reply", &json!({"body":"独立回复证据"}), 201)
        .await;
    let reply_id = &reply["reply"]["replyId"];
    let report = REPORTS.to_owned();
    let pr = t
        .write(
            &report,
            &b,
            "post-report",
            &report_target("post", &post["postId"]),
            201,
        )
        .await;
    let rr = t
        .write(
            &report,
            &a,
            "reply-report",
            &report_target("reply", reply_id),
            201,
        )
        .await;
    let post_case = format!("{REPORTS}/{}", pr["reportId"].as_str().unwrap());
    let reply_case = format!("{REPORTS}/{}", rr["reportId"].as_str().unwrap());
    let resolve_post = format!("{post_case}/resolution");
    let expected = json!({"expectedTargetRevision":1});
    sql(
        &t,
        &format!(
            "ALTER TABLE precision_speed_community_text_receipts ADD CONSTRAINT fail_moderation_receipt CHECK (action_key NOT IN ('{}', '{}'))",
            common::action::action_key("fail-moderation"),
            common::action::action_key("fail-author")
        ),
    )
    .await;
    let removed = post_url.clone();
    t.remove_post(&removed, &a, "fail-author", 1, 503).await;
    assert_eq!(t.read(&post_url, None, 200).await["replyCount"], 1);
    assert_eq!(t.read(&post_case, Some(&a), 200).await["state"], "pending");
    assert_eq!(count(&t, "actions").await, 0);
    t.write(&resolve_post, &a, "fail-moderation", &expected, 503)
        .await;
    assert_eq!(t.read(&post_url, None, 200).await["replyCount"], 1);
    assert_eq!(t.read(&post_case, Some(&a), 200).await["state"], "pending");
    assert_eq!(count(&t, "actions").await, 0);
    let resolved = t
        .write(&resolve_post, &a, "resolve-post", &expected, 200)
        .await;
    assert_eq!(resolved["outcome"], "takenDown");
    assert_eq!(
        t.write(&resolve_post, &a, "resolve-post", &expected, 200)
            .await,
        resolved
    );
    t.read(&post_url, None, 404).await;
    t.read(&replies, None, 404).await;
    t.write(
        &report,
        &a,
        "hidden-post",
        &report_target("post", &post["postId"]),
        404,
    )
    .await;
    t.write(
        &report,
        &b,
        "hidden-reply",
        &report_target("reply", reply_id),
        404,
    )
    .await;
    let owner_url = format!("{ROOT}/me/posts/{post_id}");
    let owner = t.read(&owner_url, Some(&a), 200).await;
    assert_eq!(owner["state"], "takenDown");
    assert_eq!(owner["revision"], 2);
    assert!(owner.get("body").is_none());
    let post_evidence = t.read(&post_case, Some(&a), 200).await;
    let delete = post_url.clone();
    let other = t.login("text-other", "text-login-other").await;
    role(&t, 2, &other).await;
    t.remove_post(&delete.replace(ROOT, OTHER), &other, "foreign-target", 2, 404).await;
    t.remove_post(&delete, &other, "foreign-token", 2, 401).await;
    t.remove_post(&delete, &b, "not-owner", 2, 404).await;
    t.remove_post(&removed, &a, "old-revision", 1, 409).await;
    t.remove_post(&format!("{delete}?unpublishedOnly=true"), &a, "limited", 2, 409).await;
    t.remove_post(&delete, &a, "fail-author", 2, 503).await;
    assert_eq!(t.read(&owner_url, Some(&a), 200).await, owner);
    assert_eq!(count(&t, "actions").await, 1);
    t.clock.fetch_add(1, Ordering::Release);
    for _ in 0..2 {
        assert_eq!(
            t.remove_post(&delete, &a, "author-delete", 2, 200).await,
            json!({"removed":true})
        );
    }
    // 同键换前置版本是异摘要：`409 conflict` + `idempotency_conflict`。
    t.remove_post(&removed, &a, "author-delete", 1, 409).await;
    t.read(&owner_url, Some(&a), 404).await;
    t.read(&post_url, None, 404).await;
    t.read(&replies, None, 404).await;
    assert_eq!(t.read(&format!("{ROOT}/posts"), None, 200).await["items"], json!([]));
    assert_eq!(t.read(&format!("{ROOT}/me/posts"), Some(&a), 200).await["items"], json!([]));
    assert_eq!(t.read(&format!("{ROOT}/me/drafts/post/submission"), Some(&a), 200).await, json!({"post":null}));
    assert_eq!(t.read(&post_case, Some(&a), 200).await, post_evidence);
    assert_eq!(post_evidence["targetRevision"], 1);
    assert_eq!(post_evidence["body"], "父帖证据");
    t.read(&post_case, Some(&b), 403).await;
    t.read(&post_case.replace(REPORTS, OTHER_REPORTS), Some(&other), 404).await;
    for key in ["resolve-post", "resolve-after-delete"] {
        assert_eq!(t.write(&resolve_post, &a, key, &expected, 200).await, resolved);
    }
    assert_eq!(count(&t, "actions").await, 1);
    let evidence = t.read(&reply_case, Some(&a), 200).await;
    assert_eq!(evidence["body"], "独立回复证据");
    assert!(evidence.get("postId").is_none());
    let resolve_reply = format!("{reply_case}/resolution");
    assert_eq!(
        t.write(&resolve_reply, &a, "resolve-reply", &expected, 200)
            .await["outcome"],
        "takenDown"
    );
    let remove_reply = format!("{ROOT}/replies/{}", reply_id.as_str().unwrap());
    assert_eq!(t.remove(&remove_reply, &b, "delete-child", 200).await, json!({"removed":true}));
    assert_eq!(reply_state(&t, reply_id).await, "deleted");
    let closed_reply = t.read(&reply_case, Some(&a), 200).await;
    assert_eq!(closed_reply["outcome"], "takenDown");
    assert_eq!(closed_reply["body"], "独立回复证据");
    assert!(closed_reply.get("imageIds").is_none());
    for field in ["postId", "title", "category"] {
        assert!(closed_reply.get(field).is_none());
    }
    assert_eq!(count(&t, "actions").await, 2);
    sql(&t, "DELETE FROM precision_speed_community_moderation_maintainers WHERE app_id = '00000000-0000-0000-0000-000000000001'").await;
    t.read(&post_case, Some(&a), 403).await;
    t.write(&resolve_post, &a, "resolve-post", &expected, 403).await;
    role(&t, 1, &a).await;
    sql(
        &t,
        &format!(
            r#"UPDATE precision_speed_community_text_receipts
        SET result = '"ReplyRejected"'::jsonb
        WHERE action_key IN ('{}', '{}')"#,
            common::action::action_key("author-delete"),
            common::action::action_key("resolve-post")
        ),
    )
    .await;
    t.remove_post(&delete, &a, "author-delete", 2, 503).await;
    t.write(&resolve_post, &a, "resolve-post", &expected, 503).await;
    assert_eq!(t.read(&post_case, Some(&a), 200).await, post_evidence);
    assert_eq!(count(&t, "actions").await, 2);
    sql(
        &t,
        "UPDATE precision_speed_community_moderation_cases SET purge_at_ms = 1800000000001",
    )
    .await;
    t.read(&reply_case, Some(&a), 404).await;
    t.read(&post_case, Some(&a), 404).await;
    assert_eq!(
        t.read(&format!("{REPORTS}?state=processed"), Some(&a), 200)
            .await["items"],
        json!([])
    );
        Ok(())
    }).await.unwrap();
}

async fn wait_for_first_removal(
    observer: &sea_orm::DatabaseConnection,
    barrier: &sea_orm::DatabaseTransaction,
) -> i32 {
    lock_order::wait_for_blocker(
        observer,
        barrier,
        "UPDATE \"precision_speed_community_text_posts\"",
    )
    .await
}

async fn release_post_barrier(
    observer: &sea_orm::DatabaseConnection,
    barrier: sea_orm::DatabaseTransaction,
    first: i32,
) {
    lock_order::wait_for_blocked_by(
        observer,
        first,
        "SELECT \"precision_speed_community_text_posts\"",
    )
    .await;
    barrier.commit().await.unwrap();
}

#[tokio::test]
async fn post_removal_serializes_both_orders() {
    for author_first in [true, false] {
        common::db::Scope::run(async |scope| {
            let t = Test::start(scope).await;
            let author = t.login("precision-speed", "text-login-a").await;
            let maintainer = t.login("precision-speed", "text-login-b").await;
            role(&t, 1, &maintainer).await;
            let post = t
                .write(
                    &format!("{ROOT}/posts"),
                    &author,
                    "post",
                    &draft("race", "竞态标题", "竞态正文"),
                    201,
                )
                .await;
            let id = post["postId"].as_str().unwrap();
            let delete = format!("{ROOT}/posts/{id}");
            let report = t
                .write(
                    REPORTS,
                    &maintainer,
                    "report",
                    &report_target("post", &post["postId"]),
                    201,
                )
                .await;
            let detail = format!("{REPORTS}/{}", report["reportId"].as_str().unwrap());
            let resolution = format!("{detail}/resolution");
            sql(
                &t,
                include_str!(
                    "fixtures/precision_speed/community/moderation/r7_post_removal_barrier.sql"
                ),
            )
            .await;
            let observer = scope.reconnect().await.unwrap();
            let barrier = observer.begin().await.unwrap();
            barrier
                .execute_unprepared("SELECT id FROM r7_post_removal_barrier FOR UPDATE")
                .await
                .unwrap();
            let expected = json!({"expectedTargetRevision":1});
            let remove = t.remove_post(
                &delete,
                &author,
                "delete",
                1,
                if author_first { 200 } else { 409 },
            );
            let resolve = t.write(&resolution, &maintainer, "resolve", &expected, 200);
            let decision = if author_first {
                let (_, (decision, ())) = tokio::join!(remove, async {
                    let first = wait_for_first_removal(&observer, &barrier).await;
                    tokio::join!(resolve, release_post_barrier(&observer, barrier, first))
                });
                decision
            } else {
                let (decision, _) = tokio::join!(resolve, async {
                    let first = wait_for_first_removal(&observer, &barrier).await;
                    tokio::join!(remove, release_post_barrier(&observer, barrier, first))
                });
                let latest = format!("{ROOT}/posts/{id}");
                t.remove_post(&latest, &author, "delete", 2, 200).await;
                decision
            };
            assert_eq!(
                decision["outcome"],
                if author_first {
                    "targetRemoved"
                } else {
                    "takenDown"
                }
            );
            let evidence = t.read(&detail, Some(&maintainer), 200).await;
            assert_eq!(evidence["outcome"], decision["outcome"]);
            assert_eq!(evidence["targetRevision"], 1);
            assert_eq!(evidence["body"], "竞态正文");
            assert_eq!(count(&t, "actions").await, 1);
            assert_eq!(
                t.write(&resolution, &maintainer, "resolve", &expected, 200)
                    .await,
                decision
            );
            Ok(())
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn author_and_maintainer_share_one_reply_removal() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let b = t.login("precision-speed", "text-login-b").await;
        role(&t, 1, &a).await;
        let post = t
            .write(
                &format!("{ROOT}/posts"),
                &a,
                "post",
                &draft("post", "父帖", "父帖正文"),
                201,
            )
            .await;
        let post_url = format!("{ROOT}/posts/{}", post["postId"].as_str().unwrap());
        let replies = format!("{post_url}/replies");
        let reply = t
            .write(&replies, &b, "reply", &json!({"body":"竞态回复"}), 201)
            .await;
        let id = &reply["reply"]["replyId"];
        let submitted = t
            .write(
                REPORTS,
                &a,
                "report-reply",
                &report_target("reply", id),
                201,
            )
            .await;
        use miniapp_hub::{
            models::miniapp_sessions::Model as Session, platform::applications::AppId,
        };
        use sea_orm::prelude::Uuid;
        use sha2::{Digest, Sha256};
        let token = "ccccccccccccccccccccccccccccccccccccccccccc";
        let third = Session::issue(
            &t.isolated.db,
            AppId::new(Uuid::from_u128(1)).unwrap(),
            "controlled-third-reporter",
            Sha256::digest(token.as_bytes()).into(),
        )
        .await
        .unwrap();
        let c = json!({"token":token,"user":{"id":third.user_id}});
        let second = t
            .write(
                REPORTS,
                &c,
                "other-reporter",
                &report_target("reply", id),
                201,
            )
            .await;
        assert_ne!(submitted["reportId"], second["reportId"]);
        assert_eq!(count(&t, "cases").await, 1);
        let report = format!("{REPORTS}/{}", submitted["reportId"].as_str().unwrap());
        let other_report = format!("{REPORTS}/{}", second["reportId"].as_str().unwrap());
        let resolution = format!("{report}/resolution");
        let remove = format!("{ROOT}/replies/{}", id.as_str().unwrap());
        let expectation = json!({"expectedTargetRevision":1});
        sql(
            &t,
            &format!(
                "ALTER TABLE precision_speed_community_text_receipts ADD CONSTRAINT fail_reply_removal CHECK (action_key <> '{}')",
                common::action::action_key("fail-reply-delete")
            ),
        )
        .await;
        t.remove(&remove, &b, "fail-reply-delete", 503).await;
        assert_eq!(reply_state(&t, id).await, "published");
        assert_eq!(t.read(&post_url, None, 200).await["replyCount"], 1);
        assert_eq!(t.read(&report, Some(&a), 200).await["state"], "pending");
        assert_eq!(count(&t, "actions").await, 0);
        let (result, _) = tokio::join!(
            t.write(&resolution, &a, "decision", &expectation, 200),
            t.remove(&remove, &b, "delete", 200)
        );
        assert!(matches!(
            result["outcome"].as_str(),
            Some("takenDown" | "targetRemoved")
        ));
        assert_eq!(
            t.read(&report, Some(&a), 200).await["outcome"],
            result["outcome"]
        );
        assert_eq!(
            t.write(&resolution, &a, "decision", &expectation, 200)
                .await,
            result
        );
        assert_eq!(
            t.read(&other_report, Some(&a), 200).await["outcome"],
            result["outcome"]
        );
        assert_eq!(t.read(&post_url, None, 200).await["replyCount"], 0);
        assert_eq!(t.read(&replies, None, 200).await["items"], json!([]));
        assert_eq!(reply_state(&t, id).await, "deleted");
        for key in ["delete", "delete-again"] {
            assert_eq!(
                t.remove(&remove, &b, key, 200).await,
                json!({"removed":true})
            );
        }
        assert_eq!(t.read(&post_url, None, 200).await["replyCount"], 0);
        assert_eq!(count(&t, "actions").await, 1);
        Ok(())
    })
    .await
    .unwrap();
}

// 举报、队列、详情与处置已从测试夹具转为标准路由；读接口只对当前应用维护者开放，
// 详情读的是举报时的公开版，不是可变的实时内容。
#[tokio::test]
async fn report_routes_are_standard_and_snapshot_bound() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let author = t.login("precision-speed", "text-login-a").await;
        let reporter = t.login("precision-speed", "text-login-b").await;
        let posts = format!("{ROOT}/posts");
        let post = t
            .write(
                &posts,
                &author,
                "post",
                &draft("post", "快照标题", "快照正文"),
                201,
            )
            .await;
        let post_id = post["postId"].as_str().unwrap();
        let payload = report_target("post", &post["postId"]);

        // 退役夹具：标准装配不再挂载 /test-community-cases。
        for (path, method) in [
            (format!("{RETIRED_CASES}/reports"), "POST"),
            (format!("{RETIRED_CASES}/moderation/reports"), "GET"),
        ] {
            let response = match method {
                "POST" => {
                    t.server
                        .post(&path)
                        .authorization_bearer(token(&reporter))
                        .add_header("Idempotency-Key", common::action::action_key("retired"))
                        .add_header("X-Mutation-Started-At-Ms", fixture::NOW.to_string())
                        .json(&payload)
                        .await
                }
                _ => {
                    t.server
                        .get(&path)
                        .authorization_bearer(token(&reporter))
                        .await
                }
            };
            assert_eq!(response.status_code().as_u16(), 404, "{path}");
        }

        // 未公开内容进不了案件：被拒帖子对读者不可见，举报返回 404。
        let rejected = t
            .write(
                &posts,
                &author,
                "rejected",
                &draft("rejected", "拒绝样本", "拒绝样本"),
                422,
            )
            .await;
        assert_eq!(rejected["code"], "content_rejected");
        let unpublished = t
            .read(
                &format!("{ROOT}/me/drafts/rejected/submission"),
                Some(&author),
                200,
            )
            .await;
        assert_eq!(unpublished["post"]["state"], "rejected");
        let rejected_id = unpublished["post"]["postId"].clone();
        t.write(
            REPORTS,
            &reporter,
            "rejected-report",
            &report_target("post", &rejected_id),
            404,
        )
        .await;

        // 举报人不是维护者：可以举报，但读队列、读详情和处置都被拒。
        let submitted = t.write(REPORTS, &reporter, "report", &payload, 201).await;
        let detail = format!("{REPORTS}/{}", submitted["reportId"].as_str().unwrap());
        let resolution = format!("{detail}/resolution");
        let revision = json!({"expectedTargetRevision":1});
        for (path, method) in [
            (REPORTS, "GET"),
            (detail.as_str(), "GET"),
            (REPORTS, "POST"),
            (resolution.as_str(), "POST"),
        ] {
            let response = match method {
                "GET" => t.server.get(path).await,
                _ => t.server.post(path).json(&revision).await,
            };
            assert_eq!(check!(&response, 401)["code"], "unauthorized", "{path}");
        }
        t.read(REPORTS, Some(&reporter), 403).await;
        t.read(&detail, Some(&reporter), 403).await;
        t.write(&resolution, &reporter, "not-maintainer", &revision, 403)
            .await;

        // 维护者：队列、详情、处置都可用，处置走目标修订约束且可重放。
        role(&t, 1, &author).await;
        let queue = t
            .read(&format!("{REPORTS}?state=pending"), Some(&author), 200)
            .await;
        assert_eq!(queue["items"].as_array().unwrap().len(), 1);
        let evidence = t.read(&detail, Some(&author), 200).await;
        assert_eq!(evidence["body"], "快照正文");
        assert_eq!(evidence["targetRevision"], 1);
        for field in [
            "imageIds",
            "userId",
            "reporterId",
            "caseId",
            "openId",
            "objectKey",
        ] {
            assert!(evidence.get(field).is_none(), "{field}");
        }
        // 已公开文字不可修订：举报后无法把正文换成别的内容，快照因此等于实时内容。
        t.write(
            &format!("{ROOT}/posts/{post_id}/submissions"),
            &author,
            "revise",
            &json!({"mode":"revise","expectedRevision":1,"body":"改写正文"}),
            409,
        )
        .await;
        assert_eq!(t.read(&detail, Some(&author), 200).await, evidence);
        let resolved = t
            .write(&resolution, &author, "resolve", &revision, 200)
            .await;
        assert_eq!(resolved["outcome"], "takenDown");
        t.read(&format!("{ROOT}/posts/{post_id}"), None, 404).await;
        // 下架推进了帖子行版本，案件仍停在举报时的公开版与正文。
        let owner = t
            .read(&format!("{ROOT}/me/posts/{post_id}"), Some(&author), 200)
            .await;
        assert_eq!(owner["revision"], 2);
        let closed = t.read(&detail, Some(&author), 200).await;
        assert_eq!(closed["body"], "快照正文");
        assert_eq!(closed["targetRevision"], 1);
        assert_eq!(
            t.write(&resolution, &author, "resolve", &revision, 200)
                .await,
            resolved
        );
        assert_eq!(count(&t, "actions").await, 1);
        Ok(())
    })
    .await
    .unwrap();
}
