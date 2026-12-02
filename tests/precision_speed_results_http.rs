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
const RESULTS_SECRET: &str = "RESULTS_DEPLOYMENT_SECRET";
const DEPLOY: &str = "5f0f4b0a-6f6b-4a8e-9f8c-2b9d0a6e7c10";
const LOGIN_CODE: &str = "results-fixture-login";

/// 合成微信：登录码直接映射固定 openid，秘密读取返回固定值。
#[derive(Default)]
struct Wechat;

impl SecretReader for Wechat {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        match name {
            RESULTS_SECRET => Ok(DEPLOY.into()),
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
        "retention_ms": 1_209_600_000,
        "max_future_skew_ms": 3_000,
        "guest_ttl_ms": 604_800_000,
        "claim_ticket_ttl_ms": 60_000,
        "receipt_ttl_ms": 300_000,
        "max_download_bps": 8_000_000_000_u64,
        "max_upload_bps": 800_000_000,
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

        // 认领是产品功能但客户端与服务端的游客凭证解析均尚未接线：
        // 如实返回 501 not_implemented，不冒充临时故障，也不冒充部署策略。
        let claim_preview = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/me/results/{}/claim-previews",
                        Uuid::new_v4()
                    ))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header("x-precision-guest-token", "synthetic")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(claim_preview.status(), 501);
        let body = body_json(claim_preview).await;
        assert_eq!(body["code"], json!("not_implemented"));
        assert_eq!(body["message"], json!("该能力尚未实现"));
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

