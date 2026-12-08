//! 示例小程序的 CRUD 入口：成功、鉴权、404、422 与跨应用隔离。
//!
//! 这里只验证这个测试靶子自己的契约。条目规则的单元测试留在
//! `src/miniapps/miniprogram_demo/`，Bruno 套件覆盖真实 HTTP 客户端视角。

use std::sync::Arc;

use async_trait::async_trait;
use axum::http::StatusCode;
use loco_rs::{
    TestServer,
    app::{AppContext, Hooks},
    boot::{self, StartMode},
    environment::Environment,
};
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    models::_entities::demo_b_items,
    platform::{auth::Dependencies, runtime::ControlledDependencies},
};
use sea_orm::{EntityTrait, PaginatorTrait};
use serde_json::{Value, json};
use serial_test::serial;

struct Secrets;

impl SecretReader for Secrets {
    fn read(&self, name: &str) -> Result<String, SecretReadError> {
        match name {
            "DEMO_A_SECRET" => Ok("synthetic-a".into()),
            "DEMO_B_SECRET" => Ok("synthetic-b".into()),
            "DEMO_OFF_SECRET" => Ok("synthetic-off".into()),
            "PRECISION_SECRET" => Ok("synthetic-precision".into()),
            _ => Err(SecretReadError),
        }
    }
}

/// 合成兑换：码决定身份，不访问微信，也不消耗一次性码。
#[derive(Default)]
struct Exchange;

#[async_trait]
impl CodeSessionExchange for Exchange {
    async fn exchange(
        &self,
        _: &WechatCredentials,
        code: &str,
    ) -> Result<CodeSession, ExchangeError> {
        match code {
            "demo-a-login" => CodeSession::new("demo-a-openid".into()),
            "demo-b-login" => CodeSession::new("demo-b-openid".into()),
            _ => Err(ExchangeError::InvalidCode),
        }
    }
}

/// 两个同一产品的应用用于隔离断言；停用的应用与另一个产品用于 404 断言。
fn settings() -> Value {
    json!({"platform": {"apps": [
        {"key": "demo-a", "id": "b0000000-0000-4000-8000-000000000001", "enabled": true,
         "product": "miniprogram-demo", "wechat": {"app_id": "wx-demo-a", "secret_env": "DEMO_A_SECRET"}},
        {"key": "demo-b-other", "id": "b0000000-0000-4000-8000-000000000002", "enabled": true,
         "product": "miniprogram-demo", "wechat": {"app_id": "wx-demo-b", "secret_env": "DEMO_B_SECRET"}},
        {"key": "demo-off", "id": "b0000000-0000-4000-8000-000000000003", "enabled": false,
         "product": "miniprogram-demo", "wechat": {"app_id": "wx-demo-off", "secret_env": "DEMO_OFF_SECRET"}},
        {"key": "precision-speed", "id": "b0000000-0000-4000-8000-000000000004", "enabled": true,
         "product": "precision-speed", "wechat": {"app_id": "wx-precision", "secret_env": "PRECISION_SECRET"}}
    ]},
    // 绑定 precision-speed 就有候选下发的可能性，下行源必须显式给出。
    "products": {"precision_speed": {"candidates": {"download_source": "node"}}}})
}

async fn start(scope: &crate::common::db::Scope) -> loco_rs::Result<(TestServer, AppContext)> {
    let mut config = App::load_config(&Environment::Test).await?;
    config.settings = Some(settings());
    let ctx = crate::common::db::context::<App>(config, scope.db().clone()).await?;
    ControlledDependencies::new(Dependencies {
        secrets: Arc::new(Secrets),
        exchange: Arc::new(Exchange),
        unix_millis: Arc::new(|| 0),
    })
    .stage(&ctx)?;
    let boot = boot::run_app::<App>(&StartMode::ServerOnly, ctx).await?;
    let server = TestServer::builder()
        .mock_transport()
        .build(boot.router.unwrap())
        .map_err(|_| loco_rs::Error::string("无法构建测试服务器"))?;
    Ok((server, boot.app_context))
}

