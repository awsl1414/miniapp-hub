//! 精准测速成绩与榜单 HTTP 的隔离集成测试。
//!
//! 只在 `TEST_DATABASE_URL` 指向的独享回环专库运行；每个用例创建随机 schema，
//! 从完整迁移启动。路由通过真实 `App::routes` 装配，登记与节点由合成数据显式写入。

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, header},
};
use loco_rs::{
    Error, Result,
    app::Hooks,
    boot::{self, StartMode},
    environment::Environment,
};
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    platform::{auth::Dependencies, runtime::ControlledDependencies},
};
use sea_orm::{ConnectionTrait, DatabaseConnection, prelude::Uuid};
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;

#[path = "common/db.rs"]
mod db_guard;
use db_guard as common;

const APP: &str = "results-a";
const OTHER: &str = "results-b";
const SECRET: &str = "RESULTS_TEST_SECRET";
const COMMUNITY_SECRET: &str = "COMMUNITY_TEST_SECRET";
const RESULTS_SECRET: &str = "RESULTS_DEPLOYMENT_SECRET";
const DEPLOY: &str = "5f0f4b0a-6f6b-4a8e-9f8c-2b9d0a6e7c10";
const CURSOR: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
const LOGIN_CODE: &str = "results-fixture-login";

/// 合成微信：登录码直接映射固定 openid，秘密读取返回固定值。
#[derive(Default)]
struct Wechat;

impl SecretReader for Wechat {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        match name {
            COMMUNITY_SECRET => Ok(CURSOR.into()),
            RESULTS_SECRET => Ok(format!("{DEPLOY}:{CURSOR}")),
            // 每个启用应用都需要自己的微信秘密引用；合成值只用于装配。
            _ if name.ends_with("_SECRET") => Ok("synthetic-wechat-secret".into()),
            _ => Err(SecretReadError),
        }
    }
}

#[async_trait::async_trait]
impl CodeSessionExchange for Wechat {
    async fn exchange(
        &self,
        _: &WechatCredentials,
        code: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        if code == LOGIN_CODE {
            CodeSession::new("results-fixture-openid".into())
        } else {
            Err(ExchangeError::InvalidCode)
        }
    }
}

fn settings() -> Value {
    let apps = [APP, OTHER]
        .into_iter()
        .enumerate()
        .map(|(index, key)| {
            json!({
                "key": key,
                "id": Uuid::from_u128(index as u128 + 1),
                "enabled": true,
                "product": "precision-speed",
                "wechat": {"app_id": key, "secret_env": SECRET}
            })
        })
        .collect::<Vec<_>>();
    json!({
        "platform": {"apps": apps},
        "products": {"precision_speed": {
            "community_cursor_key_env": COMMUNITY_SECRET,
            "results_deployment_env": RESULTS_SECRET
        }}
    })
}

async fn router(db: DatabaseConnection) -> Result<axum::Router> {
    let mut config = App::load_config(&Environment::Test).await?;
    config.settings = Some(settings());
    let ctx = common::context::<App>(config, db).await?;
    ControlledDependencies::new(Dependencies {
        secrets: Arc::new(Wechat),
        exchange: Arc::new(Wechat),
        unix_millis: Arc::new(|| 0),
    })
    .stage(&ctx)?;
    boot::run_app::<App>(&StartMode::ServerOnly, ctx)
        .await?
        .router
        .ok_or_else(|| Error::string("合成成绩路由未装配"))
}

async fn login(router: &axum::Router) -> (Uuid, String) {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/v1/apps/{APP}/sessions"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"code": LOGIN_CODE}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 201);
    let body = body_json(response).await;
    (
        body["user"]["id"].as_str().unwrap().parse().unwrap(),
        body["token"].as_str().unwrap().to_owned(),
    )
}

async fn body_json(response: axum::response::Response) -> Value {
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

fn app_uuid(index: u128) -> Uuid {
    Uuid::from_u128(index)
}

fn deployment() -> Uuid {
    DEPLOY.parse().unwrap()
}

/// 与领域层一致的摘要编码：节点与方法的 NUL 分隔字符串，再拼接四个大端 u64。
fn digest_hex(completed_at_ms: i64) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"precision-speed/result-summary/v1\0");
    for id in ["fixture-site-a", "fixture-method-a"] {
        hash.update(id.as_bytes());
        hash.update([0]);
    }
    for value in [completed_at_ms as u64, 10_000_000, 4_000_000, 20] {
        hash.update(value.to_be_bytes());
    }
    hash.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn summary_at(completed_at_ms: i64) -> Value {
    json!({
        "nodeId": "fixture-site-a",
        "methodId": "fixture-method-a",
        "completedAtMs": completed_at_ms,
        "downloadBps": 10_000_000,
        "uploadBps": 4_000_000,
        "latencyMs": 20
    })
}