/// 契约 1.3/4.1/4.2：榜单与匿名比较是不解析认证信息的匿名入口。
///
/// 带有效会话、坏令牌或不认识的方案都得到同一份结果，也不出现 `401`。
#[tokio::test]
async fn leaderboard_and_comparison_ignore_authorization() -> Result<()> {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let now = current_ms(&db).await;
        let router = router(db).await?;
        let (_user, token) = login(&router).await;
        let mut responses = Vec::new();
        for authorization in [
            None,
            Some(format!("Bearer {token}")),
            Some("Bearer not-a-real-token".to_string()),
            Some("PrecisionGuest synthetic".to_string()),
        ] {
            let mut leaderboard =
                Request::builder().uri(format!("/api/v1/apps/{APP}/precision-speed/leaderboard"));
            if let Some(value) = &authorization {
                leaderboard = leaderboard.header(header::AUTHORIZATION, value);
            }
            let leaderboard = router
                .clone()
                .oneshot(leaderboard.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(leaderboard.status(), 200, "{authorization:?}");
            let mut comparison = Request::builder()
                .method(Method::POST)
                .uri(format!(
                    "/api/v1/apps/{APP}/precision-speed/leaderboard/comparisons"
                ))
                .header(header::CONTENT_TYPE, "application/json");
            if let Some(value) = &authorization {
                comparison = comparison.header(header::AUTHORIZATION, value);
            }
            let comparison = router
                .clone()
                .oneshot(
                    comparison
                        .body(Body::from(
                            json!({"summary": summary_at(now - 1_000)}).to_string(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(comparison.status(), 200, "{authorization:?}");
            responses.push((
                body_json(leaderboard).await["items"].clone(),
                body_json(comparison).await,
            ));
        }
        // 与匿名完全一致：除读取快照时点外逐字段相同，不只是状态码相同。
        let (items, comparison) = responses.first().cloned().unwrap();
        for (other_items, other_comparison) in &responses[1..] {
            assert_eq!(items, *other_items);
            assert_eq!(comparison["sampleCount"], other_comparison["sampleCount"]);
            assert_eq!(
                comparison["downloadPercentile"],
                other_comparison["downloadPercentile"]
            );
            assert_eq!(
                comparison["uploadPercentile"],
                other_comparison["uploadPercentile"]
            );
        }
        Ok(())
    })
    .await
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

/// 同一份摘要加上显式声明的上报意图。
fn save_body_with(completed_at_ms: i64, intent: &str) -> Value {
    let mut body = save_body(completed_at_ms);
    body["intent"] = json!(intent);
    body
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

/// 公开预览：作者视角的当前成绩版与可发布性。
async fn preview_publication(
    router: &axum::Router,
    token: &str,
    result_id: &str,
) -> axum::response::Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/apps/{APP}/precision-speed/me/results/{result_id}/publication-preview"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}

/// 确认发布：必须带上预览读到的同一版。
async fn publish_result(
    router: &axum::Router,
    token: &str,
    result_id: &str,
    revision: &str,
) -> axum::response::Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri(format!(
                    "/api/v1/apps/{APP}/precision-speed/me/results/{result_id}/publication"
                ))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header("idempotency-key", Uuid::new_v4().to_string())
                .body(Body::from(
                    json!({"expectedPublicationRevision": revision}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap()
}

/// 撤回公开：必须带上当前成绩版。
async fn withdraw_result(
    router: &axum::Router,
    token: &str,
    result_id: &str,
    revision: &str,
) -> axum::response::Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri(format!(
                    "/api/v1/apps/{APP}/precision-speed/me/results/{result_id}/publication"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header("x-expected-publication-revision", revision)
                .header("idempotency-key", Uuid::new_v4().to_string())
                .body(Body::empty())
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

/// 公开预览从目录事实头读节点标签；夹具没有采集作业，这里补一条最小目录事实。
async fn seed_catalog_node_label(db: &DatabaseConnection, node: &str, label: &str) {
    let now = current_ms(db).await;
    let payload = json!([{"id": node, "label": label}]).to_string();
    db.execute_unprepared(&format!(
        "WITH batch AS (
            INSERT INTO precision_speed_fact_batches
                (app_id, stream, authority, wechat_app_id, generation, batch_id, fingerprint,
                 observed_at_ms, recorded_at_ms)
            VALUES ('{app}', 'catalog', 'fixture-authority', '{APP}', 1, 'fixture-catalog-1',
                    decode(repeat('00', 32), 'hex'), {now}, {now})
         ) INSERT INTO precision_speed_fact_heads (app_id, stream, generation, payload)
         VALUES ('{app}', 'catalog', 1, '{payload}'::jsonb)",
        app = app_uuid(1),
    ))
    .await
    .unwrap();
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
async fn reporting_switch_routes_are_gone() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let router = router(db).await?;
        let (_, token) = login(&router).await;

        // 上报由部署配置决定，用户开关的读写路由整体移除，不留别名。
        for (index, method) in [Method::GET, Method::PUT].into_iter().enumerate() {
            let response = router
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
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
            assert_eq!(response.status(), 404, "case: {index}");
        }
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn receipt_requires_session_and_rejects_unknown_actions() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let router = router(db).await?;
        let (_, token) = login(&router).await;
        let key = Uuid::new_v4();

        // 未认证优先于动作解析：回执查询是本人接口。
        let unauthenticated = get_receipt(&router, None, "save", &key.to_string()).await;
        assert_eq!(unauthenticated.status(), 401);
        assert_eq!(
            unauthenticated.headers()[header::WWW_AUTHENTICATE],
            "Bearer"
        );

        // 用户开关作废后 `reporting` 不再是已知动作，与未接入动作同为 422。
        for action in ["reporting", "consent-grant", "unknown"] {
            let response = get_receipt(&router, Some(&token), action, &key.to_string()).await;
            assert_eq!(response.status(), 422, "action: {action}");
            assert_eq!(
                body_json(response).await["code"],
                json!("invalid_input"),
                "action: {action}"
            );
        }

        // 键必须是规范化 UUID，与请求路径一致。
        let response = get_receipt(&router, Some(&token), "save", "not-a-uuid").await;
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
async fn deployment_switch_stops_new_reports_but_keeps_reads_deletes_and_publishing() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        // 同一专库上装配两套部署：一套接收上报，一套关停上报；差异只在部署配置。
        let accepting = router(db.clone()).await?;
        let stopped = router_with(db.clone(), json!({"reporting_enabled": false})).await?;
        let (_, token) = login(&accepting).await;
        let now = current_ms(&db).await;

        // 部署开启：保存落库，回执形状不变。
        let round = Uuid::new_v4();
        let first = save_request(&accepting, &token, round, save_body(now - 1_000)).await;
        assert_eq!(first.status(), 200);
        let saved = body_json(first).await;
        let result_id = saved["result"]["resultId"].as_str().unwrap().to_owned();
        let revision = saved["result"]["resultRevision"].as_str().unwrap().to_owned();
        assert_eq!(count_rounds(&db).await, 1);
        // 公开预览要读目录里的节点标签，补一条最小目录事实。
        seed_catalog_node_label(&db, "fixture-site-a", "夹具站点 A").await;

        // 部署关闭：新轮次只返回 `Receipt` 的 `disabled` 变体，不写任何行。
        let stopped_round = Uuid::new_v4();
        let second = save_request(&stopped, &token, stopped_round, save_body(now - 500)).await;
        assert_eq!(second.status(), 200);
        assert_eq!(
            body_json(second).await,
            json!({"outcome": "disabled", "action": "save", "key": stopped_round.to_string()})
        );
        assert_eq!(count_rounds(&db).await, 1);
        // 关停不因重试改变结论，也不为被拒轮次留下原动作。
        let retry = save_request(&stopped, &token, stopped_round, save_body(now - 500)).await;
        assert_eq!(retry.status(), 200);
        assert_eq!(
            body_json(retry).await,
            json!({"outcome": "disabled", "action": "save", "key": stopped_round.to_string()})
        );
        let receipt = get_receipt(&stopped, Some(&token), "save", &stopped_round.to_string()).await;
        assert_eq!(receipt.status(), 200);
        assert_eq!(body_json(receipt).await["outcome"], json!("unresolved"));

        // 已存数据的读、列表、公开与删除不受关停影响。
        let read = stopped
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

        let list = stopped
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
        assert_eq!(list.status(), 200);
        assert_eq!(body_json(list).await["items"].as_array().unwrap().len(), 1);

        let preview = stopped
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/me/results/{result_id}/publication-preview"
                    ))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let preview_status = preview.status();
        let preview = body_json(preview).await;
        assert_eq!(preview_status, 200, "body: {preview}");
        let publication_revision = preview["publicationRevision"].as_str().unwrap().to_owned();
        let publish = stopped
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/me/results/{result_id}/publication"
                    ))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header("idempotency-key", Uuid::new_v4().to_string())
                    .body(Body::from(
                        json!({"expectedPublicationRevision": publication_revision}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let publish_status = publish.status();
        let publish_body = body_json(publish).await;
        assert_eq!(publish_status, 200, "body: {publish_body}");

        let delete = stopped
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::DELETE)
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/me/results/{result_id}"
                    ))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header("x-expected-result-revision", revision)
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

/// `intent` 是字段不是开关：缺省 `auto`，受部署上报开关约束；`explicit` 是用户显式选择，绕过开关。
#[tokio::test]
async fn intent_splits_auto_from_explicit_under_the_deployment_switch() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let accepting = router(db.clone()).await?;
        let stopped = router_with(db.clone(), json!({"reporting_enabled": false})).await?;
        let (_, token) = login(&accepting).await;
        let now = current_ms(&db).await;

        // 缺省 `intent` 就是 `auto`：开关关闭时同样只得到 disabled，且不落库。
        let default_round = Uuid::new_v4();
        let defaulted = save_request(&stopped, &token, default_round, save_body(now - 1_000)).await;
        assert_eq!(defaulted.status(), 200);
        assert_eq!(
            body_json(defaulted).await,
            json!({"outcome": "disabled", "action": "save", "key": default_round.to_string()})
        );
        assert_eq!(count_rounds(&db).await, 0);

        // 显式写 `auto` 与缺省同结论。
        let auto_round = Uuid::new_v4();
        let auto = save_request(
            &stopped,
            &token,
            auto_round,
            save_body_with(now - 2_000, "auto"),
        )
        .await;
        assert_eq!(auto.status(), 200);
        assert_eq!(
            body_json(auto).await,
            json!({"outcome": "disabled", "action": "save", "key": auto_round.to_string()})
        );
        assert_eq!(count_rounds(&db).await, 0);

        // 被 disabled 拦下的轮次改用 `explicit` 重放必须真正写入：用户已明确选择上传。
        let replay = save_request(
            &stopped,
            &token,
            default_round,
            save_body_with(now - 1_000, "explicit"),
        )
        .await;
        let replay_status = replay.status();
        let replay = body_json(replay).await;
        assert_eq!(replay_status, 200, "body: {replay}");
        assert_eq!(replay["action"], json!("save"));
        assert_eq!(replay["key"], json!(default_round.to_string()));
        assert!(replay["result"]["resultId"].as_str().is_some());
        assert_eq!(count_rounds(&db).await, 1);

        // 开关关闭不影响新的 `explicit` 轮次。
        let explicit_round = Uuid::new_v4();
        let explicit = save_request(
            &stopped,
            &token,
            explicit_round,
            save_body_with(now - 3_000, "explicit"),
        )
        .await;
        let explicit_status = explicit.status();
        let explicit = body_json(explicit).await;
        assert_eq!(explicit_status, 200, "body: {explicit}");
        assert_eq!(explicit["key"], json!(explicit_round.to_string()));
        assert_eq!(count_rounds(&db).await, 2);

        // 开关开启时两种 `intent` 的行为一致。
        for (index, intent) in ["auto", "explicit"].into_iter().enumerate() {
            let round = Uuid::new_v4();
            let response = save_request(
                &accepting,
                &token,
                round,
                save_body_with(now - 4_000 - index as i64, intent),
            )
            .await;
            let status = response.status();
            let body = body_json(response).await;
            assert_eq!(status, 200, "{intent} body: {body}");
            assert_eq!(body["action"], json!("save"), "{intent}");
            assert_eq!(body["key"], json!(round.to_string()), "{intent}");
            assert!(body["result"]["resultId"].as_str().is_some(), "{intent}");
        }
        assert_eq!(count_rounds(&db).await, 4);
        Ok(())
    })
    .await
    .unwrap();
}

/// 未知 `intent` 是字段问题：`422 invalid_input`，`issues[]` 指向 `intent`。
#[tokio::test]
async fn unknown_intent_is_a_field_issue() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let router = router(db.clone()).await?;
        let (_, token) = login(&router).await;
        let now = current_ms(&db).await;

        let response = save_request(
            &router,
            &token,
            Uuid::new_v4(),
            save_body_with(now - 1_000, "bogus"),
        )
        .await;
        let status = response.status();
        let body = body_json(response).await;
        assert_eq!(status, 422, "body: {body}");
        assert_eq!(body["code"], json!("invalid_input"));
        assert_eq!(body["details"]["issues"][0]["field"], json!("intent"));
        assert_eq!(body["details"]["issues"][0]["reason"], json!("invalid"));
        assert_eq!(count_rounds(&db).await, 0);
        Ok(())
    })
    .await
    .unwrap();
}