fn items_path(app: &str) -> String {
    format!("/api/v1/apps/{app}/miniprogram-demo/items")
}

fn item_path(app: &str, item_id: &str) -> String {
    format!("/api/v1/apps/{app}/miniprogram-demo/items/{item_id}")
}

async fn login(server: &TestServer, app: &str, code: &str) -> String {
    let response = server
        .post(&format!("/api/v1/apps/{app}/platform/auth/sessions"))
        .json(&json!({"code": code}))
        .await;
    response.assert_status(StatusCode::CREATED);
    let body: Value = response.json();
    format!("Bearer {}", body["token"].as_str().unwrap())
}

/// 所有错误都走公共信封：三个字段、正确的认证挑战与不缓存。
///
/// 写成宏是因为 `TestResponse` 只在 `axum_test` 里，本项目没有直接依赖它；
/// 直接断言表达式可以避免给测试加一个只用来命名类型的依赖。
macro_rules! assert_error {
    ($response:expr, $expected:expr, $code:expr $(,)?) => {{
        let response = $response;
        let expected: u16 = $expected;
        let body: Value = response.json();
        assert_eq!(response.status_code().as_u16(), expected, "{body}");
        assert_eq!(response.header("cache-control"), "no-store");
        assert_eq!(
            response
                .headers()
                .get("www-authenticate")
                .map(|value| value.to_str().unwrap()),
            (expected == 401).then_some("Bearer")
        );
        assert_eq!(body.as_object().unwrap().len(), 3);
        assert_eq!(body["code"], $code);
        assert!(
            body["message"]
                .as_str()
                .is_some_and(|text| !text.is_empty())
        );
        assert!(body["details"].is_null());
    }};
}

