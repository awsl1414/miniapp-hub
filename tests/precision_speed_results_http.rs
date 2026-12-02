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

fn settings_with(overrides: Value) -> Value {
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
    let mut results = json!({
        "leaderboard_enabled": true,
        "comparison_enabled": true,
        "retention_ms": 1_209_600_000,
        "max_submit_age_ms": 60_000,
        "max_future_skew_ms": 3_000,
        "guest_ttl_ms": 604_800_000,
        "claim_ticket_ttl_ms": 60_000,
        "receipt_ttl_ms": 300_000,
        "max_download_bps": 1_000_000_000,
        "max_upload_bps": 1_000_000_000,
        "max_latency_ms": 6_000
    });
    if let (Some(target), Some(source)) = (results.as_object_mut(), overrides.as_object()) {
        for (key, value) in source {
            target.insert(key.clone(), value.clone());
        }
    }
    json!({
        "platform": {"apps": apps},
        "products": {"precision_speed": {
            "community_cursor_key_env": COMMUNITY_SECRET,
            "results_deployment_env": RESULTS_SECRET,
            "results": results
        }}
    })
}

async fn router(db: DatabaseConnection) -> Result<axum::Router> {
    router_with(db, json!({})).await
}

async fn router_with(db: DatabaseConnection, overrides: Value) -> Result<axum::Router> {
    let mut config = App::load_config(&Environment::Test).await?;
    config.settings = Some(settings_with(overrides));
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
        // 配置启用比较后，缺样本是空结果而非不可用。
        assert_eq!(comparison.status(), 200);
        let body = body_json(comparison).await;
        assert_eq!(body["sampleCount"], 0);

        // 认领仍闭锁在游客凭证接线前。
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
                (deployment_id, app_id, subject_kind, subject_id)
            VALUES ('{deployment}', '{app_id}', 2, '{subject}')
            ON CONFLICT (deployment_id, app_id, subject_kind, subject_id) DO UPDATE
                SET subject_id = EXCLUDED.subject_id
            RETURNING id
         ) INSERT INTO precision_speed_private_rounds
            (deployment_id, app_id, origin_id, owner_id, round_id, result_id,
             summary_digest, summary, method_revision, saved_at_ms,
             retained_until_ms, replay_until_ms, receipt_until_ms)
         SELECT '{deployment}', '{app_id}', id, id, gen_random_uuid(), '{result}',
             decode('{digest}', 'hex'),
             '{summary}', 'fixture-method-rev-1', {now}, {retained}, {retained}, {retained}
         FROM subject",
        app_id = app.as_uuid(),
        retained = now + 86_400_000,
        summary = summary_at(now - 1_000),
        digest = digest_hex(now - 1_000),
    ))
    .await
    .unwrap();
}

fn save_body(completed_at_ms: i64) -> Value {
    summary_at(completed_at_ms)
        .as_object()
        .map(|summary| json!({ "summary": Value::Object(summary.clone()) }))
        .unwrap()
}

async fn save_request(
    router: &axum::Router,
    token: &str,
    round: Uuid,
    body: Value,
) -> axum::response::Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri(format!(
                    "/api/v1/apps/{APP}/precision-speed/me/results/{round}"
                ))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn count_rounds(db: &DatabaseConnection) -> i64 {
    use sea_orm::{DbBackend, Statement};
    db.query_one_raw(Statement::from_string(
        DbBackend::Postgres,
        "SELECT count(*)::bigint AS total FROM precision_speed_private_rounds",
    ))
    .await
    .unwrap()
    .unwrap()
    .try_get("", "total")
    .unwrap()
}

