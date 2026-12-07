//! 社区配图预留的 HTTP 状态码：首次签发 `201`，可复用原批次的重放 `200`。
//!
//! 只在 `TEST_DATABASE_URL` 指向的独享回环专库运行；本地存储指向临时目录，
//! 因此预留、上传与封存全程不依赖外部对象存储。

mod common;

use std::sync::Arc;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use loco_rs::{
    Error, Result,
    app::Hooks,
    boot::{self, StartMode},
    config::{LocalStorageConfig, StorageConfig},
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
use sea_orm::DatabaseConnection;
use serde_json::{Value, json};
use tower::ServiceExt;

const APP: &str = "reserve-fixture";
const SECRET: &str = "RESERVE_FIXTURE_SECRET";
const LOGIN_CODE: &str = "reserve-login";
const DRAFT: &str = "reserve-draft";
const JPEG: &[u8] = include_bytes!("fixtures/miniapp_private_files_f1/images/progressive.jpg");

/// 合成微信：登录码固定，秘密读取返回合成值。
#[derive(Default)]
struct Wechat;

impl SecretReader for Wechat {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        (name == SECRET)
            .then(|| "synthetic".into())
            .ok_or(SecretReadError)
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
            CodeSession::new("reserve-fixture-openid".into())
        } else {
            Err(ExchangeError::InvalidCode)
        }
    }
}

struct Fixture {
    router: Router,
    /// 合成时钟：与数据库 `clock_timestamp()` 对齐，否则动作窗校验会把请求当成未来时间。
    now: u64,
    // 临时目录必须活到用例结束，否则对象文件会在封存前被清掉。
    _root: tempfile::TempDir,
}

async fn db_now(db: &DatabaseConnection) -> u64 {
    use sea_orm::{ConnectionTrait, DbBackend, Statement};
    let value: i64 = db
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS now",
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "now")
        .unwrap();
    value as u64
}

async fn start(db: DatabaseConnection) -> Result<Fixture> {
    let now = db_now(&db).await;
    let root = tempfile::tempdir()?;
    let mut config = App::load_config(&Environment::Test).await?;
    config.database.enable_logging = false;
    config.storage = StorageConfig::Local(LocalStorageConfig {
        path: Some(root.path().to_string_lossy().into_owned()),
    });
    config.settings = Some(json!({
        "platform": {
            "apps": [{
                "key": APP,
                "id": "1b3b0f4e-2f3e-4f5a-9c1d-0a6e7c10a1b2",
                "enabled": true,
                "product": "precision-speed",
                "wechat": {"app_id": "reserve-fixture-appid", "secret_env": SECRET}
            }],
            "private_files": {"enabled": true}
        },
        "products": {"precision_speed": {"candidates": {"download_source": "node"}}}
    }));
    let ctx = common::db::context::<App>(config, db)
        .await
        .map_err(|_| Error::string("预留用例上下文初始化失败"))?;
    ControlledDependencies::new(Dependencies {
        secrets: Arc::new(Wechat),
        exchange: Arc::new(Wechat),
        unix_millis: Arc::new(move || now),
    })
    .stage(&ctx)?;
    let router = boot::run_app::<App>(&StartMode::ServerOnly, ctx)
        .await?
        .router
        .ok_or_else(|| Error::string("合成社区路由未装配"))?;
    Ok(Fixture {
        router,
        now,
        _root: root,
    })
}

async fn login(router: &Router) -> String {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/apps/{APP}/platform/auth/sessions"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"code": LOGIN_CODE}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    body_json(response).await["token"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn body_json(response: axum::response::Response) -> Value {
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

/// 预留请求：同键同摘要才是重放，所以动作头也必须一致。
fn reserve_request(token: &str, key: &str, now: u64) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(format!(
            "/api/v1/apps/{APP}/precision-speed/community/me/drafts/{DRAFT}/image-reservations"
        ))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header("Idempotency-Key", common::action::action_key(key))
        .header("X-Mutation-Started-At-Ms", now.to_string())
        .body(Body::from(
            json!({"images": [{"localImageId": "a", "sizeBytes": 65536, "mime": "image/jpeg"}]})
                .to_string(),
        ))
        .unwrap()
}