#[tokio::test]
#[serial]
async fn create_list_show_update_delete_round_trip() {
    crate::common::db::Scope::run(async |scope| {
        let (server, _ctx) = start(scope).await?;
        let auth = login(&server, "demo-a", "demo-a-login").await;

        let created = server
            .post(&items_path("demo-a"))
            .add_header("authorization", &auth)
            .json(&json!({"title": "  第一条  ", "done": true}))
            .await;
        created.assert_status(StatusCode::CREATED);
        assert_eq!(created.header("cache-control"), "no-store");
        assert_eq!(created.header("content-type"), "application/json");
        let first: Value = created.json();
        assert_eq!(first["title"], "第一条");
        assert_eq!(first["done"], true);
        assert_eq!(first.as_object().unwrap().len(), 3);
        let first_id = first["id"].as_str().unwrap().to_owned();

        let second = server
            .post(&items_path("demo-a"))
            .add_header("authorization", &auth)
            .json(&json!({"title": "第二条"}))
            .await;
        second.assert_status(StatusCode::CREATED);
        let second: Value = second.json();
        assert_eq!(second["done"], false);
        let second_id = second["id"].as_str().unwrap().to_owned();

        let listed = server
            .get(&items_path("demo-a"))
            .add_header("authorization", &auth)
            .await;
        listed.assert_status(StatusCode::OK);
        let listed: Value = listed.json();
        // id 是服务端生成的 UUID，不是自增序号：断言契约是「按 id 升序」，而不是插入顺序。
        let ids: Vec<_> = listed["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap())
            .collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(ids, sorted, "列表按 id 升序");
        let titles: std::collections::HashMap<_, _> = listed["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                (
                    item["id"].as_str().unwrap(),
                    item["title"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(titles.len(), 2);
        assert_eq!(titles[first_id.as_str()], "第一条");
        assert_eq!(titles[second_id.as_str()], "第二条");

        let shown = server
            .get(&item_path("demo-a", &first_id))
            .add_header("authorization", &auth)
            .await;
        shown.assert_status(StatusCode::OK);
        assert_eq!(shown.json::<Value>()["done"], true);

        let updated = server
            .patch(&item_path("demo-a", &first_id))
            .add_header("authorization", &auth)
            .json(&json!({"title": "改过的标题"}))
            .await;
        updated.assert_status(StatusCode::OK);
        let updated: Value = updated.json();
        assert_eq!(updated["title"], "改过的标题");
        // 只写给出的字段：未提交的 done 保持原值。
        assert_eq!(updated["done"], true);

        let updated = server
            .patch(&item_path("demo-a", &first_id))
            .add_header("authorization", &auth)
            .json(&json!({"done": false}))
            .await;
        let updated: Value = updated.json();
        assert_eq!(updated["title"], "改过的标题");
        assert_eq!(updated["done"], false);

        let deleted = server
            .delete(&item_path("demo-a", &first_id))
            .add_header("authorization", &auth)
            .await;
        deleted.assert_status(StatusCode::NO_CONTENT);
        assert_eq!(deleted.text(), "");

        assert_error!(
            &server
                .get(&item_path("demo-a", &first_id))
                .add_header("authorization", &auth)
                .await,
            404,
            "not_found",
        );
        assert_eq!(
            server
                .get(&items_path("demo-a"))
                .add_header("authorization", &auth)
                .await
                .json::<Value>()["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );

        // 跨应用隔离：另一应用的条目对 demo-b-other 不可见，也读不到。
        let other = login(&server, "demo-b-other", "demo-b-login").await;
        assert_eq!(
            server
                .get(&items_path("demo-b-other"))
                .add_header("authorization", &other)
                .await
                .json::<Value>()["items"]
                .as_array()
                .unwrap()
                .len(),
            0
        );
        assert_error!(
            &server
                .get(&item_path("demo-b-other", &second_id))
                .add_header("authorization", &other)
                .await,
            404,
            "not_found",
        );

        // 表里写入的是路径解析出的应用 ID，不是请求头或请求体里的任何值。
        let rows = demo_b_items::Entity::find()
            .count(scope.db())
            .await
            .unwrap();
        assert_eq!(rows, 1);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
#[serial]
async fn rejects_missing_session_invalid_input_and_foreign_apps() {
    crate::common::db::Scope::run(async |scope| {
        let (server, _ctx) = start(scope).await?;
        let auth = login(&server, "demo-a", "demo-a-login").await;

        assert_error!(
            &server.get(&items_path("demo-a")).await,
            401,
            "unauthorized"
        );
        assert_error!(
            &server
                .get(&items_path("demo-a"))
                .add_header("authorization", "Bearer not-a-session")
                .await,
            401,
            "unauthorized",
        );

        // 另一应用的会话不能读本应用的条目。
        let other = login(&server, "demo-b-other", "demo-b-login").await;
        assert_error!(
            &server
                .get(&items_path("demo-a"))
                .add_header("authorization", &other)
                .await,
            401,
            "unauthorized",
        );

        for body in [
            json!({"title": ""}),
            json!({"title": "   "}),
            json!({"title": "x".repeat(81)}),
            json!({}),
            json!({"title": "ok", "unknown": 1}),
        ] {
            assert_error!(
                &server
                    .post(&items_path("demo-a"))
                    .add_header("authorization", &auth)
                    .json(&body)
                    .await,
                422,
                "invalid_input",
            );
        }

        assert_error!(
            &server
                .post(&items_path("demo-a"))
                .add_header("authorization", &auth)
                .content_type("text/plain")
                .text("{\"title\":\"ok\"}")
                .await,
            415,
            "unsupported_media_type",
        );
        // 语法损坏的 JSON 不是字段问题，按 400 返回。
        assert_error!(
            &server
                .post(&items_path("demo-a"))
                .add_header("authorization", &auth)
                .bytes(axum::body::Bytes::from_static(b"{\"title\":"))
                .content_type("application/json")
                .await,
            400,
            "bad_request",
        );

        // 查询键按平台约定回显具体键名，方便定位客户端多带的参数。
        let extra = server
            .get(&items_path("demo-a"))
            .add_header("authorization", &auth)
            .add_query_param("page", "1")
            .await;
        assert_eq!(extra.status_code().as_u16(), 422);
        let body: Value = extra.json();
        assert_eq!(body["code"], "invalid_input");
        assert_eq!(body["details"]["issues"][0]["key"], "page");

        let created = server
            .post(&items_path("demo-a"))
            .add_header("authorization", &auth)
            .json(&json!({"title": "存在"}))
            .await;
        let id = created.json::<Value>()["id"].as_str().unwrap().to_owned();

        assert_error!(
            &server
                .get(&item_path("demo-a", "not-a-uuid"))
                .add_header("authorization", &auth)
                .await,
            404,
            "not_found",
        );
        assert_error!(
            &server
                .patch(&item_path("demo-a", &id))
                .add_header("authorization", &auth)
                .json(&json!({}))
                .await,
            422,
            "invalid_input",
        );
        assert_error!(
            &server
                .delete(&item_path("demo-a", &id))
                .add_header("authorization", &other)
                .await,
            401,
            "unauthorized",
        );

        // 未绑定本产品的应用与非活跃应用一律按不存在处理，不泄露登记细节。
        for app in ["precision-speed", "demo-off", "unknown-app"] {
            assert_error!(
                &server
                    .get(&items_path(app))
                    .add_header("authorization", &auth)
                    .await,
                404,
                "not_found",
            );
            assert_error!(
                &server
                    .post(&items_path(app))
                    .add_header("authorization", &auth)
                    .json(&json!({"title": "不该创建"}))
                    .await,
                404,
                "not_found",
            );
        }

        // 未绑定与未认证同时出现时先按不存在返回：路径上的应用门在会话之前。
        assert_error!(
            &server.get(&items_path("precision-speed")).await,
            404,
            "not_found"
        );

        // 创建失败的请求没有留下行。
        assert_eq!(
            demo_b_items::Entity::find()
                .count(scope.db())
                .await
                .unwrap(),
            1
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 改名不保留别名：旧路径整段消失，路由不会回落到新路径，也不会重定向。
#[tokio::test]
#[serial]
async fn retired_paths_are_gone() {
    crate::common::db::Scope::run(async |scope| {
        let (server, _ctx) = start(scope).await?;
        let auth = login(&server, "demo-a", "demo-a-login").await;
        for path in [
            "/api/v1/apps/demo-a/demo-b/items".to_owned(),
            "/api/v1/apps/demo-a/demo-b/items/b0000000-0000-4000-8000-0000000000ff".to_owned(),
        ] {
            let response = server.get(&path).add_header("authorization", &auth).await;
            assert_eq!(
                response.status_code().as_u16(),
                404,
                "{path} 已退役：{}",
                response.text()
            );
        }
        let created = server
            .post("/api/v1/apps/demo-a/demo-b/items")
            .add_header("authorization", &auth)
            .json(&json!({"title": "旧路径不该创建"}))
            .await;
        assert_eq!(created.status_code().as_u16(), 404, "{}", created.text());
        Ok(())
    })
    .await
    .unwrap();
}

/// `product: demo-b` 是已删除的产品键：启动必须失败，并写出当前合法取值。
#[tokio::test]
#[serial]
async fn retired_product_key_refuses_to_boot_and_lists_legal_values() {
    crate::common::db::Scope::run(async |scope| {
        let mut config = App::load_config(&Environment::Test).await?;
        // 只把产品键换回旧值：解析应用清单时先失败，其余字段保持有效，失败原因不会混。
        let mut settings = settings();
        settings["platform"]["apps"][0]["product"] = json!("demo-b");
        config.settings = Some(settings);
        let ctx = crate::common::db::context::<App>(config, scope.db().clone()).await?;
        let error = match boot::run_app::<App>(&StartMode::ServerOnly, ctx).await {
            Ok(_) => panic!("product: demo-b 必须拒启"),
            Err(error) => error.to_string(),
        };
        assert!(error.contains("应用产品声明无效"), "{error}");
        assert!(
            error.contains("precision-speed、miniprogram-demo"),
            "{error}"
        );
        Ok(())
    })
    .await
    .unwrap();
}
