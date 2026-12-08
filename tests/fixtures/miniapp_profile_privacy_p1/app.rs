use std::sync::Arc;

use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use loco_rs::{
    Error, Result,
    app::Hooks,
    boot::{self, BootResult, StartMode},
    environment::Environment,
};
use miniapp_hub::platform::runtime::ControlledDependencies;
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    platform::auth::Dependencies,
};
use sea_orm::DatabaseConnection;
use serde_json::{Value, json};

use miniapp_hub::platform::content_safety::text::TextSafety;

struct Wechat;

impl SecretReader for Wechat {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        match name {
            "PROFILE_FIXTURE" => Ok("synthetic".into()),
            "P2_BRUNO_CALLBACK" => Ok("SyntheticBrunoP2Callback".into()),
            "P2_BRUNO_AES" => Ok(base64::engine::general_purpose::STANDARD_NO_PAD.encode([83; 32])),
            "P3_BRUNO_CLAIM" => Ok(URL_SAFE_NO_PAD.encode([81; 32])),
            "P3_BRUNO_ENCRYPTION" => Ok(URL_SAFE_NO_PAD.encode([82; 32])),
            _ => Err(SecretReadError),
        }
    }
}

#[async_trait]
impl CodeSessionExchange for Wechat {
    async fn exchange(
        &self,
        credentials: &WechatCredentials,
        code: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        let open_id = match (credentials.app_id(), code) {
            ("fixture-a", "alpha") | ("fixture-b", "gamma") | ("fixture-phone", "phone-login") => {
                "shared-synthetic-openid"
            }
            ("fixture-avatar", "avatar-login") => "shared-synthetic-openid",
            ("fixture-a", "beta") => "other-synthetic-openid",
            ("fixture-off", "unconfigured") => "unconfigured-synthetic-openid",
            _ => return Err(ExchangeError::InvalidCode),
        };
        CodeSession::new(open_id.into())
    }
}

pub struct Isolation {
    pub db: DatabaseConnection,
}

impl Isolation {
    pub fn new(scope: &crate::common::db::Scope) -> Result<Self> {
        let db = scope.db().clone();
        Ok(Self { db })
    }

    pub async fn start(
        &self,
        version: &str,
        description: &str,
        reviewer: Option<Arc<dyn TextSafety>>,
    ) -> Result<BootResult> {
        self.start_with_phone(version, description, reviewer, None)
            .await
    }

    pub async fn start_with_phone(
        &self,
        version: &str,
        description: &str,
        reviewer: Option<Arc<dyn TextSafety>>,
        phone: Option<std::net::SocketAddr>,
    ) -> Result<BootResult> {
        self.start_with_storage(version, description, reviewer, phone, None)
            .await
    }

    pub async fn start_with_storage(
        &self,
        version: &str,
        description: &str,
        reviewer: Option<Arc<dyn TextSafety>>,
        phone: Option<std::net::SocketAddr>,
        avatar_root: Option<&std::path::Path>,
    ) -> Result<BootResult> {
        let environment = Environment::Test;
        let mut config = App::load_config(&environment).await?;
        config.database.enable_logging = false;
        let notice = json!({"version": version, "purposes": [{"id":"nickname", "description": description, "dataTypes": ["nickname"]}]});
        let mut apps = ["a", "b", "off"].into_iter().enumerate().map(|(i, key)| {
            let mut app = json!({
                "key": key, "id": sea_orm::prelude::Uuid::from_u128((i + 1) as u128), "enabled": true,
                "wechat":{"app_id": format!("fixture-{key}"), "secret_env": "PROFILE_FIXTURE"}
            });
            // 隐私域默认开启，但内容自足：不声明用途就得显式关掉本域。
            if key == "off" {
                app["platform"]["profile"]["privacy"]["enabled"] = json!(false);
            } else {
                app["platform"]["profile"]["privacy"] = notice.clone();
                if reviewer.is_some() {
                    app["platform"]["content_safety"]["text"]["enabled"] = json!(true);
                    app["wechat"]["stable_token"] = json!(true);
                }
            }
            app
        }).collect::<Vec<Value>>();
        if phone.is_some() {
            let mut phone_notice = notice.clone();
            phone_notice["purposes"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"phone","description":"合成联系号码","dataTypes":["phone"]}));
            apps.push(json!({"key":"phone","id":sea_orm::prelude::Uuid::from_u128(4),"enabled":true,
                "wechat":{"app_id":"fixture-phone","secret_env":"PROFILE_FIXTURE","stable_token":true},
                "platform":{"profile":{"privacy":phone_notice,"phone":{
                    "claim_key_env":"P3_BRUNO_CLAIM","current_key_version":1,
                    "encryption_keys":[{"version":1,"key_env":"P3_BRUNO_ENCRYPTION"}]
                }}}
            }));
        }
        if let Some(root) = avatar_root {
            config.storage =
                loco_rs::config::StorageConfig::Local(loco_rs::config::LocalStorageConfig {
                    path: Some(
                        root.to_str()
                            .ok_or_else(|| Error::string("无效头像夹具目录"))?
                            .into(),
                    ),
                });
            let mut notice = notice;
            notice["purposes"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"avatar","description":"合成头像","dataTypes":["avatar"]}));
            apps.push(json!({"key":"avatar","id":sea_orm::prelude::Uuid::from_u128(5),"enabled":true,
                "wechat":{"app_id":"fixture-avatar","secret_env":"PROFILE_FIXTURE","stable_token":true,
                    "callback":{"token_env":"P2_BRUNO_CALLBACK","encoding_aes_key_env":"P2_BRUNO_AES"}},
                "platform":{"profile":{"privacy":notice,"avatar":{"enabled":true}},
                    "content_safety":{"media":{"origin":"https://avatar.example.invalid"}}}
            }));
        }
        config.settings = Some(
            json!({"platform": {"apps": apps, "private_files": {"enabled": avatar_root.is_some()}}}),
        );
        let ctx = crate::common::db::context::<App>(config, self.db.clone())
            .await
            .map_err(|_| Error::string("无法初始化 P1 上下文"))?;
        let mut deps = ControlledDependencies::new(Dependencies {
            secrets: Arc::new(Wechat),
            exchange: Arc::new(Wechat),
            unix_millis: Arc::new(|| 0),
        });
        if let Some(reviewer) = reviewer {
            deps = deps.with_text_review(reviewer);
        }
        if let Some(addr) = phone {
            deps = deps.with_loopback_phone(addr)?;
        }
        deps.stage(&ctx)?;
        boot::run_app::<App>(&StartMode::ServerOnly, ctx).await
    }
}
