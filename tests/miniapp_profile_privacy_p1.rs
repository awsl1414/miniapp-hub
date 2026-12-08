mod common;

#[path = "common/lock_order.rs"]
mod lock_order;

#[tokio::test]
async fn patch_and_revoke_serialize_at_final_authorization() {
    for revoke_first in [true, false] {
        common::db::Scope::run(async |scope| {
            use sea_orm::TransactionTrait;

            let iso = Isolation::new(scope).unwrap();
            let reviewer = Reviewer::new();
            let srv = server(
                iso.start("v2", "合成声明", Some(reviewer.clone()))
                    .await
                    .unwrap(),
            );
            let (actor, user) = login(&srv, "a", "alpha").await;
            let (observer, same_user) = login(&srv, "a", "alpha").await;
            assert_eq!(same_user, user);
            grant(&srv, "a", &actor, "v2", 204).await;
            let before = get(&srv, "a/platform/privacy/data", &observer).await;
            let control = scope.reconnect().await.unwrap();
            let blocker = control.begin().await.unwrap();
            let revoke = || {
                wire(
                    &srv,
                    Method::DELETE,
                    "a/platform/auth/sessions/current",
                    Some(&actor),
                    None,
                    false,
                    204,
                )
            };
            let write = patch(
                &srv,
                "a",
                &actor,
                0,
                Some("在途"),
                if revoke_first { 401 } else { 200 },
            );
            let order = async {
                reviewer.entered().await;
                if revoke_first {
                    // 让真实撤销先取得会话行锁，避免把锁等待队列误当作提交顺序。
                    lock_order::pause_revoke(&control, &blocker).await;
                    let compete = async {
                        let revoker = lock_order::wait_for_blocker(
                            &control,
                            &blocker,
                            "UPDATE miniapp_sessions SET revoked_at",
                        )
                        .await;
                        reviewer.release.add_permits(1);
                        lock_order::wait_for_blocked_by(
                            &control,
                            revoker,
                            "WITH locked AS MATERIALIZED",
                        )
                        .await;
                        blocker.commit().await.unwrap();
                    };
                    tokio::join!(revoke(), compete);
                } else {
                    // 空表也可阻塞 INSERT；观察写入已通过最终授权，再发撤销。
                    blocker
                        .execute_unprepared("LOCK TABLE miniapp_profiles IN SHARE MODE")
                        .await
                        .unwrap();
                    reviewer.release.add_permits(1);
                    let writer = lock_order::wait_for_blocker(
                        &control,
                        &blocker,
                        "INSERT INTO miniapp_profiles",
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
                    tokio::join!(revoke(), compete);
                }
            };
            tokio::join!(write, order);
            patch(&srv, "a", &actor, 0, None, 401).await;
            grant(&srv, "a", &actor, "v2", 401).await;
            wire(
                &srv,
                Method::DELETE,
                "a/platform/privacy/consents/nickname",
                Some(&actor),
                None,
                false,
                401,
            )
            .await;
            erase(&srv, &actor, true, 401).await;
            let after = get(&srv, "a/platform/privacy/data", &observer).await;
            if revoke_first {
                assert_eq!(after, before);
            } else {
                assert_eq!(after["profile"], profile(1, Some("在途")));
                assert_eq!(after["consents"], before["consents"]);
            }
            assert_eq!(
                scalar(&iso.db, "SELECT count(*) FROM miniapp_profiles").await,
                i64::from(!revoke_first)
            );
            assert_eq!(
                scalar(&iso.db, "SELECT count(*) FROM miniapp_privacy_erase_fences").await,
                0
            );
            Ok(())
        })
        .await
        .unwrap();
    }
}

#[path = "fixtures/miniapp_profile_privacy_p1/app.rs"]
mod fixture;

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use axum::http::{Method, header};
use fixture::Isolation;
use loco_rs::{
    TestServer,
    app::Hooks,
    task::{Task, Vars},
};
use miniapp_hub::{
    app::App,
    platform::{
        auth::{Authenticated, EnabledApp},
        content_safety::text::{TextSafety, TextScene, TextVerdict},
    },
    tasks::miniapp_privacy_purge::MiniappPrivacyPurge,
};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement};
use serde_json::{Value, json};
use tokio::{sync::Semaphore, time::Instant};

