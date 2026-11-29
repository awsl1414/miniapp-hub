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
    config.database.uri = s.uri().into();
    config.database.enable_logging = false;
    let entry = |id: u8| {
        json!({"id": app(id).as_uuid(), "key": format!("customer-k1-{id}"),
        "wechat_app_id": format!("wxSynthK1{id}"), "secret_env": "SYNTH_SESSION", "enabled": id != 3})
    };
    let mut callbacks = vec![
        json!({"key":"customer-k1-2", "token_env":"SYNTH_TOKEN_B", "encoding_aes_key_env":"SYNTH_AES_B"}),
    ];
    if bind_program {
        callbacks.push(json!({"key":"customer-k1-1", "token_env":"SYNTH_TOKEN_A", "encoding_aes_key_env":"SYNTH_AES_A"}));
    }
    let mut settings = json!({"miniapp_sessions":{"apps":[entry(1), entry(2), entry(3)]},
        "wechat_callbacks":{"apps": callbacks}});
    if !programs.is_empty() {
        settings["wechat_customer_service"] = json!({"program_apps": programs});
    }
    config.settings = Some(settings);
    let mut ctx = boot::create_context::<App>(&env, config)
        .await
        .unwrap_or_else(|_| panic!("无法构造 K1 测试上下文"));
    ctx.db = s.db.clone();
    ctx.shared_store.insert(Dependencies {
        secrets: Arc::new(FakeWechat),
        exchange: Arc::new(FakeWechat),
        unix_millis: Arc::new(|| 0),
    });
    let mut handlers = CallbackHandlers::default();
    handlers
        .register(
            "customer-k1-2",
            "event",
            Some("synthetic_other"),
            Arc::new(OtherConsumer),
        )
        .unwrap();
    if bind_program {
        handlers
            .register(
                "customer-k1-1",
                "event",
                Some("synthetic_other"),
                Arc::new(OtherConsumer),
            )
            .unwrap();
    }
    ctx.shared_store.insert(handlers);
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