/// `explicit` 只绕过部署开关，资格判定（提交窗、数值上限）一律保留。
#[tokio::test]
async fn explicit_records_still_must_be_eligible() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let stopped = router_with(db.clone(), json!({"reporting_enabled": false})).await?;
        let (_, token) = login(&stopped).await;
        let now = current_ms(&db).await;

        // 超出提交窗（= 保留期 14 天）：即使关停且显式选择，也不写入。
        let late = save_request(
            &stopped,
            &token,
            Uuid::new_v4(),
            save_body_with(now - 1_209_600_001, "explicit"),
        )
        .await;
        let late_status = late.status();
        let late = body_json(late).await;
        assert_eq!(late_status, 422, "body: {late}");
        assert_eq!(late["code"], json!("invalid_input"));
        assert_eq!(late["details"]["kind"], json!("result_ineligible"));

        // 读数超过部署上限：同样不合格。
        let mut over_cap = save_body_with(now - 1_000, "explicit");
        over_cap["summary"]["downloadBps"] = json!(8_000_000_001_u64);
        let capped = save_request(&stopped, &token, Uuid::new_v4(), over_cap).await;
        let capped_status = capped.status();
        let capped = body_json(capped).await;
        assert_eq!(capped_status, 422, "body: {capped}");
        assert_eq!(capped["code"], json!("invalid_input"));
        assert_eq!(capped["details"]["kind"], json!("result_ineligible"));

        assert_eq!(count_rounds(&db).await, 0);
        Ok(())
    })
    .await
    .unwrap();
}