fn multipart(grant: &str) -> Vec<u8> {
    let mut body = format!(
        "--f1\r\nContent-Disposition: form-data; name=\"uploadGrant\"\r\n\r\n{grant}\r\n\
         --f1\r\nContent-Disposition: form-data; name=\"file\"; filename=\"photo.jpg\"\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(JPEG);
    body.extend_from_slice(b"\r\n--f1--\r\n");
    body
}

async fn complete(router: &Router, token: &str, image: &str, now: u64) -> StatusCode {
    router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/v1/apps/{APP}/precision-speed/community/me/drafts/{DRAFT}/image-reservations/{image}/completion"
                ))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header("Idempotency-Key", common::action::action_key("reserve-complete"))
                .header("X-Mutation-Started-At-Ms", now.to_string())
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn first_issuance_is_created_and_sealed_replay_is_ok() {
    common::db::Scope::run(async |scope| {
        let fixture = start(scope.db().clone()).await?;
        let router = &fixture.router;
        let token = login(router).await;

        // 首次签发：201，并给出同应用可信上传地址与表单字段。
        let first = router
            .clone()
            .oneshot(reserve_request(&token, "reserve-first", fixture.now))
            .await
            .unwrap();
        let status = first.status();
        let slots = body_json(first).await;
        assert_eq!(status, StatusCode::CREATED, "body: {slots}");
        let slot = &slots["slots"][0];
        assert_eq!(slot["localImageId"], json!("a"));
        assert_eq!(slot["uploaded"], json!(false));
        let image = slot["imageId"].as_str().unwrap().to_owned();
        let upload_url = slot["uploadUrl"].as_str().unwrap().to_owned();
        let grant = slot["formFields"]["uploadGrant"]
            .as_str()
            .unwrap()
            .to_owned();

        // 上传字节后再封存：只有全部槽就绪，原批次才可复用。
        let uploaded = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(&upload_url)
                    .header(header::CONTENT_TYPE, "multipart/form-data; boundary=f1")
                    .body(Body::from(multipart(&grant)))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(uploaded.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            complete(router, &token, &image, fixture.now).await,
            StatusCode::OK
        );

        // 同键同摘要重放：原批次可复用，回 200 且槽已封存。
        let replay = router
            .clone()
            .oneshot(reserve_request(&token, "reserve-first", fixture.now))
            .await
            .unwrap();
        let status = replay.status();
        let slots = body_json(replay).await;
        assert_eq!(status, StatusCode::OK, "body: {slots}");
        assert_eq!(slots["slots"][0]["imageId"], json!(image));
        assert_eq!(slots["slots"][0]["uploaded"], json!(true));
        assert!(slots["slots"][0].get("uploadUrl").is_none());
        Ok(())
    })
    .await
    .unwrap();
}

/// 请求本身不合法的配图写操作是 422 + `issues[]`，不冒充 `409 conflict`。
#[tokio::test]
async fn request_shape_errors_are_invalid_input_with_issues() {
    common::db::Scope::run(async |scope| {
        let fixture = start(scope.db().clone()).await?;
        let router = &fixture.router;
        let token = login(router).await;

        // 超过 9 张：`images` 的 length 问题。
        let too_many = json!({
            "images": (0..10)
                .map(|index| json!({"localImageId": format!("a{index}"), "sizeBytes": 65536, "mime": "image/jpeg"}))
                .collect::<Vec<_>>()
        });
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/v1/apps/{APP}/precision-speed/community/me/drafts/{DRAFT}/image-reservations"
                    ))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::AUTHORIZATION, format!("Bearer {token}"))
                    .header("Idempotency-Key", common::action::action_key("reserve-over-limit"))
                    .header("X-Mutation-Started-At-Ms", fixture.now.to_string())
                    .body(Body::from(too_many.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let body = body_json(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "body: {body}");
        assert_eq!(body["code"], json!("invalid_input"));
        assert_eq!(
            body["details"],
            json!({"issues": [{"field": "images", "reason": "length"}]})
        );

        // 取消清单为空：`imageIds` 的 length 问题，整单拒绝。
        let empty = router
            .clone()
            .oneshot(cancel_request(&token, "cancel-empty", fixture.now, json!([])))
            .await
            .unwrap();
        let status = empty.status();
        let body = body_json(empty).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "body: {body}");
        assert_eq!(
            body["details"],
            json!({"issues": [{"field": "imageIds", "reason": "length"}]})
        );

        // 批内重复：指向重复项的零基位置。
        let repeated = sea_orm::prelude::Uuid::new_v4().to_string();
        let duplicate = router
            .clone()
            .oneshot(cancel_request(
                &token,
                "cancel-duplicate",
                fixture.now,
                json!([repeated, repeated]),
            ))
            .await
            .unwrap();
        let status = duplicate.status();
        let body = body_json(duplicate).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "body: {body}");
        assert_eq!(
            body["details"],
            json!({"issues": [{"field": "imageIds", "reason": "invalid", "index": 1}]})
        );
        Ok(())
    })
    .await
    .unwrap();
}

fn cancel_request(token: &str, key: &str, now: u64, image_ids: Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(format!(
            "/api/v1/apps/{APP}/precision-speed/community/me/drafts/{DRAFT}/image-cancellations"
        ))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header("Idempotency-Key", common::action::action_key(key))
        .header("X-Mutation-Started-At-Ms", now.to_string())
        .body(Body::from(json!({"imageIds": image_ids}).to_string()))
        .unwrap()
}
