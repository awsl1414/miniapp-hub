use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use async_trait::async_trait;
use loco_rs::{Error, Result, app::AppContext};
use serde::Deserialize;

use crate::{
    integrations::wechat::{EnvSecretReader, SecretReader},
    platform::{
        applications::AppId,
        auth::{Dependencies, Sessions},
    },
};

use super::{CallbackVerifier, MAX_KIND_BYTES, VerifiedCallback, check_identifier};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallbackOutcome {
    Committed,
    Duplicate,
    Malformed,
    Unavailable,
}

#[async_trait]
pub trait CallbackConsumer: Send + Sync {
    /// 成功结果只可在事务提交或确认已有持久回执后返回。
    async fn receive(&self, event: VerifiedCallback<AppId>) -> CallbackOutcome;
}

#[derive(Clone, Default)]
pub struct CallbackHandlers {
    apps: HashMap<String, HashMap<Kind, Handler>>,
    invalid: bool,
}

type Kind = (&'static str, Option<&'static str>);

#[derive(Clone)]
enum Handler {
    Consume(Arc<dyn CallbackConsumer>),
    Ignore,
}

impl CallbackHandlers {
    pub fn register(
        &mut self,
        app_key: &str,
        message_type: &'static str,
        event: Option<&'static str>,
        consumer: Arc<dyn CallbackConsumer>,
    ) -> Result<()> {
        self.add(app_key, (message_type, event), Handler::Consume(consumer))
    }

    /// 只能登记已确认不必消费且不接管现有客服转发的具体类型。
    pub fn ignore(
        &mut self,
        app_key: &str,
        message_type: &'static str,
        event: Option<&'static str>,
    ) -> Result<()> {
        self.add(app_key, (message_type, event), Handler::Ignore)
    }

    fn add(&mut self, app_key: &str, kind: Kind, handler: Handler) -> Result<()> {
        if !crate::platform::applications::is_valid_key(app_key)
            || check_identifier(kind.0, MAX_KIND_BYTES).is_err()
            || kind
                .1
                .is_some_and(|name| check_identifier(name, MAX_KIND_BYTES).is_err())
            || (kind.0 == "event") != kind.1.is_some()
        {
            self.invalid = true;
            return Err(Error::string("微信回调处理器登记无效"));
        }
        match self.apps.entry(app_key.to_owned()).or_default().entry(kind) {
            std::collections::hash_map::Entry::Occupied(_) => {
                self.invalid = true;
                Err(Error::string("微信回调处理器重复登记"))
            }
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(handler);
                Ok(())
            }
        }
    }
}

#[derive(Default, Deserialize)]
struct Settings {
    #[serde(default)]
    wechat_callbacks: CallbackSettings,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct CallbackSettings {
    apps: Vec<AppSettings>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppSettings {
    key: String,
    token_env: String,
    encoding_aes_key_env: String,
}

pub struct Callbacks(HashMap<AppId, AppCallbacks>);

pub(crate) struct AppCallbacks {
    pub verifier: CallbackVerifier<AppId>,
    handlers: HashMap<Kind, Handler>,
}

impl Callbacks {
    pub(crate) fn configured_app_keys(ctx: &AppContext) -> Result<HashSet<String>> {
        Ok(ctx
            .config
            .settings::<Settings>()
            .map_err(|_| Error::string("微信回调设置格式无效"))?
            .wechat_callbacks
            .apps
            .into_iter()
            .map(|app| app.key)
            .collect())
    }

    pub(crate) fn initialize(ctx: &AppContext) -> Result<()> {
        let settings = ctx
            .config
            .settings::<Settings>()
            .map_err(|_| Error::string("微信回调设置格式无效"))?;
        let mut registry = ctx
            .shared_store
            .get::<CallbackHandlers>()
            .unwrap_or_default();
        if registry.invalid {
            return Err(Error::string("微信回调处理器登记无效或冲突"));
        }
        let mut callbacks = HashMap::new();
        if !settings.wechat_callbacks.apps.is_empty() {
            let sessions =
                Sessions::get(ctx).ok_or_else(|| Error::string("微信回调缺少已启用应用登记"))?;
            let dependencies = ctx.shared_store.get::<Dependencies>();
            let secrets = dependencies
                .as_ref()
                .map_or(&EnvSecretReader as &dyn SecretReader, |deps| {
                    deps.secrets.as_ref()
                });
            let mut tokens = HashSet::new();
            let mut keys = HashSet::new();
            for settings in settings.wechat_callbacks.apps {
                let app = sessions
                    .resolve(&settings.key)
                    .ok_or_else(|| Error::string("微信回调须引用已启用的小程序登记"))?;
                if callbacks.contains_key(&app.id()) {
                    return Err(Error::string("微信回调应用重复登记"));
                }
                let handlers = registry
                    .apps
                    .remove(&settings.key)
                    .filter(|handlers| {
                        handlers
                            .values()
                            .any(|handler| matches!(handler, Handler::Consume(_)))
                    })
                    .ok_or_else(|| Error::string("已启用的微信回调应用缺少消费者"))?;
                if !valid_environment_name(&settings.token_env)
                    || !valid_environment_name(&settings.encoding_aes_key_env)
                {
                    return Err(Error::string("微信回调秘密环境变量名无效"));
                }
                let token = secrets
                    .read(&settings.token_env)
                    .map_err(|_| Error::string("缺少微信回调 Token"))?;
                let key = secrets
                    .read(&settings.encoding_aes_key_env)
                    .map_err(|_| Error::string("缺少微信回调 EncodingAESKey"))?;
                let verifier = CallbackVerifier::new(app.id(), app.wechat_app_id(), &token, &key)
                    .map_err(|error| Error::string(&error.to_string()))?;
                if !tokens.insert(token) || !keys.insert(key) {
                    return Err(Error::string(
                        "微信回调应用不得共用 Token 或 EncodingAESKey",
                    ));
                }
                callbacks.insert(app.id(), AppCallbacks { verifier, handlers });
            }
        }
        ctx.shared_store.insert(Arc::new(Self(callbacks)));
        Ok(())
    }

    pub(crate) fn get(ctx: &AppContext) -> Option<Arc<Self>> {
        ctx.shared_store.get::<Arc<Self>>()
    }

    pub(crate) fn resolve(&self, id: AppId) -> Option<&AppCallbacks> {
        self.0.get(&id)
    }
}

impl AppCallbacks {
    pub(crate) async fn dispatch(&self, event: VerifiedCallback<AppId>) -> Option<CallbackOutcome> {
        let handler = self.handlers.get(&event.kind()).cloned();
        match handler {
            Some(Handler::Consume(consumer)) => Some(consumer.receive(event).await),
            Some(Handler::Ignore) => None,
            // 未知类型不得因缺少处理器而确认，尤其是需要转发应答的客服消息。
            None => Some(CallbackOutcome::Unavailable),
        }
    }
}

pub(crate) fn now_seconds() -> Result<u64, std::time::SystemTimeError> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

fn valid_environment_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    matches!(bytes.next(), Some(b'A'..=b'Z' | b'_'))
        && bytes.all(|byte| matches!(byte, b'A'..=b'Z' | b'0'..=b'9' | b'_'))
}