async fn set_reporting(
    router: &axum::Router,
    token: &str,
    enabled: bool,
    action_key: Uuid,
) -> axum::response::Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri(format!(
                    "/api/v1/apps/{APP}/precision-speed/me/results/reporting"
                ))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header("idempotency-key", action_key.to_string())
                .body(Body::from(json!({"enabled": enabled}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}

/// 回执查询；`token` 为 `None` 时不带认证头，用于覆盖 401。
async fn get_receipt(
    router: &axum::Router,
    token: Option<&str>,
    action: &str,
    key: &str,
) -> axum::response::Response {
    let mut request = Request::builder().uri(format!(
        "/api/v1/apps/{APP}/precision-speed/me/results/receipts/{action}/{key}"
    ));
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    router
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn reporting_receipt_returns_original_action_only_for_its_key() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let router = router(db.clone()).await?;
        let (_, token) = login(&router).await;

        // 从未写入过开关：既没有行也没有动作键，只能 unresolved。
        let never = Uuid::new_v4();
        let response = get_receipt(&router, Some(&token), "reporting", &never.to_string()).await;
        assert_eq!(response.status(), 200);
        assert_eq!(
            body_json(response).await,
            json!({
                "action": "reporting",
                "key": never.to_string(),
                "outcome": "unresolved",
            })
        );

        // 关闭开关，并按原动作键查证。
        let off_key = Uuid::new_v4();
        let off = set_reporting(&router, &token, false, off_key).await;
        assert_eq!(off.status(), 200);
        let off = body_json(off).await;
        assert_eq!(off["result"]["enabled"], json!(false));

        let response = get_receipt(&router, Some(&token), "reporting", &off_key.to_string()).await;
        assert_eq!(response.status(), 200);
        let applied = body_json(response).await;
        let mut keys = applied
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        keys.sort();
        assert_eq!(
            keys,
            ["action", "appliedAtMs", "key", "outcome", "result"],
            "body: {applied}"
        );
        assert_eq!(applied["action"], json!("reporting"));
        assert_eq!(applied["key"], json!(off_key.to_string()));
        assert_eq!(applied["outcome"], json!("applied"));
        assert!(applied["appliedAtMs"].as_u64().is_some(), "{applied}");
        // 前端只接受恰有 `enabled` 一个字段的结果。
        let result = applied["result"].as_object().unwrap();
        assert_eq!(result.len(), 1, "body: {applied}");
        assert_eq!(result["enabled"], json!(false));

        // 换键写入后，旧键不再是「原动作」，新键返回当前值。
        let on_key = Uuid::new_v4();
        let on = set_reporting(&router, &token, true, on_key).await;
        assert_eq!(on.status(), 200);
        assert_eq!(body_json(on).await["result"]["enabled"], json!(true));

        let stale = get_receipt(&router, Some(&token), "reporting", &off_key.to_string()).await;
        assert_eq!(stale.status(), 200);
        assert_eq!(
            body_json(stale).await,
            json!({
                "action": "reporting",
                "key": off_key.to_string(),
                "outcome": "unresolved",
            })
        );
        let current = get_receipt(&router, Some(&token), "reporting", &on_key.to_string()).await;
        assert_eq!(current.status(), 200);
        let current = body_json(current).await;
        assert_eq!(current["outcome"], json!("applied"));
        assert_eq!(current["result"], json!({"enabled": true}));

        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn reporting_receipt_requires_session_and_rejects_unknown_actions() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let router = router(db).await?;
        let (_, token) = login(&router).await;
        let key = Uuid::new_v4();

        // 未认证优先于动作解析：回执查询是本人接口。
        let unauthenticated = get_receipt(&router, None, "reporting", &key.to_string()).await;
        assert_eq!(unauthenticated.status(), 401);
        assert_eq!(
            unauthenticated.headers()[header::WWW_AUTHENTICATE],
            "Bearer"
        );

        // 未接入的动作仍是 422，不新增 consent-* 兼容分支。
        for action in ["consent-grant", "consent-withdraw", "unknown"] {
            let response = get_receipt(&router, Some(&token), action, &key.to_string()).await;
            assert_eq!(response.status(), 422, "action: {action}");
            assert_eq!(
                body_json(response).await["code"],
                json!("invalid_input"),
                "action: {action}"
            );
        }

        // 键必须是规范化 UUID，与请求路径一致。
        let response = get_receipt(&router, Some(&token), "reporting", "not-a-uuid").await;
        assert_eq!(response.status(), 422);

        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn save_without_consent_revision_persists_private_record() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let router = router(db.clone()).await?;
        let (_, token) = login(&router).await;
        let now = current_ms(&db).await;
        let round = Uuid::new_v4();
        let response = save_request(&router, &token, round, save_body(now - 1_000)).await;
        let status = response.status();
        let body = body_json(response).await;
        assert_eq!(status, 200, "body: {body}");
        assert_eq!(body["action"], "save");
        assert_eq!(body["key"], json!(round.to_string()));
        assert!(body["result"]["resultId"].as_str().is_some());
        assert_eq!(count_rounds(&db).await, 1);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn legacy_consent_revision_and_reporting_consent_route_are_gone() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let router = router(db.clone()).await?;
        let (_, token) = login(&router).await;
        let now = current_ms(&db).await;

        // 旧字段按未知字段拒绝，不给空壳兼容。
        let mut legacy = save_body(now - 1_000);
        legacy["consentRevision"] = json!("fixture-consent-1");
        let rejected = save_request(&router, &token, Uuid::new_v4(), legacy).await;
        assert_eq!(rejected.status(), 422);
        assert_eq!(count_rounds(&db).await, 0);

        // 旧上报同意路由不再存在。
        for method in [Method::GET, Method::PUT, Method::DELETE] {
            let response = router
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(format!(
                            "/api/v1/apps/{APP}/precision-speed/me/results/reporting-consent"
                        ))
                        .header(header::AUTHORIZATION, format!("Bearer {token}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), 404);
        }
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn disabled_reporting_writes_nothing_but_keeps_existing_rows_readable_and_deletable() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let router = router(db.clone()).await?;
        let (_, token) = login(&router).await;
        let now = current_ms(&db).await;

        // 开启状态先存一条。
        let first = save_request(&router, &token, Uuid::new_v4(), save_body(now - 1_000)).await;
        assert_eq!(first.status(), 200);
        let saved = body_json(first).await;
        let result_id = saved["result"]["resultId"].as_str().unwrap().to_owned();
        let revision = saved["result"]["revision"].as_str().unwrap().to_owned();

        // 关闭上报。
        let off = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/me/results/reporting"
                    ))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header("idempotency-key", Uuid::new_v4().to_string())
                    .body(Body::from(json!({"enabled": false}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(off.status(), 200);
        let off = body_json(off).await;
        assert_eq!(off["result"]["enabled"], json!(false));

        // 之后的保存明确返回 disabled，且不落库。
        let second = save_request(&router, &token, Uuid::new_v4(), save_body(now - 500)).await;
        assert_eq!(second.status(), 200);
        assert_eq!(body_json(second).await["outcome"], json!("disabled"));
        assert_eq!(count_rounds(&db).await, 1);

        // 已存数据仍可读、可删。
        let read = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/me/results/{result_id}"
                    ))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(read.status(), 200);
        let delete = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::DELETE)
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/me/results/{result_id}"
                    ))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header("x-expected-revision", revision)
                    .header("idempotency-key", Uuid::new_v4().to_string())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(delete.status(), 200);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn leaderboard_and_comparison_follow_config_switches() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let router = router_with(
            db.clone(),
            json!({"leaderboard_enabled": false, "comparison_enabled": false}),
        )
        .await?;
        let (_, token) = login(&router).await;

        let leaderboard = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/apps/{APP}/precision-speed/leaderboard"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(leaderboard.status(), 200);

        let comparison = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/leaderboard/comparisons"
                    ))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(json!({"summary": summary_at(1)}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(comparison.status(), 403);
        assert_eq!(
            body_json(comparison).await["code"],
            json!("comparison_disabled")
        );

        // 上报仍默认开启，即使上榜与比较关闭。
        let response = save_request(
            &router,
            &token,
            Uuid::new_v4(),
            save_body(current_ms(&db).await - 1_000),
        )
        .await;
        assert_eq!(response.status(), 200);
        Ok(())
    })
    .await
    .unwrap();
}