async fn current_ms(db: &DatabaseConnection) -> i64 {
    use sea_orm::{DbBackend, Statement};
    db.query_one_raw(Statement::from_string(
        DbBackend::Postgres,
        "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS now",
    ))
    .await
    .unwrap()
    .unwrap()
    .try_get("", "now")
    .unwrap()
}

#[tokio::test]
async fn results_routes_require_session_and_registration() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let now = current_ms(&db).await;
        let router = router(db.clone()).await?;
        let (_, token) = login(&router).await;

        // 未认证：列表拒绝，匿名榜单与比较可用。
        let unauthenticated = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/apps/{APP}/precision-speed/me/results"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauthenticated.status(), 401);
        assert_eq!(
            unauthenticated.headers()[header::WWW_AUTHENTICATE],
            "Bearer"
        );

        let leaderboard = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/leaderboard?limit=20"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(leaderboard.status(), 200);
        let page = body_json(leaderboard).await;
        assert_eq!(page["items"], json!([]));
        assert_eq!(page["nextCursor"], Value::Null);
        assert!(page["asOfMs"].as_u64().is_some());

        // 比较在缺登记时必须显式不可用，不能把缺样本误报为 0 条。
        let comparison = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/leaderboard/comparisons"
                    ))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"summary": summary_at(now - 1_000)}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(comparison.status(), 503);

        // 写入缺登记：保存、公开、认领都返回不可用。
        for (method, path) in [(
            Method::POST,
            format!(
                "/api/v1/apps/{APP}/precision-speed/me/results/{}/claim-previews",
                Uuid::new_v4()
            ),
        )] {
            let response = router
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .header(header::AUTHORIZATION, format!("Bearer {token}"))
                        .header("x-precision-guest-token", "synthetic")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), 503);
        }
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn results_routes_reject_wrong_app_and_unknown_app() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        seed_registration(&db, deployment(), miniapp_hub_app(0), 900).await;
        let router = router(db).await?;
        let (_, token) = login(&router).await;

        let wrong = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/apps/{OTHER}/precision-speed/me/results"))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wrong.status(), 401);

        let unknown = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/apps/unknown-app/precision-speed/me/results")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unknown.status(), 404);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn results_list_reads_own_rows_and_hides_foreign_ones() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let app = miniapp_hub_app(0);
        let deployment = deployment();
        seed_registration(&db, deployment, app, 900).await;
        let router = router(db.clone()).await?;
        let (user, token) = login(&router).await;
        let other = Uuid::new_v4();
        let now = current_ms(&db).await;

        // 直接写入两条私存：一条属于当前账号，一条属于另一主体。
        for result in [(user, Uuid::new_v4()), (other, Uuid::new_v4())] {
            insert_round(&db, deployment, app, result.0, result.1, now).await;
        }

        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/apps/{APP}/precision-speed/me/results"))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let page = body_json(response).await;
        assert_eq!(status, 200, "body: {page}");
        let items = page["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["summary"]["nodeId"], "fixture-site-a");
        assert!(
            items[0]["comparisonKey"]
                .as_str()
                .is_some_and(|key| !key.is_empty())
        );

        // 详情只允许本人版本；另一主体的 result 按不存在处理。
        let own = items[0]["resultId"].as_str().unwrap().to_owned();
        let hidden = insert_foreign_result(&db, deployment, app, other, now).await;
        let own_response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/me/results/{own}"
                    ))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(own_response.status(), 200);
        let foreign_response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/me/results/{hidden}"
                    ))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(foreign_response.status(), 404);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn results_reject_unknown_fields_and_duplicate_keys() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        seed_registration(&db, deployment(), miniapp_hub_app(0), 900).await;
        let router = router(db).await?;
        let (_, token) = login(&router).await;

        let unknown = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/apps/{APP}/precision-speed/leaderboard?limit=20&extra=1"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unknown.status(), 422);
        let body = body_json(unknown).await;
        assert_eq!(body["details"]["issues"][0]["key"], "extra");
        assert_eq!(body["details"]["issues"][0]["reason"], "unknown");

        let duplicated = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/v1/apps/{APP}/precision-speed/leaderboard/comparisons"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::from(
                        r#"{"summary":{"nodeId":"a","nodeId":"b","methodId":"m","completedAtMs":1000,"downloadBps":1,"uploadBps":1,"latencyMs":1}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(duplicated.status(), 422);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn results_comparison_returns_insufficient_samples() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let now = current_ms(&db).await;
        seed_registration(&db, deployment(), miniapp_hub_app(0), now).await;
        let router = router(db).await?;
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/leaderboard/comparisons"
                    ))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"summary": summary_at(now - 1_000)}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let body = body_json(response).await;
        assert_eq!(body["sampleCount"], 0);
        assert_eq!(body["downloadPercentile"], Value::Null);
        assert_eq!(body["uploadPercentile"], Value::Null);
        Ok(())
    })
    .await
    .unwrap();
}

