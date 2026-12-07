use std::{
    net::Ipv4Addr,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use async_trait::async_trait;
use loco_rs::{
    app::{AppContext, Hooks},
    boot::{self, StartMode},
    environment::Environment,
};
use miniapp_hub::platform::runtime::ControlledDependencies;
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
        callback::{CallbackConsumer, CallbackHandlers, CallbackOutcome, VerifiedCallback},
    },
    platform::{applications::AppId, auth::Dependencies},
};
use serde_json::json;

use super::fixture::{Envelope, Isolation, app};

struct FakeWechat;
impl SecretReader for FakeWechat {
    fn read(&self, name: &str) -> Result<String, SecretReadError> {
        use base64::{Engine as _, engine::general_purpose::STANDARD_NO_PAD};
        match name {
            "SYNTH_SESSION" => Ok("fixture-session".into()),
            "SYNTH_TOKEN_A" => Ok("SyntheticK1Token1".into()),
            "SYNTH_TOKEN_B" => Ok("SyntheticK1Token2".into()),
            "SYNTH_AES_A" => Ok(STANDARD_NO_PAD.encode([1; 32])),
            "SYNTH_AES_B" => Ok(STANDARD_NO_PAD.encode([2; 32])),
            _ => Err(SecretReadError),
        }
    }
}
#[async_trait]
impl CodeSessionExchange for FakeWechat {
    async fn exchange(&self, _: &WechatCredentials, _: &str) -> Result<CodeSession, ExchangeError> {
        panic!("客服不应兑换会话")
    }
}

struct OtherConsumer;
#[async_trait]
impl CallbackConsumer for OtherConsumer {
    async fn receive(&self, _: VerifiedCallback<AppId>) -> CallbackOutcome {
        CallbackOutcome::Unavailable
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

pub async fn context(s: &Isolation, programs: &[&str], bind_program: bool) -> AppContext {
    let env = Environment::Test;
    let mut config = App::load_config(&env).await.unwrap();
    config.database.enable_logging = false;
    let entry = |id: u8| {
        let key = format!("customer-k1-{id}");
        let mut app = json!({"id": app(id).as_uuid(), "key": key,
            "wechat": {"app_id": format!("wxSynthK1{id}"), "secret_env": "SYNTH_SESSION"}, "enabled": id != 3});
        if id == 2 || (id == 1 && bind_program) {
            let suffix = if id == 1 { 'A' } else { 'B' };
            app["wechat"]["callback"] = json!({"token_env":format!("SYNTH_TOKEN_{suffix}"), "encoding_aes_key_env":format!("SYNTH_AES_{suffix}")});
        }
        // 客服收件域默认开启，所以「不是程序收件应用」必须显式关掉；
        // 显式写出来也让本夹具不再依赖默认值。停用条目不能声明任何域。
        let program = programs.contains(&key.as_str());
        if program || id != 3 {
            app["platform"]["customer_service"]["enabled"] = json!(program);
        }
        app
    };
    config.settings = Some(json!({"platform":{"apps":[entry(1), entry(2), entry(3)]}}));
    let ctx = crate::common::db::context::<App>(config, s.db.clone())
        .await
        .unwrap_or_else(|_| panic!("无法构造 K1 测试上下文"));
    let mut handlers = CallbackHandlers::default();
    handlers
        .register(
            app(2),
            "event",
            Some("synthetic_other"),
            Arc::new(OtherConsumer),
        )
        .unwrap();
    if bind_program {
        handlers
            .register(
                app(1),
                "event",
                Some("synthetic_other"),
                Arc::new(OtherConsumer),
            )
            .unwrap();
    }
    ControlledDependencies::new(Dependencies {
        secrets: Arc::new(FakeWechat),
        exchange: Arc::new(FakeWechat),
        unix_millis: Arc::new(|| 0),
    })
    .with_callbacks(handlers)
    .stage(&ctx)
    .unwrap();
    ctx
}

pub async fn router(ctx: &AppContext) -> axum::Router {
    boot::run_app::<App>(&StartMode::ServerOnly, ctx.clone())
        .await
        .unwrap()
        .router
        .unwrap()
}

pub struct Server {
    port: u16,
    task: tokio::task::JoinHandle<()>,
}
impl Server {
    pub async fn start(router: axum::Router) -> Self {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let task = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        Self { port, task }
    }

    pub async fn push(&self, id: u8, envelope: &Envelope) -> (u16, String) {
        let (query, body) = envelope.request_parts();
        let response = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(8))
            .build()
            .unwrap()
            .post(format!(
                "http://127.0.0.1:{}/webhooks/wechat/apps/customer-k1-{id}?{query}",
                self.port
            ))
            .header("content-type", "application/json")
            .body(body)
            .send()
            .await
            .unwrap_or_else(|_| panic!("合成回调请求失败"));
        (response.status().as_u16(), response.text().await.unwrap())
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}