struct Reviewer {
    calls: Mutex<Vec<String>>,
    entered: Semaphore,
    release: Semaphore,
}

impl Reviewer {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::default(),
            entered: Semaphore::new(0),
            release: Semaphore::new(0),
        })
    }

    async fn entered(&self) {
        tokio::time::timeout(Duration::from_secs(3), self.entered.acquire())
            .await
            .unwrap()
            .unwrap()
            .forget();
    }
}

#[async_trait]
impl TextSafety for Reviewer {
    async fn check(
        &self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        scene: TextScene,
        text: &str,
        _deadline: Instant,
    ) -> TextVerdict {
        assert_eq!(scene, TextScene::Profile);
        assert_eq!(app.id(), actor.app_id());
        app.open_id_for_actor(db, actor).await.unwrap();
        self.calls.lock().unwrap().push(text.to_owned());
        match text {
            "拒审" => TextVerdict::Rejected,
            "不可用" => TextVerdict::Unavailable,
            "超时" => std::future::pending().await,
            "在途" => {
                self.entered.add_permits(1);
                self.release.acquire().await.unwrap().forget();
                TextVerdict::Pass
            }
            _ => TextVerdict::Pass,
        }
    }
}

fn server(boot: loco_rs::boot::BootResult) -> TestServer {
    TestServer::builder()
        .mock_transport()
        .build(boot.router.unwrap())
        .unwrap()
}

async fn wire(
    srv: &TestServer,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
    confirm: bool,
    status: u16,
) -> Value {
    let mut request = srv.method(method.clone(), &format!("/api/v1/apps/{path}"));
    if let Some(token) = token {
        request = request.add_header(
            header::AUTHORIZATION,
            format!("Bearer {token}")
                .parse::<axum::http::HeaderValue>()
                .unwrap(),
        );
    }
    if let Some(body) = body {
        request = request.json(&body);
    }
    if confirm {
        request = request.add_header("x-confirm-erase", "profile-privacy");
    }
    let response = request.await;
    assert_eq!(response.status_code().as_u16(), status, "{method} {path}");
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert!(!response.headers()["x-request-id"].is_empty());
    assert_eq!(
        response
            .headers()
            .get(header::WWW_AUTHENTICATE)
            .map(|v| v.to_str().unwrap()),
        (status == 401).then_some("Bearer")
    );
    if method == Method::HEAD || status == 204 {
        assert!(response.as_bytes().is_empty());
        Value::Null
    } else {
        let value: Value = response.json();
        if status >= 400 {
            assert_eq!(value.as_object().unwrap().len(), 3);
            assert!(value["message"].is_string());
            assert!(value["details"].is_null());
        }
        value
    }
}

async fn login(srv: &TestServer, app: &str, code: &str) -> (String, String) {
    let response = wire(
        srv,
        Method::POST,
        &format!("{app}/platform/auth/sessions"),
        None,
        Some(json!({"code": code})),
        false,
        201,
    )
    .await;
    (
        response["token"].as_str().unwrap().into(),
        response["user"]["id"].as_str().unwrap().into(),
    )
}

async fn get(srv: &TestServer, path: &str, token: &str) -> Value {
    wire(srv, Method::GET, path, Some(token), None, false, 200).await
}

async fn grant(srv: &TestServer, app: &str, token: &str, version: &str, status: u16) {
    wire(
        srv,
        Method::POST,
        &format!("{app}/platform/privacy/consents"),
        Some(token),
        Some(json!({"purpose":"nickname", "noticeVersion":version})),
        false,
        status,
    )
    .await;
}

