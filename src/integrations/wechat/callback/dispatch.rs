use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use async_trait::async_trait;
use loco_rs::{Error, Result, app::AppContext};

use crate::{
    integrations::wechat::SecretReader,
    platform::{applications::AppId, runtime::PlatformRuntime, settings::EnabledSettings},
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
    apps: HashMap<AppId, HashMap<Kind, Handler>>,
    invalid: bool,
}

type Kind = (&'static str, Option<&'static str>);

#[derive(Clone)]
enum Handler {
    Consume(Arc<dyn CallbackConsumer>),
    Ignore,
}

pub(crate) enum DispatchOutcome {
    Handled(CallbackOutcome),
    Ignored,
    Unknown,
    WrongApp,
}

impl CallbackHandlers {
    pub fn register(
        &mut self,
        app: AppId,
        message_type: &'static str,
        event: Option<&'static str>,
        consumer: Arc<dyn CallbackConsumer>,
    ) -> Result<()> {
        self.add(app, (message_type, event), Handler::Consume(consumer))
    }

    /// 只能登记已确认不必消费且不接管现有客服转发的具体类型。
    pub fn ignore(
        &mut self,
        app: AppId,
        message_type: &'static str,
        event: Option<&'static str>,
    ) -> Result<()> {
        self.add(app, (message_type, event), Handler::Ignore)
    }

    fn add(&mut self, app: AppId, kind: Kind, handler: Handler) -> Result<()> {
        if check_identifier(kind.0, MAX_KIND_BYTES).is_err()
            || kind
                .1
                .is_some_and(|name| check_identifier(name, MAX_KIND_BYTES).is_err())
            || (kind.0 == "event") != kind.1.is_some()
        {
            self.invalid = true;
            return Err(Error::string("微信回调处理器登记无效"));
        }
        match self.apps.entry(app).or_default().entry(kind) {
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

pub struct Callbacks(HashMap<AppId, AppCallbacks>);

pub(crate) struct AppCallbacks {
    pub verifier: CallbackVerifier<AppId>,
    handlers: HashMap<Kind, Handler>,
}

impl Callbacks {
    pub(crate) fn prepare(
        apps: &[EnabledSettings],
        mut registry: CallbackHandlers,
        secrets: &dyn SecretReader,
    ) -> Result<Self> {
        if registry.invalid {
            return Err(Error::string("微信回调处理器登记无效或冲突"));
        }
        let mut callbacks = HashMap::new();
        let mut tokens = HashSet::new();
        let mut keys = HashSet::new();
        for app in apps {
            let Some(settings) = &app.wechat.callback else {
                continue;
            };
            let handlers = registry
                .apps
                .remove(&app.binding.id())
                .filter(|handlers| {
                    handlers
                        .values()
                        .any(|handler| matches!(handler, Handler::Consume(_)))
                })
                .ok_or_else(|| Error::string("已启用的微信回调应用缺少消费者"))?;
            let token = settings.token_env.read(secrets, "缺少微信回调 Token")?;
            let key = settings
                .encoding_aes_key_env
                .read(secrets, "缺少微信回调 EncodingAESKey")?;
            let verifier =
                CallbackVerifier::new(app.binding.id(), app.binding.wechat_app_id(), &token, &key)
                    .map_err(|error| Error::string(&error.to_string()))?;
            if !tokens.insert(token) || !keys.insert(key) {
                return Err(Error::string(
                    "微信回调应用不得共用 Token 或 EncodingAESKey",
                ));
            }
            callbacks.insert(app.binding.id(), AppCallbacks { verifier, handlers });
        }
        if !registry.apps.is_empty() {
            return Err(Error::string("微信回调登记缺少已启用的验签绑定"));
        }
        Ok(Self(callbacks))
    }

    pub(crate) fn get(ctx: &AppContext) -> Option<Arc<Self>> {
        PlatformRuntime::get(ctx).map(|runtime| Arc::clone(&runtime.callbacks))
    }

    pub(crate) fn resolve(&self, id: AppId) -> Option<&AppCallbacks> {
        self.0.get(&id)
    }
}

impl AppCallbacks {
    pub(crate) async fn dispatch(&self, event: VerifiedCallback<AppId>) -> DispatchOutcome {
        if event.app() != self.verifier.app {
            return DispatchOutcome::WrongApp;
        }
        let handler = self.handlers.get(&event.kind()).cloned();
        match handler {
            Some(Handler::Consume(consumer)) => {
                DispatchOutcome::Handled(consumer.receive(event).await)
            }
            Some(Handler::Ignore) => DispatchOutcome::Ignored,
            // 未知类型不得因缺少处理器而确认，尤其是需要转发应答的客服消息。
            None => DispatchOutcome::Unknown,
        }
    }
}

pub(crate) fn now_seconds() -> Result<u64, std::time::SystemTimeError> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

#[cfg(test)]
mod tests {
    use sea_orm::prelude::Uuid;

    use super::*;

    use super::super::tests::vectors;

    #[tokio::test]
    async fn wrong_app_and_unknown_never_match_an_explicit_ignore() {
        let first = AppId::new(Uuid::from_u128(1)).unwrap();
        let second = AppId::new(Uuid::from_u128(2)).unwrap();
        let verifier = |app| {
            CallbackVerifier::new(app, vectors::OFFICIAL_APP, "AAAAA", vectors::OFFICIAL_KEY)
                .unwrap()
        };
        let body = serde_json::json!({"Encrypt": vectors::OFFICIAL_ENCRYPT}).to_string();
        let verify = |app| {
            verifier(app)
                .verify_post(vectors::OFFICIAL_POST, body.as_bytes(), 1_750_000_000)
                .unwrap()
        };
        let mut app = AppCallbacks {
            verifier: verifier(first),
            handlers: HashMap::new(),
        };
        assert!(matches!(
            app.dispatch(verify(first)).await,
            DispatchOutcome::Unknown
        ));
        app.handlers
            .insert(("event", Some("debug_demo")), Handler::Ignore);
        assert!(matches!(
            app.dispatch(verify(first)).await,
            DispatchOutcome::Ignored
        ));
        assert!(matches!(
            app.dispatch(verify(second)).await,
            DispatchOutcome::WrongApp
        ));
    }
}