/// 撤回不受任何部署开关影响：本人始终能撤回自己的公开，且真的退出公开投影。
#[tokio::test]
async fn withdraw_retires_own_publication_from_leaderboard() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let router = router(db.clone()).await?;
        let (_, token) = login(&router).await;
        let now = current_ms(&db).await;
        seed_catalog_node_label(&db, "fixture-site-a", "夹具站点 A").await;

        let saved = save_request(&router, &token, Uuid::new_v4(), save_body(now - 1_000)).await;
        assert_eq!(saved.status(), 200);
        let saved = body_json(saved).await;
        let result_id = saved["result"]["resultId"].as_str().unwrap().to_owned();

        let preview = body_json(preview_publication(&router, &token, &result_id).await).await;
        assert_eq!(
            preview["state"],
            json!("notPublished"),
            "preview: {preview}"
        );
        let preview_revision = preview["publicationRevision"].as_str().unwrap().to_owned();

        let published = publish_result(&router, &token, &result_id, &preview_revision).await;
        let published_status = published.status();
        let published = body_json(published).await;
        assert_eq!(published_status, 200, "body: {published}");
        assert_eq!(published["result"]["state"], json!("published"));
        let published_revision = published["result"]["publicationRevision"]
            .as_str()
            .unwrap()
            .to_owned();

        // 公开后榜单能读到这条，撤回必须让它退出投影。
        let listed = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/apps/{APP}/precision-speed/leaderboard"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(listed.status(), 200);
        let listed = body_json(listed).await;
        assert_eq!(
            listed["items"].as_array().unwrap().len(),
            1,
            "body: {listed}"
        );

        let withdrawn = withdraw_result(&router, &token, &result_id, &published_revision).await;
        let withdrawn_status = withdrawn.status();
        let withdrawn = body_json(withdrawn).await;
        assert_eq!(withdrawn_status, 200, "body: {withdrawn}");
        assert_eq!(withdrawn["result"]["state"], json!("withdrawn"));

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
        let leaderboard = body_json(leaderboard).await;
        assert!(
            leaderboard["items"].as_array().unwrap().is_empty(),
            "body: {leaderboard}"
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 删除入口的两类 409 与列表/榜单的坏游标：码收敛到闭集，细分只放在 `details.kind`。
#[tokio::test]
async fn conflicts_and_cursor_errors_carry_details_kind() {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let router = router(db.clone()).await?;
        let (_, token) = login(&router).await;
        let now = current_ms(&db).await;

        let saved =
            body_json(save_request(&router, &token, Uuid::new_v4(), save_body(now - 1_000)).await)
                .await;
        let result_id = saved["result"]["resultId"].as_str().unwrap().to_owned();
        let revision = saved["result"]["resultRevision"]
            .as_str()
            .unwrap()
            .to_owned();
        // 动作键必须是规范小写 UUID v4；两次删除共用同一个键才能验到幂等冲突。
        let reused_key = Uuid::new_v4().to_string();

        // 版本前置不符：409 conflict + revision_conflict。
        let stale = delete_request(
            &router,
            &token,
            &result_id,
            "not-the-revision",
            &Uuid::new_v4().to_string(),
        )
        .await;
        let status = stale.status();
        let body = body_json(stale).await;
        assert_eq!(status, 409, "body: {body}");
        assert_eq!(body["code"], json!("conflict"));
        assert_eq!(body["details"], json!({"kind": "revision_conflict"}));

        // 首次删除成功，并占下动作键。
        let removed = delete_request(&router, &token, &result_id, &revision, &reused_key).await;
        assert_eq!(removed.status(), 200);

        // 同键换前置版本：409 conflict + idempotency_conflict。
        let reused =
            delete_request(&router, &token, &result_id, "another-revision", &reused_key).await;
        let status = reused.status();
        let body = body_json(reused).await;
        assert_eq!(status, 409, "body: {body}");
        assert_eq!(body["code"], json!("conflict"));
        assert_eq!(body["details"], json!({"kind": "idempotency_conflict"}));

        // 坏游标：422 invalid_input + cursor_invalid，两个列表同一口径。
        for path in [
            format!("/api/v1/apps/{APP}/precision-speed/me/results?cursor=broken"),
            format!("/api/v1/apps/{APP}/precision-speed/leaderboard?cursor=broken"),
        ] {
            let request = Request::builder().uri(&path);
            let request = if path.contains("/me/") {
                request
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .body(Body::empty())
                    .unwrap()
            } else {
                request.body(Body::empty()).unwrap()
            };
            let response = router.clone().oneshot(request).await.unwrap();
            let status = response.status();
            let body = body_json(response).await;
            assert_eq!(status, 422, "path {path}: {body}");
            assert_eq!(body["code"], json!("invalid_input"), "path {path}");
            assert_eq!(
                body["details"],
                json!({"kind": "cursor_invalid"}),
                "path {path}"
            );
        }

        // 末页 `nextCursor` 字段存在且为 null，`asOfMs` 始终存在。
        let listed = router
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
        assert_eq!(listed.status(), 200);
        let page = body_json(listed).await;
        assert_eq!(page["items"], json!([]));
        assert!(page.as_object().unwrap().contains_key("nextCursor"));
        assert_eq!(page["nextCursor"], Value::Null);
        assert!(page["asOfMs"].as_u64().is_some());

        let board = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/apps/{APP}/precision-speed/leaderboard"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(board.status(), 200);
        let page = body_json(board).await;
        assert!(page.as_object().unwrap().contains_key("nextCursor"));
        assert_eq!(page["nextCursor"], Value::Null);
        assert!(page["asOfMs"].as_u64().is_some());
        Ok(())
    })
    .await
    .unwrap();
}

