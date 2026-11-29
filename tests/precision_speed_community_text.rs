mod common;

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
                    .delete("/api/v1/apps/precision-speed/sessions/current")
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
                    &format!("/api/v1/apps/{app}/community/me/context"),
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
        assert_eq!(guest["imageIds"], json!([]));
        assert_eq!(guest["topics"], json!([]));
        assert!(guest.get("ownerId").is_none());
        assert!(guest.get("draftId").is_none());
        assert!(guest["nickname"].as_str().unwrap().starts_with("测速用户"));
        assert_eq!(t.read(&public, Some(&a), 200).await["mine"], true);
        assert_eq!(t.read(&public, Some(&b), 200).await, guest);
        assert_eq!(t.read(&public, Some(&other), 200).await, guest);
        t.read(&format!("{OTHER}/posts/{id}"), Some(&other), 404)
            .await;
        let owner = format!("{ROOT}/me/posts/{id}");
        assert_eq!(t.read(&owner, Some(&a), 200).await["body"], "正文");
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
    let mut revised = bad.clone();
    revised["expectedRevision"] = json!(1);
    t.write(&revise, &a, "same-txt", &revised, 409).await;
    revised["title"] = json!("修订");
    assert_eq!(
        t.write(&revise, &a, "new-txt", &revised, 201).await["revision"],
        2
    );
    assert_eq!(
        t.write(&posts, &a, "submit-r", &bad, 200).await["revision"],
        2
    );
    t.write(&revise, &a, "old-txt", &revised, 409).await;
    t.remove(
        &format!("{posts}/{id}?expectedRevision=2&unpublishedOnly=true"),
        &a,
        "not-public",
        409,
    )
    .await;
    t.remove(
        &format!("{posts}/{id}?expectedRevision=1"),
        &a,
        "old-remove",
        409,
    )
    .await;
    let removed = format!("{posts}/{id}?expectedRevision=2");
    assert_eq!(
        t.remove(&removed, &a, "remove", 200).await,
        json!({"removed":true})
    );
    t.remove(&removed, &a, "remove", 200).await;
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
    let mut retry = failing.clone();
    retry["expectedRevision"] = json!(1);
    retry["title"] = json!("换内容");
    t.write(&rev, &a, "changed", &retry, 409).await;
    retry["title"] = failing["title"].clone();
    retry["retryUnchanged"] = json!(true);
    t.reviewer.allow_retry.store(true, Ordering::Release);
    t.write(&rev, &a, "retry", &retry, 201).await;
    let timed = t
        .write(
            &posts,
            &a,
            "timeout",
            &draft("timeout", "标题", "超时样本"),
            503,
        )
        .await;
    assert_eq!(timed["details"]["kind"], "review_unavailable");
    for (field, value) in [
        ("imageIds", json!(["image"])),
        ("topics", json!([{"name":"话题"}])),
        ("scoreReport", Value::Null),
    ] {
        let mut rich = draft("rich", "标题", "正文");
        rich[field] = value;
        let response = t.write(&posts, &a, field, &rich, 422).await;
        assert_eq!(
            response["details"]["issues"],
            json!([{"field":field,"reason":"unsupported"}])
        );
    }
    let duplicated = t.server.post(&posts).authorization_bearer(token(&a)).add_header("Idempotency-Key", "duplicate")
        .add_header("X-Mutation-Started-At-Ms", fixture::NOW.to_string())
        .text(r#"{"draftId":"duplicated","category":"networkExperience","title":"甲","title":"乙","body":"正文","imageIds":[]}"#).content_type("application/json").await;
    assert_eq!(check!(&duplicated, 422)["code"], "invalid_input");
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
                .add_header("Idempotency-Key", key)
                .add_header("X-Mutation-Started-At-Ms", fixture::NOW.to_string())
                .json(&same)
        };
        let (r1, r2) = tokio::join!(request(&a, "parallel-1"), request(&a2, "parallel-2"));
        let mut codes = [r1.status_code().as_u16(), r2.status_code().as_u16()];
        codes.sort_unstable();
        assert_eq!(codes, [200, 201]);
        assert_eq!(r1.json::<Value>(), r2.json::<Value>());
        t.write(&posts, &a, "parallel-1", &one, 409).await;
        t.write(
            &posts,
            &a,
            "new-key",
            &draft("parallel-draft", "异内容", "正文"),
            409,
        )
        .await;

        let post = format!("{posts}/{}", p1["postId"].as_str().unwrap());
        let replies = format!("{post}/replies");
        let body = json!({"body":"回复"});
        let request = || {
            t.server
                .post(&replies)
                .authorization_bearer(token(&b))
                .add_header("Idempotency-Key", "reply")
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
            t.remove(
                &format!("{post}?expectedRevision=1"),
                &a,
                "drop-parent",
                200,
            )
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
                .delete("/api/v1/apps/precision-speed/sessions/current")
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
        assert_eq!(
            t.read(&second_url, Some(&a), 422).await["code"],
            "cursor_invalid"
        );
        assert_eq!(
            t.read(&format!("{OTHER}/posts?cursor={cursor}"), None, 422)
                .await["code"],
            "cursor_invalid"
        );
        assert_eq!(
            t.read(&format!("{second_url}&category=broadbandPlan"), None, 422)
                .await["code"],
            "cursor_invalid"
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
            t.remove(
                &format!("{posts}/{id}?expectedRevision=1"),
                &a,
                &format!("remove-{i}"),
                200,
            )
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
        assert_eq!(
            t.read(&second_url, None, 422).await["code"],
            "cursor_invalid"
        );
        t.clock
            .store(fixture::NOW + 7 * 24 * 60 * 60 * 1000, Ordering::Release);
        assert_eq!(
            t.write(
                &posts,
                &a,
                "create-0",
                &draft("paging-0", "标题", "正文"),
                409
            )
            .await["code"],
            "request_expired"
        );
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
    t.isolated.db.execute_unprepared("ALTER TABLE precision_speed_community_text_receipts ADD CONSTRAINT test_fail_receipt CHECK (action_key <> 'fail-receipt')").await.unwrap();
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
