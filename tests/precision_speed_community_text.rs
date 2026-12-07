mod common;
#[path = "fixtures/precision_speed/topic_storage_migrations.rs"]
mod migrations;

#[path = "common/lock_order.rs"]
mod lock_order;

#[tokio::test]
async fn reply_and_revoke_serialize_at_final_authorization() {
    for revoke_first in [true, false] {
        common::db::Scope::run(async |scope| {
            use sea_orm::TransactionTrait;

            let t = Test::start(scope).await;
            let author = t.login("precision-speed", "text-login-b").await;
            let actor = t.login("precision-speed", "text-login-a").await;
            let post = t
                .write(
                    &format!("{ROOT}/posts"),
                    &author,
                    "parent",
                    &draft("parent", "标题", "正文"),
                    201,
                )
                .await;
            let target = format!("{ROOT}/posts/{}", post["postId"].as_str().unwrap());
            let replies = format!("{target}/replies");
            let body = json!({"body":"暂停样本"});
            let control = scope.reconnect().await.unwrap();
            let blocker = control.begin().await.unwrap();
            let write = t.write(
                &replies,
                &actor,
                "reply-r2",
                &body,
                if revoke_first { 401 } else { 201 },
            );
            let revoke = async {
                let response = t
                    .server
                    .delete("/api/v1/apps/precision-speed/platform/auth/sessions/current")
                    .authorization_bearer(token(&actor))
                    .await;
                assert_eq!(response.status_code().as_u16(), 204);
            };
            let order = async {
                t.reviewer.ready.notified().await;
                if revoke_first {
                    lock_order::pause_revoke(&control, &blocker).await;
                    let compete = async {
                        let revoker = lock_order::wait_for_blocker(
                            &control,
                            &blocker,
                            "UPDATE miniapp_sessions SET revoked_at",
                        )
                        .await;
                        t.reviewer.resume.notify_one();
                        lock_order::wait_for_blocked_by(
                            &control,
                            revoker,
                            "WITH locked AS MATERIALIZED",
                        )
                        .await;
                        blocker.commit().await.unwrap();
                    };
                    tokio::join!(revoke, compete);
                } else {
                    blocker
                        .execute_unprepared(
                            "SELECT id FROM precision_speed_community_text_posts FOR UPDATE",
                        )
                        .await
                        .unwrap();
                    t.reviewer.resume.notify_one();
                    let writer = lock_order::wait_for_blocker(
                        &control,
                        &blocker,
                        "SELECT \"precision_speed_community_text_posts\"",
                    )
                    .await;
                    let compete = async {
                        lock_order::wait_for_blocked_by(
                            &control,
                            writer,
                            "UPDATE miniapp_sessions SET revoked_at",
                        )
                        .await;
                        blocker.commit().await.unwrap();
                    };
                    tokio::join!(revoke, compete);
                }
            };
            tokio::join!(write, order);
            t.write(
                &replies,
                &actor,
                "after-r2",
                &json!({"body":"撤销之后"}),
                401,
            )
            .await;
            let n = i64::from(!revoke_first);
            assert_eq!(t.read(&target, None, 200).await["replyCount"], n);
            assert_eq!(
                t.read(&replies, None, 200).await["items"]
                    .as_array()
                    .unwrap()
                    .len() as i64,
                n
            );
            let effects = t
                .isolated
                .db
                .query_one_raw(sea_orm::Statement::from_string(
                    sea_orm::DbBackend::Postgres,
                    "SELECT (SELECT count(*) FROM precision_speed_community_text_replies),
                        (SELECT count(*) FROM precision_speed_community_text_receipts),
                        (SELECT count(*) FROM precision_speed_community_text_profiles)",
                ))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(effects.try_get_by_index::<i64>(0).unwrap(), n);
            assert_eq!(effects.try_get_by_index::<i64>(1).unwrap(), 1 + n);
            assert_eq!(effects.try_get_by_index::<i64>(2).unwrap(), 1 + n);
            Ok(())
        })
        .await
        .unwrap();
    }
}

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
    reviewer: Arc<review::Reviewer>,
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
            reviewer,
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