async fn patch(
    srv: &TestServer,
    app: &str,
    token: &str,
    rev: u64,
    text: Option<&str>,
    status: u16,
) -> Value {
    wire(
        srv,
        Method::PATCH,
        &format!("{app}/platform/profile"),
        Some(token),
        Some(json!({"expectedRevision":rev, "nickname":text})),
        false,
        status,
    )
    .await
}

async fn erase(srv: &TestServer, token: &str, confirm: bool, status: u16) {
    wire(
        srv,
        Method::DELETE,
        "a/platform/privacy/data",
        Some(token),
        None,
        confirm,
        status,
    )
    .await;
}

fn profile(revision: u64, nickname: Option<&str>) -> Value {
    json!({"revision":revision,"nickname":nickname})
}

async fn scalar(db: &DatabaseConnection, query: &str) -> i64 {
    db.query_one_raw(Statement::from_string(DbBackend::Postgres, query))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

#[tokio::test]
async fn scoped_copy_public_contract_and_fail_closed_review() {
    common::db::Scope::run(async |scope| {
        let iso = Isolation::new(scope).unwrap();
    let reviewer = Reviewer::new();
    let srv = server(
        iso.start("v2", "本应用展示昵称", Some(reviewer.clone()))
            .await
            .unwrap(),
    );
    let (a, a_user) = login(&srv, "a", "alpha").await;
    let (a_other, a_other_user) = login(&srv, "a", "beta").await;
    let (b, b_user) = login(&srv, "b", "gamma").await;
    let (off, _) = login(&srv, "off", "unconfigured").await;
    assert_ne!(a_user, a_other_user);
    assert_ne!(a_user, b_user);
    assert_eq!(
        scalar(
            &iso.db,
            "SELECT count(*) FROM miniapp_identities WHERE open_id = 'shared-synthetic-openid'"
        )
        .await,
        2
    );
    assert_eq!(
        wire(
            &srv,
            Method::GET,
            "a/platform/privacy/notice",
            None,
            None,
            false,
            200
        )
        .await,
        json!({"version":"v2","purposes":[{"id":"nickname","description":"本应用展示昵称","dataTypes":["nickname"]}]})
    );
    wire(
        &srv,
        Method::GET,
        "off/platform/profile",
        Some(&off),
        None,
        false,
        404,
    )
    .await;
    wire(
        &srv,
        Method::GET,
        "off/platform/privacy/notice",
        None,
        None,
        false,
        404,
    )
    .await;
    wire(&srv, Method::GET, "a/platform/profile", None, None, false, 401).await;
    for method in [Method::GET, Method::DELETE] {
        wire(&srv, method, "a/platform/privacy/data", None, None, true, 401).await;
    }
    wire(
        &srv,
        Method::HEAD,
        "a/platform/profile",
        Some(&a),
        None,
        false,
        200,
    )
    .await;
    wire(
        &srv,
        Method::GET,
        "b/platform/privacy/data",
        Some(&a),
        None,
        false,
        401,
    )
    .await;
    wire(
        &srv,
        Method::DELETE,
        "a/platform/privacy/data",
        Some(&b),
        None,
        true,
        401,
    )
    .await;
    assert_eq!(get(&srv, "a/platform/profile", &a).await, profile(0, None));
    assert_eq!(
        scalar(&iso.db, "SELECT count(*) FROM miniapp_profiles").await,
        0
    );

    grant(&srv, "a", &a, "v1", 409).await;
    patch(&srv, "a", &a, 0, Some("未经同意"), 409).await;
    assert!(reviewer.calls.lock().unwrap().is_empty());
    grant(&srv, "a", &a, "v2", 204).await;
    let event = scalar(&iso.db, "SELECT event_id FROM miniapp_privacy_consents").await;
    grant(&srv, "a", &a, "v2", 204).await;
    assert_eq!(
        scalar(&iso.db, "SELECT event_id FROM miniapp_privacy_consents").await,
        event
    );
    for bad in [
        json!({"expectedRevision":0}),
        json!([0, "test"]),
        json!({"expectedRevision":0,"nickname":"x","userId":a_other_user}),
        json!({"expectedRevision":0,"nickname":"x","code":"not-accepted"}),
    ] {
        wire(
            &srv,
            Method::PATCH,
            "a/platform/profile",
            Some(&a),
            Some(bad),
            false,
            422,
        )
        .await;
    }
    patch(&srv, "a", &a, 0, Some("   "), 422).await;
    patch(&srv, "a", &a, 0, Some(&"👨‍👩‍👧".repeat(41)), 422).await;
    patch(&srv, "a", &a, 9, Some("旧修订"), 409).await;
    assert!(reviewer.calls.lock().unwrap().is_empty());
    assert_eq!(
        patch(&srv, "a", &a, 0, Some("  Cafe\u{301} 👨‍👩‍👧  "), 200).await,
        profile(1, Some("Café 👨‍👩‍👧"))
    );
    assert_eq!(&*reviewer.calls.lock().unwrap(), &["Café 👨‍👩‍👧"]);
    assert_eq!(
        patch(&srv, "a", &a, 1, Some("拒审"), 422).await["code"],
        "content_rejected"
    );
    assert_eq!(
        patch(&srv, "a", &a, 1, Some("不可用"), 503).await["code"],
        "service_unavailable"
    );
    // 审核依赖完全挂死时会一直等到请求总预算，由请求层返回 408；内容仍未被写入。
    let timed_out = patch(&srv, "a", &a, 1, Some("超时"), 408).await;
    assert_eq!(timed_out["code"], "request_timeout");
    let without_reviewer = server(iso.start("v2", "本应用展示昵称", None).await.unwrap());
    patch(&without_reviewer, "a", &a, 1, Some("没有审核端口"), 503).await;
    let expected = profile(1, Some("Café 👨‍👩‍👧"));
    assert_eq!(
        get(&srv, "a/platform/privacy/data", &a).await,
        json!({"profile":expected, "consents":{"version":"v2","consents":[{"purpose":"nickname","granted":true}]}})
    );
    assert_eq!(get(&srv, "a/platform/profile", &a_other).await, profile(0, None));
    assert_eq!(get(&srv, "b/platform/profile", &b).await, profile(0, None));
    wire(
        &srv,
        Method::DELETE,
        "a/platform/privacy/consents/nickname",
        Some(&a),
        None,
        false,
        204,
    )
    .await;
    assert_eq!(
        patch(&without_reviewer, "a", &a, 1, None, 200).await,
        profile(2, None)
    );
    assert_eq!(reviewer.calls.lock().unwrap().len(), 4);
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn competing_revisions_withdrawal_regrant_erasure_and_new_notice() {
    common::db::Scope::run(async |scope| {
        let iso = Isolation::new(scope).unwrap();
    let reviewer = Reviewer::new();
    let srv = server(
        iso.start("v1", "第一版", Some(reviewer.clone()))
            .await
            .unwrap(),
    );
    let (a, _) = login(&srv, "a", "alpha").await;
    grant(&srv, "a", &a, "v1", 204).await;
    let ((), ()) = tokio::join!(
        async {
            patch(&srv, "a", &a, 0, Some("在途"), 409).await;
        },
        async {
            reviewer.entered().await;
            assert_eq!(
                patch(&srv, "a", &a, 0, Some("先成功"), 200).await,
                profile(1, Some("先成功"))
            );
            reviewer.release.add_permits(1);
        }
    );
    tokio::join!(patch(&srv, "a", &a, 1, Some("在途"), 409), async {
        reviewer.entered().await;
        for _ in 0..2 {
            wire(
                &srv,
                Method::DELETE,
                "a/platform/privacy/consents/nickname",
                Some(&a),
                None,
                false,
                204,
            )
            .await;
        }
        assert_eq!(
            get(&srv, "a/platform/privacy/consents", &a).await["consents"][0]["granted"],
            false
        );
        grant(&srv, "a", &a, "v1", 204).await;
        reviewer.release.add_permits(1);
    });
    assert_eq!(
        get(&srv, "a/platform/profile", &a).await,
        profile(1, Some("先成功"))
    );
    erase(&srv, &a, false, 422).await;
    erase(&srv, &a, true, 204).await;
    grant(&srv, "a", &a, "v1", 204).await;
    tokio::join!(patch(&srv, "a", &a, 0, Some("在途"), 409), async {
        reviewer.entered().await;
        erase(&srv, &a, true, 204).await;
        assert_eq!(
            get(&srv, "a/platform/privacy/data", &a).await,
            json!({"profile":profile(0,None),"consents":{"version":"v1","consents":[{"purpose":"nickname","granted":false}]}})
        );
        erase(&srv, &a, true, 204).await;
        assert_eq!(
            scalar(&iso.db, "SELECT count(*) FROM miniapp_privacy_erase_fences").await,
            1
        );
        assert_eq!(
            scalar(&iso.db, "SELECT count(*) FROM miniapp_privacy_consents").await,
            0
        );
        grant(&srv, "a", &a, "v1", 204).await;
        reviewer.release.add_permits(1);
    });
    assert_eq!(get(&srv, "a/platform/profile", &a).await, profile(0, None));
    assert!(iso.start("v1", "不允许同版覆盖", None).await.is_err());
    let (_, next) = tokio::join!(patch(&srv, "a", &a, 0, Some("在途"), 409), async {
        reviewer.entered().await;
        let next = server(
            iso.start("v2", "第二版", Some(reviewer.clone()))
                .await
                .unwrap(),
        );
        grant(&next, "a", &a, "v2", 204).await;
        reviewer.release.add_permits(1);
        next
    });
    assert_eq!(get(&next, "a/platform/profile", &a).await, profile(0, None));
    wire(
        &srv,
        Method::GET,
        "a/platform/privacy/notice",
        None,
        None,
        false,
        404,
    )
    .await;
    grant(&next, "a", &a, "v1", 409).await;
    wire(
        &srv,
        Method::DELETE,
        "a/platform/privacy/consents/nickname",
        Some(&a),
        None,
        false,
        204,
    )
    .await;
    assert_eq!(
        get(&next, "a/platform/privacy/consents", &a).await,
        json!({"version":"v2","consents":[{"purpose":"nickname","granted":false}]})
    );
    patch(&next, "a", &a, 0, Some("旧版同意不生效"), 409).await;
    assert_eq!(
        get(&next, "a/platform/auth/me", &a).await["user"]["id"]
            .as_str()
            .unwrap()
            .len(),
        36
    );
    grant(&next, "a", &a, "v2", 204).await;
    tokio::join!(patch(&next, "a", &a, 0, Some("在途"), 401), async {
        reviewer.entered().await;
        wire(
            &next,
            Method::DELETE,
            "a/platform/auth/sessions/current",
            Some(&a),
            None,
            false,
            204,
        )
        .await;
        reviewer.release.add_permits(1);
    });
    let (fresh, _) = login(&next, "a", "alpha").await;
    assert_eq!(get(&next, "a/platform/profile", &fresh).await, profile(0, None));
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn erase_registration_is_atomic_and_cannot_clear_other_domains() {
    common::db::Scope::run(async |scope| {
        let iso = Isolation::new(scope).unwrap();
    let reviewer = Reviewer::new();
    let boot = iso.start("v1", "昵称声明", Some(reviewer)).await.unwrap();
    let ctx = boot.app_context.clone();
    let srv = server(boot);
    let (a, _) = login(&srv, "a", "alpha").await;
    let (other, _) = login(&srv, "a", "beta").await;
    let (b, _) = login(&srv, "b", "gamma").await;
    for (app, token, nickname) in [
        ("a", &a, "甲资料"),
        ("a", &other, "乙资料"),
        ("b", &b, "丙资料"),
    ] {
        grant(&srv, app, token, "v1", 204).await;
        patch(&srv, app, token, 0, Some(nickname), 200).await;
    }
    let copy = get(&srv, "a/platform/privacy/data", &a).await;
    assert_eq!(copy["profile"], profile(1, Some("甲资料")));
    assert_eq!(copy["consents"]["consents"][0]["granted"], true);
    for method in [Method::GET, Method::DELETE] {
        let retired = srv
            .method(method, "/api/v1/apps/a/me/personal-data")
            .add_header(header::AUTHORIZATION, format!("Bearer {a}"))
            .add_header("X-Confirm-Erase", "profile-privacy")
            .await;
        assert_eq!(retired.status_code().as_u16(), 404);
        assert!(!retired.headers().contains_key(header::LOCATION));
        assert!(!retired.text().contains("甲资料"));
    }
    assert_eq!(get(&srv, "a/platform/privacy/data", &a).await, copy);
    assert_eq!(
        get(&srv, "a/platform/privacy/data", &other).await["profile"],
        profile(1, Some("乙资料"))
    );
    iso.db.execute_unprepared("INSERT INTO precision_speed_community_text_profiles(app_id, user_id, nickname)
        SELECT app_id, id, '独立社区名' FROM miniapp_identities WHERE open_id = 'shared-synthetic-openid';
        ALTER TABLE miniapp_privacy_erase_fences ADD CONSTRAINT reject_fixture CHECK (false)").await.unwrap();
    erase(&srv, &a, true, 500).await;
    assert_eq!(
        get(&srv, "a/platform/privacy/data", &a).await["profile"],
        profile(1, Some("甲资料"))
    );
    assert_eq!(
        get(&srv, "a/platform/privacy/consents", &a).await["consents"][0]["granted"],
        true
    );
    iso.db
        .execute_unprepared(
            "ALTER TABLE miniapp_privacy_erase_fences DROP CONSTRAINT reject_fixture",
        )
        .await
        .unwrap();
    erase(&srv, &a, true, 204).await;
    assert_eq!(get(&srv, "a/platform/profile", &a).await, profile(0, None));
    assert_eq!(
        get(&srv, "a/platform/profile", &other).await,
        profile(1, Some("乙资料"))
    );
    assert_eq!(
        get(&srv, "b/platform/profile", &b).await,
        profile(1, Some("丙资料"))
    );
    assert_eq!(scalar(&iso.db, "SELECT count(*) FROM precision_speed_community_text_profiles WHERE nickname = '独立社区名'").await, 2);
    assert_eq!(
        scalar(&iso.db, "SELECT count(*) FROM miniapp_sessions").await,
        3
    );
    let vars = Vars::default();
    assert!(
        App::routes(&ctx)
            .collect()
            .iter()
            .any(|route| route.uri.ends_with("/platform/privacy/data"))
    );
    MiniappPrivacyPurge.run(&ctx, &vars).await.unwrap();
    assert_eq!(
        scalar(&iso.db, "SELECT count(*) FROM miniapp_privacy_erase_fences").await,
        1
    );
    iso.db
        .execute_unprepared(
            "UPDATE miniapp_privacy_erase_fences SET expires_at = statement_timestamp()",
        )
        .await
        .unwrap();
    MiniappPrivacyPurge.run(&ctx, &vars).await.unwrap();
    assert_eq!(
        scalar(&iso.db, "SELECT count(*) FROM miniapp_privacy_erase_fences").await,
        0
    );
        Ok(())
    }).await.unwrap();
}