/// 删除本人成绩：必须同时带版本前置与动作键。
async fn delete_request(
    router: &axum::Router,
    token: &str,
    result_id: &str,
    revision: &str,
    key: &str,
) -> axum::response::Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri(format!(
                    "/api/v1/apps/{APP}/precision-speed/me/results/{result_id}"
                ))
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header("x-expected-result-revision", revision)
                .header("idempotency-key", key)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}

/// 契约 1.2/1.6：成绩域版本只在 `resultRevision` 与 `X-Expected-Result-Revision` 上表达。
///
/// 旧字段名与旧头都不留别名：`revision` 当作未知字段/未知头，不再参与判定。
#[tokio::test]
async fn results_version_is_named_result_revision_everywhere() -> Result<()> {
    common::Scope::run(async |scope| {
        let db = scope.db().clone();
        let router = router(db.clone()).await?;
        let (_, token) = login(&router).await;
        let now = current_ms(&db).await;
        let round = Uuid::new_v4();
        let saved =
            body_json(save_request(&router, &token, round, save_body(now - 1_000)).await).await;
        let receipt = &saved["result"];
        let revision = receipt["resultRevision"].as_str().unwrap().to_owned();
        assert!(receipt.get("revision").is_none(), "回执不得再有裸 revision");

        let result_id = receipt["resultId"].as_str().unwrap().to_owned();
        let listed = body_json(
            router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/v1/apps/{APP}/precision-speed/me/results"))
                        .header(header::AUTHORIZATION, format!("Bearer {token}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        let item = &listed["items"][0];
        assert_eq!(item["resultRevision"], json!(revision));
        assert!(item.get("revision").is_none(), "列表项不得再有裸 revision");

        // 旧头名不再被读取：只发旧头等于没有版本前置条件，按字段问题拒绝。
        let legacy_header = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::DELETE)
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/me/results/{result_id}"
                    ))
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header("x-expected-revision", &revision)
                    .header("idempotency-key", Uuid::new_v4().to_string())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(legacy_header.status(), 422);

        let removed = delete_request(
            &router,
            &token,
            &result_id,
            &revision,
            &Uuid::new_v4().to_string(),
        )
        .await;
        assert_eq!(removed.status(), 200);
        // 删除是私读投影退出：行仍在，私读与列表都不再返回它。
        let after = body_json(
            router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/api/v1/apps/{APP}/precision-speed/me/results"))
                        .header(header::AUTHORIZATION, format!("Bearer {token}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(after["items"], json!([]));
        Ok(())
    })
    .await
}