#[tokio::test]
async fn actor_scope_privacy_capability_and_lazy_context() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let b = t.login("precision-speed", "text-login-b").await;
        let other = t.login("text-other", "text-login-other").await;
        assert_ne!(a["user"], other["user"]);
        let context = format!("{ROOT}/me/context");
        assert_eq!(t.read(&context, None, 401).await["code"], "unauthorized");
        assert_eq!(
            t.read(&context, Some(&a), 200).await,
            json!({"nickname":null,"canModerate":false})
        );
        t.read(&context, Some(&other), 401).await;
        for app in ["text-disabled", "text-no-capability", "unknown"] {
            assert_eq!(
                t.read(
                    &format!("/api/v1/apps/{app}/precision-speed/community/me/context"),
                    None,
                    404
                )
                .await["code"],
                "not_found"
            );
        }
        let post = t
            .write(
                &format!("{ROOT}/posts"),
                &a,
                "create",
                &draft("scope", "标题", "正文"),
                201,
            )
            .await;
        let id = post["postId"].as_str().unwrap();
        let public = format!("{ROOT}/posts/{id}");
        let guest = t.read(&public, None, 200).await;
        assert_eq!(guest.as_object().unwrap().len(), 13);
        assert_eq!(guest["topics"], json!([]));
        assert_eq!(guest["remainingTopicCount"], 0);
        // 纯文字帖的配图字段保持零值形状：计数为 0、清单为空且不带封面。
        assert_eq!(guest["imageCount"], 0);
        assert_eq!(guest["imageIds"], json!([]));
        for field in ["coverImageId", "moreTopics", "attachment"] {
            assert!(guest.get(field).is_none());
        }
        assert!(guest.get("ownerId").is_none());
        assert!(guest.get("draftId").is_none());
        assert!(guest["nickname"].as_str().unwrap().starts_with("测速用户"));
        assert_eq!(t.read(&public, Some(&a), 200).await["mine"], true);
        assert_eq!(t.read(&public, Some(&b), 200).await, guest);
        assert_eq!(
            t.read(&public, Some(&other), 401).await["code"],
            "unauthorized"
        );
        t.read(&format!("{OTHER}/posts/{id}"), Some(&other), 404)
            .await;
        let owner = format!("{ROOT}/me/posts/{id}");
        let own = t.read(&owner, Some(&a), 200).await;
        assert_eq!(own["body"], "正文");
        for field in ["imageIds", "imageCount", "topics", "attachment"] {
            assert!(own.get(field).is_none());
        }
        t.read(&owner, Some(&b), 404).await;
        assert_eq!(
            t.read(&format!("{ROOT}/me/drafts/scope/submission"), Some(&b), 200)
                .await,
            json!({"post":null})
        );
        assert_eq!(
            t.read(&context, Some(&a), 200).await["nickname"],
            guest["nickname"]
        );
        assert!(t.read(&context, Some(&b), 200).await["nickname"].is_null());
        let default = t
            .isolated
            .router(t.clock.clone(), t.reviewer.clone(), false)
            .await
            .unwrap();
        let default = TestServer::builder()
            .mock_transport()
            .build(default)
            .unwrap();
        assert_eq!(default.get(&public).await.status_code().as_u16(), 404);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn standard_topics_authentication_review_and_quota() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let other = t.login("text-other", "text-login-other").await;
        let posts = format!("{ROOT}/posts");
        let search = format!("{ROOT}/topics");
        let mut input = draft("topic-issues", "标题", "正文");
        input["topics"] = json!([{"name":"合成话题"},{"name":"合成话题"},{"name":"拒绝样本"}]);
        let rejected = t.write(&posts, &a, "topics-rejected", &input, 422).await;
        let issues = json!([{"field":"topics","index":2,"reason":"rejected"}]);
        assert_eq!(rejected["details"]["issues"], issues);
        let calls = t.reviewer.calls.load(Ordering::Relaxed);
        assert_eq!(
            t.write(&posts, &a, "topics-rejected", &input, 422).await,
            rejected
        );
        assert_eq!(t.reviewer.calls.load(Ordering::Relaxed), calls);
        let draft = t
            .read(
                &format!("{ROOT}/me/drafts/topic-issues/submission"),
                Some(&a),
                200,
            )
            .await;
        let id = draft["post"]["postId"].as_str().unwrap();
        let owner = t
            .read(&format!("{ROOT}/me/posts/{id}"), Some(&a), 200)
            .await;
        assert_eq!(owner["issues"], issues);
        assert!(owner.get("topics").is_none());
        let inherited = json!({"mode":"revise","expectedRevision":1,"title":"修订标题"});
        let revision = format!("{posts}/{id}/submissions");
        t.write(&revision, &a, "leave-rejected", &inherited, 409)
            .await;
        assert_eq!(
            t.write(
                &revision,
                &a,
                "replace-rejected",
                &json!({"mode":"revise","expectedRevision":1,"topics":[{"name":"合成话题"}]}),
                201
            )
            .await["revision"],
            2
        );
        // 话题搜索接受可选会话：本应用凭据与匿名得到同一份结果，跨应用凭据按 401 拒绝。
        let found = t.read(&search, None, 200).await;
        assert_eq!(t.read(&search, Some(&a), 200).await, found);
        t.read(&search, Some(&other), 401).await;
        let tid = found["items"][0]["topicId"].as_str().unwrap();
        let aggregate = format!("{search}/{tid}/posts");
        assert!(
            t.read(&aggregate, None, 200).await["items"][0]
                .get("mine")
                .is_none()
        );
        assert_eq!(
            t.read(&aggregate, Some(&a), 200).await["items"][0]["mine"],
            true
        );
        let denied = t
            .server
            .get(&aggregate)
            .authorization_bearer(token(&other))
            .await;
        assert_eq!(check!(&denied, 401)["code"], "unauthorized");
        assert_eq!(
            denied.headers().get_all("www-authenticate").iter().count(),
            1
        );
        let malformed = t
            .server
            .get(&aggregate)
            .add_header("Authorization", "invalid")
            .await;
        assert_eq!(check!(&malformed, 401)["code"], "unauthorized");
        let invalid = t.read(&format!("{search}?query=%25"), None, 422).await;
        assert_eq!(
            invalid["details"]["issues"],
            json!([{"field":"query","reason":"invalid"}])
        );
        t.read(
            &format!("{search}/00000000-0000-0000-0000-000000000001/posts"),
            None,
            404,
        )
        .await;
        assert_eq!(
            t.read(&format!("{OTHER}/topics"), None, 200).await["items"],
            json!([])
        );
        t.read(&format!("{OTHER}/topics/{tid}/posts"), Some(&other), 404).await;
        t.read("/api/v1/apps/text-no-capability/precision-speed/community/topics", None, 404).await;
        t.remove_post(&format!("{posts}/{id}"), &a, "delete-topic", 2, 200)
            .await;
        let known = t.read(&aggregate, None, 200).await;
        assert_eq!(known["items"], json!([]));
        assert_eq!(known["topic"]["publicPostCount"], 0);
        assert_eq!(t.read(&search, None, 200).await["items"], json!([]));
        // 匿名配额按分钟重置：推过一分钟再计数，600 次内都是查询错误，第 601 次才是 429。
        t.clock.fetch_add(60_000, Ordering::Release);
        let invalid_query = format!("{search}?query=%25");
        for _ in 0..600 {
            let response = t.server.get(&invalid_query).await;
            assert_eq!(response.status_code().as_u16(), 422);
        }
        let limited = t.server.get(&invalid_query).await;
        assert_eq!(check!(&limited, 429)["code"], "too_many_requests");
        assert!(
            limited.headers()["retry-after"]
                .to_str()
                .unwrap()
                .parse::<u64>()
                .unwrap()
                > 0
        );
        t.read(&aggregate, Some(&a), 200).await;
        t.clock.fetch_add(60_000, Ordering::Release);
        t.isolated.db.execute_unprepared("INSERT INTO precision_speed_community_topic_names
            (app_id, id, normalized_name, display_name, public_post_count, last_published_at_ms)
            SELECT '00000000-0000-0000-0000-000000000001', gen_random_uuid(), '预算' || n, '预算' || n, 1, 1800000000000
            FROM generate_series(1,401) AS n").await?;
        let query = format!("{search}?query=%E4%B8%8D%E5%8C%B9%E9%85%8D");
        let budget = t.read(&query, None, 503).await;
        assert_eq!(budget["code"], "service_unavailable");
        assert!(budget["details"].is_null());
        t.isolated.db.execute_unprepared("DROP TABLE precision_speed_community_topic_links; DROP TABLE precision_speed_community_topic_names").await?;
        let dependency = t.read(&search, None, 503).await;
        assert_eq!(dependency, budget);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn missing_t1_keeps_reads_available_and_rejects_publication() {
    common::db::Scope::run(async |scope| {
        let mut t = Test::start(scope).await;
        let router = t
            .isolated
            .without_t1(t.clock.clone(), t.reviewer.clone())
            .await?;
        t.server = TestServer::builder()
            .mock_transport()
            .build(router)
            .unwrap();
        let a = t.login("precision-speed", "text-login-a").await;
        let posts = format!("{ROOT}/posts");
        assert_eq!(t.read(&posts, None, 200).await["items"], json!([]));
        let result = t
            .write(
                &posts,
                &a,
                "missing-t1",
                &draft("missing-t1", "标题", "正文"),
                503,
            )
            .await;
        assert_eq!(result["details"]["kind"], "review_unavailable");
        assert_eq!(t.reviewer.calls.load(Ordering::Relaxed), 0);
        assert_eq!(t.read(&posts, None, 200).await["items"], json!([]));
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn product_gate_and_strict_wire_rejections() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let other = t.login("text-other", "text-login-other").await;
        for suffix in ["posts", "posts/missing", "posts/missing/replies"] {
            let path = format!("{ROOT}/{suffix}");
            for value in ["", "Basic ignored", "Bearer invalid", "Bearer invalid, Bearer invalid"] {
                let response = t.server.get(&path).add_header("authorization", value).await;
                assert_eq!(check!(response, 401)["details"], Value::Null);
            }
            let response = t.server.get(&path)
                .authorization_bearer(token(&a))
                .add_header("authorization", format!("Bearer {}", token(&a))).await;
            assert_eq!(check!(response, 401)["code"], "unauthorized");
            t.read(&path, Some(&other), 401).await;
        }
        for (app, status) in [("unknown", 404), ("text-disabled", 404), ("text-no-capability", 404), ("INVALID", 404)] {
            let response = t.server.post(&format!("/api/v1/apps/{app}/precision-speed/community/posts"))
                .add_header("authorization", "invalid").text("{").await;
            assert_eq!(check!(response, status)["details"], Value::Null);
        }
        for path in ["/api/v1/apps/precision-speed/community/posts", "/api/v1/apps/precision-speed/test-community-cases/moderation/reports", "/api/v1/apps/precision-speed/test-community-cases/reports"] {
            assert_eq!(t.server.post(path).authorization_bearer(token(&a)).await.status_code().as_u16(), 404);
        }
        let posts = format!("{ROOT}/posts");
        for (query, status, code) in [
            ("limit=%FF", 400, "bad_request"), ("limit=%GG", 400, "bad_request"),
            ("%6cimit=1&limit=2", 422, "invalid_input"), ("extra=1", 422, "invalid_input"),
        ] {
            assert_eq!(t.read(&format!("{posts}?{query}"), None, status).await["code"], code);
        }
        // 未知查询键必须回显键名：开发者看不到工具自己追加的参数。
        assert_eq!(
            t.read(&format!("{posts}?_wx_redirect=manual"), None, 422).await["details"],
            json!({"issues":[{"field":"query","key":"_wx_redirect","reason":"unknown"}]})
        );
        assert_eq!(
            t.read(&format!("{posts}?_wx_redirect=manual&page=2&category=bogus"), None, 422)
                .await["details"],
            json!({"issues":[
                {"field":"query","key":"_wx_redirect","reason":"unknown"},
                {"field":"query","key":"page","reason":"unknown"},
                {"field":"query","key":"category","reason":"invalid"},
            ]})
        );
        assert_eq!(
            t.read(&format!("{posts}?limit=1&limit=2"), None, 422).await["details"],
            json!({"issues":[{"field":"query","key":"limit","reason":"invalid"}]})
        );
        for (body, status, code) in [
            (r#"{"draftId":"draft","body":}"#, 400, "bad_request"),
            (r#"{"draftId":"draft","body":"\uD800"}"#, 400, "bad_request"),
            (r#"{"unknown":{"nested":"\uD800"}}"#, 400, "bad_request"),
            (r#"{"draftId":"draft","category":"networkExperience","title":"章节","body":1e9999}"#, 422, "invalid_input"),
            (r#"{"draftId":"draft","category":"networkExperience","title":"标题","body":"甲","\u0062ody":"乙"}"#, 422, "invalid_input"),
            (r#"{"draftId":"draft","category":"networkExperience","title":"标题","body":{"x":1,"x":2}}"#, 422, "invalid_input"),
            ("[]", 422, "invalid_input"),
        ] {
            let response = t.server.post(&posts)
                .authorization_bearer(token(&a))
                .add_header("Idempotency-Key", common::action::action_key("wire-rejected"))
                .add_header("X-Mutation-Started-At-Ms", fixture::NOW.to_string())
                .text(body).content_type("application/json").await;
            assert_eq!(check!(response, status)["code"], code);
        }
        let feed = t.read(&posts, None, 200).await;
        assert_eq!(feed["items"], json!([]));
        assert_eq!(t.read(&format!("{ROOT}/me/context"), Some(&a), 200).await["nickname"], Value::Null);
        for path in ["/api/v1/apps/precision-speed/community/posts", &format!("{ROOT}/moderation/reports")] {
            assert_eq!(t.server.get(path).await.status_code().as_u16(), 404);
        }
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn review_failures_revision_and_strict_input() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
    let a = t.login("precision-speed", "text-login-a").await;
    let posts = format!("{ROOT}/posts");
    let bad = draft("recovery", "拒绝样本", "正文");
    let refused = t.write(&posts, &a, "submit-r", &bad, 422).await;
    assert_eq!(refused["code"], "content_rejected");
    assert_eq!(
        refused["details"],
        json!({"issues":[{"field":"title","reason":"rejected"}]})
    );
    let calls = t.reviewer.calls.load(Ordering::Relaxed);
    assert_eq!(t.write(&posts, &a, "submit-r", &bad, 422).await, refused);
    assert_eq!(t.reviewer.calls.load(Ordering::Relaxed), calls);
    let draft_path = format!("{ROOT}/me/drafts/recovery/submission");
    let before = t.read(&draft_path, Some(&a), 200).await;
    let id = before["post"]["postId"].as_str().unwrap();
    assert_eq!(before["post"]["state"], "rejected");
    assert_eq!(
        t.read(&format!("{ROOT}/me/posts"), Some(&a), 200).await["items"][0]["state"],
        "rejected"
    );
    let detail = t
        .read(&format!("{ROOT}/me/posts/{id}"), Some(&a), 200)
        .await;
    assert_eq!(detail["revisionDraft"], json!({"draftId":"recovery"}));
    t.read(&format!("{posts}/{id}/replies"), Some(&a), 404)
        .await;
    let revise = format!("{posts}/{id}/submissions");
    let mut revised = json!({"mode":"revise","expectedRevision":1,"body":"改错字段"});
    t.write(&revise, &a, "same-txt", &revised, 409).await;
    revised = json!({"mode":"revise","expectedRevision":1,"title":"修订"});
    assert_eq!(
        t.write(&revise, &a, "new-txt", &revised, 201).await["revision"],
        2
    );
    let calls = t.reviewer.calls.load(Ordering::Relaxed);
    let superseded = t.write(&posts, &a, "submit-r", &bad, 409).await;
    assert_eq!(superseded["code"], "conflict");
    assert_eq!(superseded["details"], json!({"kind":"submission_superseded"}));
    assert_eq!(superseded.as_object().unwrap().len(), 3);
    assert_eq!(t.reviewer.calls.load(Ordering::Relaxed), calls);
    assert_eq!(t.write(&revise, &a, "new-txt", &revised, 200).await["revision"], 2);
    t.write(&revise, &a, "old-txt", &revised, 409).await;
    t.remove_post(
        &format!("{posts}/{id}?unpublishedOnly=true"),
        &a,
        "not-public",
        2,
        409,
    )
    .await;
    t.remove_post(&format!("{posts}/{id}"), &a, "old-remove", 1, 409)
        .await;
    let removed = format!("{posts}/{id}");
    assert_eq!(
        t.remove_post(&removed, &a, "remove", 2, 200).await,
        json!({"removed":true})
    );
    t.remove_post(&removed, &a, "remove", 2, 200).await;
    t.write(&posts, &a, "submit-r", &bad, 404).await;
    assert_eq!(
        t.read(&draft_path, Some(&a), 200).await,
        json!({"post":null})
    );

    let failing = draft("unavailable", "标题", "不可用样本");
    let response = t.write(&posts, &a, "unavailable", &failing, 503).await;
    assert_eq!(
        response["details"],
        json!({"kind":"review_unavailable","issues":[{"field":"body","reason":"unavailable"}]})
    );
    let status = t
        .read(
            &format!("{ROOT}/me/drafts/unavailable/submission"),
            Some(&a),
            200,
        )
        .await;
    assert_eq!(status["post"]["state"], "reviewUnavailable");
    let id = status["post"]["postId"].as_str().unwrap();
    let rev = format!("{posts}/{id}/submissions");
    let retry = json!({"mode":"retryUnchanged","expectedRevision":1});
    t.write(&rev, &a, "changed", &json!({"mode":"revise","expectedRevision":1,"title":"标题"}), 409).await;
    let calls = t.reviewer.calls.load(Ordering::Relaxed);
    for (field, value) in [
        ("title", json!("混合")), ("draftId", json!("unavailable")),
        ("retryUnchanged", json!(true)), ("topics", json!([])),
    ] {
        let mut invalid = retry.clone();
        invalid[field] = value;
        assert_eq!(t.write(&rev, &a, "strict-revision", &invalid, 422).await["code"], "invalid_input");
    }
    // 附件不再是能力缺口：形状不对时按 `scoreReport` 字段拒绝，仍不回显成整包输入错误。
    let mut rich = retry.clone();
    rich["scoreReport"] = json!({});
    let malformed = t
        .write(&rev, &a, "strict-revision", &rich, 422)
        .await;
    assert_eq!(malformed["code"], "invalid_input");
    assert_eq!(
        malformed["details"],
        json!({"issues":[{"field":"scoreReport","reason":"invalid"}]})
    );
    let legacy = json!({"retryUnchanged":true,"expectedRevision":1});
    assert_eq!(t.write(&rev, &a, "strict-revision", &legacy, 422).await["code"], "invalid_input");
    assert_eq!(t.reviewer.calls.load(Ordering::Relaxed), calls);
    let retry_unavailable = t.write(&rev, &a, "retry", &retry, 503).await;
    assert_eq!(retry_unavailable["details"]["kind"], "review_unavailable");
    t.reviewer.allow_retry.store(true, Ordering::Release);
    let calls = t.reviewer.calls.load(Ordering::Relaxed);
    assert_eq!(t.write(&rev, &a, "retry", &retry, 503).await, retry_unavailable);
    assert_eq!(t.reviewer.calls.load(Ordering::Relaxed), calls);
    let latest = json!({"mode":"retryUnchanged","expectedRevision":2});
    let result = t.write(&rev, &a, "retry-again", &latest, 201).await;
    assert_eq!(result["revision"], 3);
    assert_eq!(result["postId"], id);
    assert_eq!(t.read(&format!("{posts}/{id}"), None, 200).await["body"], "不可用样本");
    assert_eq!(t.write(&rev, &a, "retry-again", &latest, 200).await, result);
    assert_eq!(t.write(&rev, &a, "retry", &retry, 409).await["details"], json!({"kind":"submission_superseded"}));
    t.write(&rev, &a, "retry-again", &json!({"mode":"revise","expectedRevision":2,"body":"不可用样本"}), 409).await;
    // 审核依赖完全挂死时会一直等到请求总预算，由请求层返回 408；帖子没有被写入。
    // 审核依赖完全挂死时会一直等到请求总预算，由请求层返回 408：这一层在路由的
    // no-store 层之外，所以只核对状态、错误码与请求 ID，帖子不会被写入。
    let timed = t
        .server
        .post(&posts)
        .authorization_bearer(token(&a))
        .add_header("Idempotency-Key", common::action::action_key("timeout"))
        .add_header("X-Mutation-Started-At-Ms", fixture::NOW.to_string())
        .json(&draft("timeout", "标题", "超时样本"))
        .await;
    assert_eq!(timed.status_code().as_u16(), 408, "{}", timed.text());
    assert!(!timed.headers()["x-request-id"].is_empty());
    assert_eq!(timed.json::<Value>()["code"], "request_timeout");
    // 凭证轮换后的首个提交要等凭证取回；审核链与请求共用同一个截止时间，
    // 慢但成功的审核不被内层预算掐断，可发布内容发得出去。
    let cold = t
        .write(
            &posts,
            &a,
            "cold-chain",
            &draft("cold-chain", "1", "冷链路样本"),
            201,
        )
        .await;
    assert_eq!(cold["revision"], 1);
    // 慢凭证（约 2.4 秒）加上判定仍在请求总预算内，内容照常发布。
    let slow = t
        .write(
            &posts,
            &a,
            "slow-credential",
            &draft("slow-credential", "1", "慢凭证样本"),
            201,
        )
        .await;
    assert_eq!(slow["revision"], 1);
    for (field, value) in [("topics", Value::Null)] {
        let mut rich = draft("rich", "标题", "正文");
        rich[field] = value;
        let response = t.write(&posts, &a, field, &rich, 422).await;
        assert_eq!(response["code"], "invalid_input");
    }
    // 首提的 `scoreReport: null` 就是没有附件，不再算未交付字段。
    let mut rich = draft("rich", "标题", "正文");
    rich["scoreReport"] = Value::Null;
    let posted = t.write(&posts, &a, "scoreReport", &rich, 201).await;
    assert!(
        posted["postId"].as_str().is_some_and(|id| !id.is_empty()),
        "{posted}"
    );
    let duplicated = t.server.post(&posts).authorization_bearer(token(&a)).add_header("Idempotency-Key", common::action::action_key("duplicate"))
        .add_header("X-Mutation-Started-At-Ms", fixture::NOW.to_string())
        .text(r#"{"draftId":"duplicated","category":"networkExperience","title":"甲","title":"乙","body":"正文"}"#).content_type("application/json").await;
    assert_eq!(check!(&duplicated, 422)["code"], "invalid_input");
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn image_ids_are_accepted_but_shape_errors_point_at_the_index() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let posts = format!("{ROOT}/posts");

        // 两个富字段都已受理：`imageIds` 按有序清单解析，`scoreReport` 只认引用形状。
        let mut both = draft("both", "标题", "正文");
        both["imageIds"] = json!([]);
        both["scoreReport"] = json!({"v":1,"roundId":"r","nodeId":"n","methodId":"m"});
        let rejected = t.write(&posts, &a, "both", &both, 422).await;
        assert_eq!(rejected["code"], "invalid_input");
        assert_eq!(
            rejected["details"],
            json!({"issues":[{"field":"scoreReport","reason":"invalid"}]})
        );

        // 形状错误按 `imageIds` 的零基位置逐条回显，且不区分「不存在」与「不是你的」。
        let valid = "0b3a4f1c-1111-4111-8111-111111111111";
        for (body_value, issues) in [
            (
                json!([1, 2]),
                json!([{"field":"imageIds","index":0,"reason":"invalid"},
                       {"field":"imageIds","index":1,"reason":"invalid"}]),
            ),
            (
                json!("不是数组"),
                json!([{"field":"imageIds","reason":"invalid"}]),
            ),
            (
                json!(null),
                json!([{"field":"imageIds","reason":"invalid"}]),
            ),
            (
                json!([valid, valid]),
                json!([{"field":"imageIds","index":1,"reason":"invalid"}]),
            ),
            (
                json!(vec![valid; 10]),
                json!([{"field":"imageIds","index":9,"reason":"length"}]),
            ),
        ] {
            let mut body = draft("shapes", "标题", "正文");
            body["imageIds"] = body_value.clone();
            let response = t.write(&posts, &a, "shapes", &body, 422).await;
            assert_eq!(response["code"], "invalid_input", "{body_value}");
            assert_eq!(
                response["details"],
                json!({"issues":issues}),
                "{body_value}"
            );
        }

        // 拒绝发生在回执、审核与写入之前：同一草稿、同一动作键随后仍能正常发帖。
        let mut shaped = draft("reused", "标题", "正文");
        shaped["imageIds"] = json!([valid, valid]);
        t.write(&posts, &a, "reused", &shaped, 422).await;
        let created = t
            .write(&posts, &a, "reused", &draft("reused", "标题", "正文"), 201)
            .await;
        assert_eq!(created["state"], "published");

        // 纯文字发帖不受影响：省略与 `[]` 都表示本版没有配图。
        let plain = t
            .write(&posts, &a, "plain", &draft("plain", "标题", "正文"), 201)
            .await;
        assert_eq!(plain["state"], "published");
        let mut empty = draft("empty", "标题", "正文");
        empty["imageIds"] = json!([]);
        let empty = t.write(&posts, &a, "empty", &empty, 201).await;
        assert_eq!(empty["state"], "published");
        let detail = t
            .read(
                &format!("{ROOT}/posts/{}", plain["postId"].as_str().unwrap()),
                None,
                200,
            )
            .await;
        assert_eq!(detail["imageIds"], json!([]));
        assert_eq!(detail["imageCount"], 0);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn clean_b2_prefix_appends_r7_after_r4() {
    common::db::Scope::run_with::<migrations::ThroughSubmissions, _>(async |scope| {
        use migration::MigratorTrait;
        let versions = migration_ledger(scope.db()).await;
        assert_eq!(
            &versions[versions.len() - 5..],
            [
                "m20261130_120425_miniapp_trusted_job_clean",
                "m20261130_112725_precision_speed_community_text_no_pending",
                "m20261201_020019_precision_speed_community_topics",
                "m20261201_020856_precision_speed_publication_facts",
                "m20261201_023912_precision_speed_community_topic_submissions",
            ]
        );
        assert!(
            migrations::ThroughSubmissions::get_pending_migrations(scope.db())
                .await?
                .is_empty()
        );
        Ok(())
    })
    .await
    .unwrap();
}

async fn migration_ledger(db: &sea_orm::DatabaseConnection) -> Vec<String> {
    db.query_one_raw(sea_orm::Statement::from_string(
        sea_orm::DbBackend::Postgres,
        "SELECT ARRAY(SELECT version FROM seaql_migrations ORDER BY ctid) AS versions",
    ))
    .await
    .unwrap()
    .unwrap()
    .try_get("", "versions")
    .unwrap()
}

#[tokio::test]
async fn legacy_pending_is_not_a_text_confirmation_or_silently_migrated() {
    common::db::Scope::run_with::<migrations::ThroughSubmissions, _>(async |scope| {
        let t = Test::start(scope).await;
        let db = &t.isolated.db;
        use migration::MigratorTrait;
        use migrations::ThroughSubmissions as Migrator;
        let ledger = || migration_ledger(db);
        let a = t.login("precision-speed", "text-login-a").await;
        let path = format!("{ROOT}/posts");
        let input = draft("legacy-pending", "旧合成标题", "旧合成正文");
        let created = t.write(&path, &a, "legacy-submit", &input, 201).await;
        let id = created["postId"].as_str().unwrap();
        db.execute_unprepared("DELETE FROM precision_speed_community_topic_snapshots").await.unwrap();
        Migrator::down(db, Some(4)).await.unwrap();
        let before_ledger = ledger().await;
        assert_eq!(before_ledger.last().unwrap(), "m20261130_120425_miniapp_trusted_job_clean");
        db.execute_unprepared("UPDATE precision_speed_community_text_posts
            SET state = 'pending', published_at_ms = NULL WHERE draft_id = 'legacy-pending'")
            .await.unwrap();
        let snapshot = async |db: &sea_orm::DatabaseConnection| {
            db.query_one_raw(sea_orm::Statement::from_string(sea_orm::DbBackend::Postgres,
                "SELECT to_jsonb(p) AS post FROM precision_speed_community_text_posts p WHERE draft_id = 'legacy-pending'" )).await
        };
        let before = snapshot(db).await.unwrap().unwrap().try_get::<Value>("", "post").unwrap();
        let failure = migrations::BeforeTopics::up(db, Some(1)).await.unwrap_err();
        assert!(
            failure.to_string().contains("ps_community_text_posts_no_pending"),
            "{failure}"
        );
        assert_eq!(ledger().await, before_ledger);
        let after = snapshot(db).await.unwrap().unwrap().try_get::<Value>("", "post").unwrap();
        assert_eq!(after, before);
        let found = db.query_one_raw(sea_orm::Statement::from_string(sea_orm::DbBackend::Postgres,
            "SELECT state FROM precision_speed_community_text_posts WHERE draft_id = 'legacy-pending'"))
            .await.unwrap().unwrap();
        assert_eq!(found.try_get::<String>("", "state").unwrap(), "pending");
        t.read(&format!("{path}/{id}"), None, 404).await;
        t.read(&format!("{ROOT}/me/drafts/legacy-pending/submission"), Some(&a), 503).await;
        assert!(t.write(&path, &a, "legacy-submit", &input, 503).await["details"].is_null());
        db.execute_unprepared("UPDATE precision_speed_community_text_posts SET state = 'rejected' WHERE draft_id = 'legacy-pending'").await.unwrap();
        let clean = snapshot(db).await.unwrap().unwrap().try_get::<Value>("", "post").unwrap();
        migrations::BeforeTopics::up(db, Some(1)).await.unwrap();
        assert_eq!(snapshot(db).await.unwrap().unwrap().try_get::<Value>("", "post").unwrap(), clean);
        let constraints = async |db: &sea_orm::DatabaseConnection| {
            db.query_one_raw(sea_orm::Statement::from_string(sea_orm::DbBackend::Postgres,
                "SELECT ARRAY(SELECT conname::text FROM pg_constraint WHERE connamespace = current_schema()::regnamespace ORDER BY conname) AS names")).await
        };
        let expected = constraints(db).await.unwrap().unwrap().try_get::<Vec<String>>("", "names").unwrap();
        assert_eq!(expected.iter().filter(|name| *name == "ps_community_text_posts_no_pending").count(), 1);
        assert!(db.execute_unprepared("UPDATE precision_speed_community_text_posts SET state = 'pending'").await.is_err());
        let mut expected_ledger = before_ledger;
        expected_ledger.push("m20261130_112725_precision_speed_community_text_no_pending".into());
        assert_eq!(ledger().await, expected_ledger);
        assert_eq!(snapshot(db).await.unwrap().unwrap().try_get::<Value>("", "post").unwrap(), clean);
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn legacy_submit_receipts_are_not_attributed_or_overwritten() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let posts = format!("{ROOT}/posts");
        let input = draft("legacy-action", "旧合成标题", "拒绝样本");
        t.write(&posts, &a, "legacy-action", &input, 422).await;
        let owner = t.read(&format!("{ROOT}/me/drafts/legacy-action/submission"), Some(&a), 200).await;
        let id = owner["post"]["postId"].as_str().unwrap();
        let db = &t.isolated.db;
        db.execute_unprepared(&format!("UPDATE precision_speed_community_text_receipts
            SET result = jsonb_build_object('Target', result #>> '{{SubmissionVersion,post_id}}')
            WHERE action_key = '{}'", common::action::action_key("legacy-action"))).await.unwrap();
        let calls = t.reviewer.calls.load(Ordering::Relaxed);
        let old = t.write(&posts, &a, "legacy-action", &input, 409).await;
        assert_eq!(old["code"], "conflict");
        assert_eq!(old["details"], json!({"kind":"action_unattributed"}));
        assert_eq!(old.as_object().unwrap().len(), 3);
        // 409 必须带 kind：通用状态冲突按 revision_conflict 表达，不再回裸 null。
        assert_eq!(t.write(&posts, &a, "legacy-other-key", &input, 409).await["details"], json!({"kind":"revision_conflict"}));
        assert_eq!(t.reviewer.calls.load(Ordering::Relaxed), calls);
        let record = db.query_one_raw(sea_orm::Statement::from_string(sea_orm::DbBackend::Postgres,
            "SELECT result, count(*) OVER () AS count FROM precision_speed_community_text_receipts"))
            .await.unwrap().unwrap();
        assert_eq!(record.try_get::<Value>("", "result").unwrap(), json!({"Target":id}));
        assert_eq!(record.try_get::<i64>("", "count").unwrap(), 1);
        db.execute_unprepared(&format!("UPDATE precision_speed_community_text_receipts
            SET result = '{{\"ReplyRejected\":true}}' WHERE action_key = '{}'", common::action::action_key("legacy-action"))).await.unwrap();
        assert!(t.write(&posts, &a, "legacy-action", &input, 503).await["details"].is_null());
        t.remove_post(&format!("{posts}/{id}"), &a, "legacy-delete", 1, 200).await;
        db.execute_unprepared(&format!("UPDATE precision_speed_community_text_receipts
            SET result = (SELECT jsonb_build_object('Target', id) FROM precision_speed_community_text_posts WHERE draft_id = 'legacy-action')
            WHERE action_key = '{}'", common::action::action_key("legacy-action"))).await.unwrap();
        t.write(&posts, &a, "legacy-action", &input, 404).await;
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn concurrent_nickname_draft_receipt_and_parent_removal() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let a2 = t.login("precision-speed", "text-login-a-again").await;
        let b = t.login("precision-speed", "text-login-b").await;
        assert_eq!(a["user"], a2["user"]);
        let posts = format!("{ROOT}/posts");
        let one = draft("first", "标题", "甲");
        let two = draft("second", "标题", "乙");
        let (p1, p2) = tokio::join!(
            t.write(&posts, &a, "first", &one, 201),
            t.write(&posts, &a2, "second", &two, 201)
        );
        let page = t.read(&posts, None, 200).await;
        assert_eq!(page["items"].as_array().unwrap().len(), 2);
        assert_eq!(page["items"][0]["nickname"], page["items"][1]["nickname"]);
        assert_ne!(p1["postId"], p2["postId"]);
        let same = draft("parallel-draft", "标题", "正文");
        let request = |actor, key| {
            t.server
                .post(&posts)
                .authorization_bearer(token(actor))
                .add_header("Idempotency-Key", common::action::action_key(key))
                .add_header("X-Mutation-Started-At-Ms", fixture::NOW.to_string())
                .json(&same)
        };
        let (r1, r2) = tokio::join!(request(&a, "parallel-1"), request(&a2, "parallel-2"));
        let mut codes = [r1.status_code().as_u16(), r2.status_code().as_u16()];
        codes.sort_unstable();
        assert_eq!(codes, [201, 409]);
        let (winner, loser) = if r1.status_code().as_u16() == 201 {
            ("parallel-1", "parallel-2")
        } else {
            ("parallel-2", "parallel-1")
        };
        t.write(&posts, &a, winner, &same, 200).await;
        assert_eq!(t.write(&posts, &a, loser, &same, 409).await["details"], json!({"kind":"revision_conflict"}));
        let rows = t.isolated.db.query_one_raw(sea_orm::Statement::from_string(
            sea_orm::DbBackend::Postgres,
            format!(
                "SELECT count(*) AS count FROM precision_speed_community_text_receipts WHERE action_key IN ('{}', '{}')",
                common::action::action_key("parallel-1"),
                common::action::action_key("parallel-2")
            ),
        )).await.unwrap().unwrap();
        assert_eq!(rows.try_get::<i64>("", "count").unwrap(), 1);
        t.write(&posts, &a, winner, &one, 409).await;
        let (same_key_a, same_key_b) = tokio::join!(request(&a, "same-key"), request(&a2, "same-key"));
        assert_eq!([same_key_a.status_code().as_u16(), same_key_b.status_code().as_u16()], [409, 409]);
        t.write(
            &posts,
            &a,
            "new-key",
            &draft("parallel-draft", "异内容", "正文"),
            409,
        )
        .await;

        let same_key_input = draft("same-key-draft", "合成标题", "正文");
        let repeat = |actor| t.server.post(&posts).authorization_bearer(token(actor))
            .add_header("Idempotency-Key", common::action::action_key("same-key-create"))
            .add_header("X-Mutation-Started-At-Ms", fixture::NOW.to_string()).json(&same_key_input);
        let (x, y) = tokio::join!(repeat(&a), repeat(&a2));
        let mut status = [x.status_code().as_u16(), y.status_code().as_u16()];
        status.sort_unstable();
        assert_eq!(status, [200, 201]);
        assert_eq!(x.json::<Value>(), y.json::<Value>());

        let post = format!("{posts}/{}", p1["postId"].as_str().unwrap());
        let replies = format!("{post}/replies");
        let body = json!({"body":"回复"});
        let request = || {
            t.server
                .post(&replies)
                .authorization_bearer(token(&b))
                .add_header("Idempotency-Key", common::action::action_key("reply"))
                .add_header("X-Mutation-Started-At-Ms", fixture::NOW.to_string())
                .json(&body)
        };
        let (r1, r2) = tokio::join!(request(), request());
        let mut codes = [r1.status_code().as_u16(), r2.status_code().as_u16()];
        codes.sort_unstable();
        assert_eq!(codes, [200, 201]);
        let response = r1.json::<Value>();
        assert_eq!(response, r2.json::<Value>());
        assert_eq!(response["replyCount"], 1);
        assert_eq!(response, t.write(&replies, &b, "reply", &body, 200).await);
        assert_ne!(response["reply"]["nickname"], page["items"][0]["nickname"]);
        let id = response["reply"]["replyId"].as_str().unwrap();
        let remove_reply = format!("{ROOT}/replies/{id}");
        t.remove(&remove_reply, &a, "not-mine", 404).await;
        tokio::join!(
            t.remove(&remove_reply, &b, "remove-1", 200),
            t.remove(&remove_reply, &b, "remove-2", 200)
        );
        assert_eq!(t.read(&post, None, 200).await["replyCount"], 0);
        t.write(&replies, &b, "reply", &body, 404).await;
        let unavailable = json!({"body":"不可用样本"});
        assert_eq!(
            t.write(&replies, &b, "retry-reply", &unavailable, 503)
                .await["details"]["kind"],
            "review_unavailable"
        );
        t.write(&replies, &b, "retry-reply", &body, 409).await;
        assert_eq!(t.read(&post, None, 200).await["replyCount"], 0);
        t.reviewer.allow_retry.store(true, Ordering::Release);
        t.write(&replies, &b, "retry-reply", &unavailable, 201)
            .await;
        let paused = json!({"body":"暂停样本"});
        let go = async {
            t.reviewer.ready.notified().await;
            t.remove_post(&post, &a, "drop-parent", 1, 200)
                .await;
            t.reviewer.resume.notify_one();
        };
        tokio::join!(t.write(&replies, &b, "racing", &paused, 404), go);
        t.read(&replies, None, 404).await;
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn session_revoked_during_review_cannot_commit() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let a2 = t.login("precision-speed", "text-login-a-again").await;
        let posts = format!("{ROOT}/posts");
        let paused = draft("revoked", "标题", "暂停样本");
        let revoke = async {
            t.reviewer.ready.notified().await;
            let response = t
                .server
                .delete("/api/v1/apps/precision-speed/platform/auth/sessions/current")
                .authorization_bearer(token(&a))
                .await;
            assert_eq!(response.status_code().as_u16(), 204);
            t.reviewer.resume.notify_one();
        };
        tokio::join!(t.write(&posts, &a, "revoked", &paused, 401), revoke);
        assert_eq!(
            t.read(
                &format!("{ROOT}/me/drafts/revoked/submission"),
                Some(&a2),
                200
            )
            .await,
            json!({"post":null})
        );
        assert!(t.read(&format!("{ROOT}/me/context"), Some(&a2), 200).await["nickname"].is_null());
        assert_eq!(t.read(&posts, None, 200).await["items"], json!([]));
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn cursor_window_current_visibility_and_scope() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let posts = format!("{ROOT}/posts");
        for i in 0..8 {
            t.write(
                &posts,
                &a,
                &format!("create-{i}"),
                &draft(&format!("paging-{i}"), "标题", "正文"),
                201,
            )
            .await;
        }
        let all = t.read(&posts, None, 200).await;
        let first = t.read(&format!("{posts}?limit=1"), None, 200).await;
        assert_eq!(first["items"][0], all["items"][0]);
        let cursor = first["nextCursor"].as_str().unwrap();
        let second_url = format!("{posts}?limit=1&cursor={cursor}");
        // 游标不签名、不绑定读者与应用：登录后或换应用重放都只是从同一位置继续翻，
        // 各自只看到自己可见、自己应用内的行。
        assert_eq!(
            t.read(&second_url, Some(&a), 200).await["asOfMs"],
            first["asOfMs"]
        );
        let foreign = t
            .read(&format!("{OTHER}/posts?cursor={cursor}"), None, 200)
            .await;
        assert_eq!(foreign["items"], json!([]));
        assert_eq!(foreign["nextCursor"], Value::Null);
        assert_eq!(
            t.read(&format!("{second_url}&category=broadbandPlan"), None, 422)
                .await["code"],
            "invalid_input"
        );
        assert_eq!(
            t.read(&format!("{posts}?category=unknown"), None, 422)
                .await["code"],
            "invalid_input"
        );
        t.clock.store(fixture::NOW + 1, Ordering::Release);
        t.write(
            &posts,
            &a,
            "after-first-page",
            &draft("after-first-page", "稍晚发布", "正文"),
            201,
        )
        .await;
        for i in 1..=5 {
            let id = all["items"][i]["postId"].as_str().unwrap();
            t.remove_post(&format!("{posts}/{id}"), &a, &format!("remove-{i}"), 1, 200)
                .await;
        }
        let second = t.read(&second_url, None, 200).await;
        assert_eq!(second["items"], json!([]));
        assert_eq!(second["asOfMs"], first["asOfMs"]);
        let cursor2 = second["nextCursor"].as_str().unwrap();
        let third = t
            .read(&format!("{posts}?limit=1&cursor={cursor2}"), None, 200)
            .await;
        assert_eq!(third["items"][0], all["items"][6]);
        t.clock
            .store(fixture::NOW + 30 * 60 * 1000, Ordering::Release);
        let stale = t.read(&second_url, None, 422).await;
        assert_eq!(stale["code"], "invalid_input");
        assert_eq!(stale["details"], json!({"kind": "cursor_invalid"}));
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn cross_app_foreign_key_and_receipt_failure_rollback() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
    let a = t.login("precision-speed", "text-login-a").await;
    let other = t.login("text-other", "text-login-other").await;
    let wrong_app = t.isolated.db.execute_unprepared(&format!(
        "INSERT INTO precision_speed_community_text_profiles (app_id,user_id,nickname) VALUES ('00000000-0000-0000-0000-000000000001', '{}', '跨域样本')",
        other["user"]["id"].as_str().unwrap(),
    )).await.unwrap_err();
    assert!(wrong_app.sql_err().is_some());
    t.isolated.db.execute_unprepared(&format!("ALTER TABLE precision_speed_community_text_receipts ADD CONSTRAINT test_fail_receipt CHECK (action_key <> '{}')", common::action::action_key("fail-receipt"))).await.unwrap();
    let posts = format!("{ROOT}/posts");
    let input = draft("fault", "标题", "正文");
    let failed = t.write(&posts, &a, "fail-receipt", &input, 503).await;
    assert!(failed["details"].is_null());
    assert_eq!(
        t.read(&format!("{ROOT}/me/drafts/fault/submission"), Some(&a), 200)
            .await,
        json!({"post":null})
    );
    assert!(t.read(&format!("{ROOT}/me/context"), Some(&a), 200).await["nickname"].is_null());
    let p = t.write(&posts, &a, "pass-receipt", &input, 201).await;
    let public = format!("{posts}/{}", p["postId"].as_str().unwrap());
    t.write(
        &format!("{public}/replies"),
        &a,
        "fail-receipt",
        &json!({"body":"回复"}),
        503,
    )
    .await;
    assert_eq!(t.read(&public, None, 200).await["replyCount"], 0);
    assert_eq!(
        t.read(&format!("{public}/replies"), None, 200).await["items"],
        json!([])
    );
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn unknown_query_keys_are_echoed_on_community_reads_and_removals() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let author = t.login("precision-speed", "text-login-a").await;
        let post = t
            .write(
                &format!("{ROOT}/posts"),
                &author,
                "echo",
                &draft("echo", "标题", "正文"),
                201,
            )
            .await;
        let parent = format!("{ROOT}/posts/{}", post["postId"].as_str().unwrap());
        let replies = format!("{parent}/replies");
        let unknown = json!({"issues":[{"field":"query","key":"_wx_redirect","reason":"unknown"}]});
        // NoQuery 入口：详情、回复列表之外的写入口同样不接受任何查询键。
        for path in [&parent, &replies] {
            assert_eq!(
                t.read(&format!("{path}?_wx_redirect=manual"), None, 422)
                    .await["details"],
                unknown,
                "{path}"
            );
        }
        // RemoveQuery 入口：已知键被接受，追加的未知键仍逐条回显。
        assert_eq!(
            t.remove_post(
                &format!("{parent}?_wx_redirect=manual"),
                &author,
                "echo-remove",
                1,
                422
            )
            .await["details"],
            unknown
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 话题搜索是搜索而不是分页列表：带可信快照时点，`limit` 与分页共用 1–50。
#[tokio::test]
async fn topic_search_reports_snapshot_time_and_accepts_fifty() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let search = format!("{ROOT}/topics");
        let found = t.read(&search, None, 200).await;
        assert_eq!(found["asOfMs"], json!(fixture::NOW));
        assert!(found["items"].is_array());
        // 搜索不返回 `nextCursor`。
        assert!(found.get("nextCursor").is_none(), "{found}");
        // 上限与分页一致：50 接受，51 拒绝。
        let capped = t.read(&format!("{search}?limit=50"), None, 200).await;
        assert!(capped["asOfMs"].as_u64().is_some());
        let too_many = t.read(&format!("{search}?limit=51"), None, 422).await;
        assert_eq!(too_many["code"], "invalid_input");
        assert_eq!(
            too_many["details"],
            json!({"issues":[{"field":"limit","reason":"invalid"}]})
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 契约 1.6：社区动作键只接受规范小写 UUID v4，非规范一律 `422 invalid_input`。
///
/// 问题项用请求头的字面名 `Idempotency-Key` 回显，客户端才知道要改哪个头。
#[tokio::test]
async fn non_canonical_idempotency_keys_are_invalid_input() {
    use sea_orm::prelude::Uuid;

    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let posts = format!("{ROOT}/posts");
        let input = draft("key-format", "标题", "正文");
        let canonical = common::action::action_key("key-format");
        for key in [
            "not-a-uuid".to_owned(),
            canonical.to_uppercase(),
            // 其他版本即使小写、带连字符也不是规范 v4。
            {
                let mut bytes = *Uuid::parse_str(&canonical).unwrap().as_bytes();
                bytes[6] = (bytes[6] & 0x0f) | 0x50;
                Uuid::from_bytes(bytes).to_string()
            },
            canonical.replace('-', ""),
            "00000000-0000-0000-0000-000000000000".to_owned(),
        ] {
            let response = t
                .server
                .post(&posts)
                .authorization_bearer(token(&a))
                .add_header("Idempotency-Key", key.clone())
                .json(&input)
                .await;
            let body = check!(&response, 422);
            assert_eq!(body["code"], "invalid_input", "{key}");
            assert_eq!(
                body["details"],
                json!({"issues":[{"field":"Idempotency-Key","reason":"invalid"}]}),
                "{key}"
            );
        }
        assert_eq!(t.read(&posts, None, 200).await["items"], json!([]));
        // 规范键照常受理，证明上面拒绝的是格式而不是这条路径。
        assert_eq!(
            t.write(&posts, &a, "key-format", &input, 201).await["state"],
            "published"
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 契约 1.6：`X-Mutation-Started-At-Ms` 已从合同删除。
///
/// 服务端按未声明请求头处理（忽略），不解析、不校验，也不因此拒绝或改变窗口。
#[tokio::test]
async fn removed_client_action_time_header_is_ignored() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let posts = format!("{ROOT}/posts");
        for (suffix, heading) in [
            ("past", "0"),
            ("garbage", "not-a-number"),
            ("future", "9007199254740991"),
        ] {
            let id = format!("window-{suffix}");
            let response = t
                .server
                .post(&posts)
                .authorization_bearer(token(&a))
                .add_header("Idempotency-Key", common::action::action_key(&id))
                .add_header("X-Mutation-Started-At-Ms", heading)
                .json(&draft(&id, "标题", "正文"))
                .await;
            assert_eq!(check!(&response, 201)["state"], "published", "{suffix}");
        }
        // 服务端时钟前进 7 天后，同一键仍按原效果重放：窗口不再由客户端时间决定。
        let input = draft("window-replay", "标题", "正文");
        let first = t.write(&posts, &a, "window-replay", &input, 201).await;
        t.clock
            .store(fixture::NOW + 7 * 24 * 60 * 60 * 1000, Ordering::Release);
        let replayed = t.write(&posts, &a, "window-replay", &input, 200).await;
        assert_eq!(replayed["postId"], first["postId"]);
        Ok(())
    })
    .await
    .unwrap();
}

/// 契约 1.6：无正文的 `DELETE` 把版本前置条件放请求头，查询串不再接受 `expectedRevision`。
#[tokio::test]
async fn delete_post_takes_the_version_from_the_header_only() {
    common::db::Scope::run(async |scope| {
        let t = Test::start(scope).await;
        let a = t.login("precision-speed", "text-login-a").await;
        let posts = format!("{ROOT}/posts");
        let post = t
            .write(
                &posts,
                &a,
                "header-post",
                &draft("header-post", "标题", "正文"),
                201,
            )
            .await;
        let target = format!("{posts}/{}", post["postId"].as_str().unwrap());
        // 查询串里的旧位置现在只是未声明键：即使头里带了合法版本也照样回显键名。
        let query = t
            .server
            .delete(&format!("{target}?expectedRevision=1"))
            .authorization_bearer(token(&a))
            .add_header(
                "Idempotency-Key",
                common::action::action_key("query-version"),
            )
            .add_header("X-Expected-Revision", "1")
            .await;
        assert_eq!(
            check!(&query, 422)["details"],
            json!({"issues":[{"field":"query","key":"expectedRevision","reason":"unknown"}]})
        );
        // 缺头同样是字段问题，而不是默认放行。
        let missing = t.remove(&target, &a, "no-version", 422).await;
        assert_eq!(
            missing["details"],
            json!({"issues":[{"field":"expectedRevision","reason":"invalid"}]})
        );
        // 头里的版本不符 → `409 conflict` + `revision_conflict`。
        let stale = t.remove_post(&target, &a, "stale-version", 2, 409).await;
        assert_eq!(stale["details"], json!({"kind":"revision_conflict"}));
        assert_eq!(
            t.remove_post(&target, &a, "header-version", 1, 200).await,
            json!({"removed":true})
        );
        assert_eq!(t.read(&posts, None, 200).await["items"], json!([]));
        Ok(())
    })
    .await
    .unwrap();
}