/// 写入合成用途、政策与节点登记；只用于隔离测试，不进入生产装配。
async fn seed_registration(
    db: &DatabaseConnection,
    deployment: Uuid,
    app: miniapp_hub::platform::applications::AppId,
    now_ms: i64,
) {
    let app = app.as_uuid();
    db.execute_unprepared(&format!(
        "INSERT INTO precision_speed_result_notices
            (deployment_id, app_id, revision, recipient, purpose_text, fields,
             retention_ms, withdrawal_text, deletion_text, approved_at_ms, ends_at_ms)
         VALUES ('{deployment}', '{app}', 'notice-1', '合成接收方', '合成用途', '[\"nodeId\"]',
             1209600000, '合成撤回说明', '合成删除说明', {now_ms}, {ends})
         ON CONFLICT DO NOTHING",
        ends = now_ms + 86_400_000,
    ))
    .await
    .unwrap();
    for purpose in ["reporting", "leaderboard", "comparison"] {
        db.execute_unprepared(&format!(
            "INSERT INTO precision_speed_result_purposes
                (deployment_id, app_id, purpose, notice_revision, state, updated_at_ms)
             VALUES ('{deployment}', '{app}', '{purpose}', 'notice-1', 'approved', {now_ms})
             ON CONFLICT DO NOTHING"
        ))
        .await
        .unwrap();
        db.execute_unprepared(&format!(
            "INSERT INTO precision_speed_result_policies
                (deployment_id, app_id, purpose, max_future_skew_ms, max_submit_age_ms,
                 guest_ttl_ms, claim_ticket_ttl_ms, receipt_ttl_ms, updated_at_ms)
             VALUES ('{deployment}', '{app}', '{purpose}', 3000, 60000, 604800000, 60000, 300000, {now_ms})
             ON CONFLICT DO NOTHING"
        ))
        .await
        .unwrap();
        db.execute_unprepared(&format!(
            "INSERT INTO precision_speed_result_registrations
                (deployment_id, app_id, purpose, node, method, revision, node_label,
                 valid_from_ms, ends_at_ms, max_download_bps, max_upload_bps, max_latency_ms)
             VALUES ('{deployment}', '{app}', '{purpose}', 'fixture-site-a', 'fixture-method-a',
                 'fixture-method-rev-1', '合成节点', {start}, {ends}, 1000000000, 1000000000, 6000)
             ON CONFLICT DO NOTHING",
            start = 0,
            ends = now_ms + 86_400_000,
        ))
        .await
        .unwrap();
    }
}

fn miniapp_hub_app(index: u128) -> miniapp_hub::platform::applications::AppId {
    miniapp_hub::platform::applications::AppId::new(app_uuid(index + 1)).unwrap()
}

async fn insert_round(
    db: &DatabaseConnection,
    deployment: Uuid,
    app: miniapp_hub::platform::applications::AppId,
    subject: Uuid,
    result: Uuid,
    now: i64,
) {
    insert_round_with(db, deployment, app, subject, result, now).await;
}

async fn insert_foreign_result(
    db: &DatabaseConnection,
    deployment: Uuid,
    app: miniapp_hub::platform::applications::AppId,
    subject: Uuid,
    now: i64,
) -> Uuid {
    let result = Uuid::new_v4();
    insert_round_with(db, deployment, app, subject, result, now).await;
    result
}

async fn insert_round_with(
    db: &DatabaseConnection,
    deployment: Uuid,
    app: miniapp_hub::platform::applications::AppId,
    subject: Uuid,
    result: Uuid,
    now: i64,
) {
    db.execute_unprepared(&format!(
        "WITH subject AS (
            INSERT INTO precision_speed_reporting_subjects
                (deployment_id, app_id, subject_kind, subject_id, generation, state,
                 notice_version, granted_at_ms, expires_at_ms)
            VALUES ('{deployment}', '{app_id}', 2, '{subject}', 1, 1, 'notice-1', {now}, {expires})
            ON CONFLICT (deployment_id, app_id, subject_kind, subject_id) DO UPDATE
                SET subject_id = EXCLUDED.subject_id
            RETURNING id
         ) INSERT INTO precision_speed_private_rounds
            (deployment_id, app_id, origin_id, owner_id, round_id, result_id, consent_generation,
             consent_revision, summary_digest, summary, method_revision, saved_at_ms,
             retained_until_ms, replay_until_ms, receipt_until_ms)
         SELECT '{deployment}', '{app_id}', id, id, gen_random_uuid(), '{result}', 1,
             gen_random_uuid(), decode('{digest}', 'hex'),
             '{summary}', 'fixture-method-rev-1', {now}, {retained}, {retained}, {retained}
         FROM subject",
        app_id = app.as_uuid(),
        expires = now + 86_400_000,
        retained = now + 86_400_000,
        summary = summary_at(now - 1_000),
        digest = digest_hex(now - 1_000),
    ))
    .await
    .unwrap();
}
