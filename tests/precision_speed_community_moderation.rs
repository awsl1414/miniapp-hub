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
use sea_orm::ConnectionTrait;
use serde_json::{Value, json};

const ROOT: &str = "/api/v1/apps/precision-speed/community";
const OTHER: &str = "/api/v1/apps/text-other/community";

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
            .post(&format!("/api/v1/apps/{app}/sessions"))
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
            .add_header("Idempotency-Key", key)
            .add_header("X-Mutation-Started-At-Ms", fixture::NOW.to_string())
            .json(body)
            .await;
        check!(&response, status)
    }

    async fn remove(&self, path: &str, viewer: &Value, key: &str, status: u16) -> Value {
        let response = self
            .server
            .delete(path)
            .authorization_bearer(token(viewer))
            .add_header("Idempotency-Key", key)
            .add_header("X-Mutation-Started-At-Ms", fixture::NOW.to_string())
            .await;
        check!(&response, status)
    }
}

fn token(viewer: &Value) -> &str {
    viewer["token"].as_str().unwrap()
}

fn draft(id: &str, title: &str, body: &str) -> Value {
    json!({ "draftId": id, "category": "networkExperience", "title": title, "body": body, "imageIds": [] })
}

const REPORTS: &str = "/api/v1/apps/precision-speed/community/moderation/reports";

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
    let report = format!("{ROOT}/reports");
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
        &format!("{OTHER}/reports"),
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
    assert_eq!(t.read(&context, Some(&a), 200).await["canModerate"], false);
    role(&t, 1, &a).await;
    role(&t, 2, &other).await;
    assert_eq!(t.read(&context, Some(&a), 200).await["canModerate"], true);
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
    t.read(
        &format!("{OTHER}/moderation/reports?state=pending&cursor={cursor}"),
        Some(&other),
        422,
    )
    .await;
    let detail = format!("{REPORTS}/{}", first["reportId"].as_str().unwrap());
    t.read(&detail.replace(ROOT, OTHER), Some(&other), 404)
        .await;
    t.read(&detail, Some(&b), 403).await;
    let evidence = t.read(&detail, Some(&a), 200).await;
    assert_eq!(evidence["body"], "合成正文");
    assert_eq!(evidence["imageIds"], json!([]));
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
    let report = format!("{ROOT}/reports");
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
    sql(&t, "ALTER TABLE precision_speed_community_text_receipts ADD CONSTRAINT fail_moderation_receipt CHECK (action_key <> 'fail-moderation')").await;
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
    let owner = t
        .read(&format!("{ROOT}/me/posts/{post_id}"), Some(&a), 200)
        .await;
    assert_eq!(owner["state"], "takenDown");
    assert!(owner.get("body").is_none());
    let evidence = t.read(&reply_case, Some(&a), 200).await;
    assert_eq!(evidence["body"], "独立回复证据");
    assert!(evidence.get("postId").is_none());
    let resolve_reply = format!("{reply_case}/resolution");
    assert_eq!(
        t.write(&resolve_reply, &a, "resolve-reply", &expected, 200)
            .await["outcome"],
        "takenDown"
    );
    assert_eq!(count(&t, "actions").await, 2);
    sql(
        &t,
        "UPDATE precision_speed_community_moderation_cases SET purge_at_ms = 1800000000000",
    )
    .await;
    t.read(&reply_case, Some(&a), 404).await;
    assert_eq!(
        t.read(&format!("{REPORTS}?state=processed"), Some(&a), 200)
            .await["items"],
        json!([])
    );
        Ok(())
    }).await.unwrap();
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
                &format!("{ROOT}/reports"),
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
                &format!("{ROOT}/reports"),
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
        assert_eq!(count(&t, "actions").await, 1);
        Ok(())
    })
    .await
    .unwrap();
}
