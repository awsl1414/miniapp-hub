pub mod inbox;
pub mod jobs;

use std::{collections::HashSet, sync::Arc};

use loco_rs::{Error, Result, app::AppContext};
use serde::Deserialize;

use crate::{
    integrations::wechat::{
        callback::{
            CallbackConsumer, CallbackHandlers, CallbackOutcome, Callbacks, VerifiedCallback,
        },
        customer_service_events::{CustomerServiceEvent, TEXT_CALLBACK_KIND, parse},
    },
    platform::{applications::AppId, auth::Sessions},
};

#[derive(Default, Deserialize)]
struct Settings {
    #[serde(default)]
    wechat_customer_service: CustomerSettings,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct CustomerSettings {
    program_apps: Vec<String>,
}

pub(crate) struct ProgramApps(HashSet<AppId>);

impl ProgramApps {
    pub(crate) fn initialize(ctx: &AppContext) -> Result<()> {
        let settings = ctx
            .config
            .settings::<Settings>()
            .map_err(|_| Error::string("微信客服设置格式无效"))?;
        if settings.wechat_customer_service.program_apps.is_empty() {
            return Ok(());
        }
        let sessions =
            Sessions::get(ctx).ok_or_else(|| Error::string("程序客服缺少已启用应用登记"))?;
        let callback_keys = Callbacks::configured_app_keys(ctx)?;
        let mut handlers = ctx
            .shared_store
            .get::<CallbackHandlers>()
            .unwrap_or_default();
        let mut programs = HashSet::new();
        for key in settings.wechat_customer_service.program_apps {
            let app = sessions
                .resolve(&key)
                .ok_or_else(|| Error::string("程序客服须引用已启用应用"))?;
            if !callback_keys.contains(&key) || !programs.insert(app.id()) {
                return Err(Error::string("程序客服应用重复或缺少安全回调绑定"));
            }
            handlers.register(
                &key,
                TEXT_CALLBACK_KIND.0,
                TEXT_CALLBACK_KIND.1,
                Arc::new(InboxConsumer(ctx.db.clone())),
            )?;
        }
        ctx.shared_store.insert(handlers);
        ctx.shared_store.insert(Arc::new(Self(programs)));
        Ok(())
    }

    pub(crate) fn enabled(ctx: &AppContext, app: AppId) -> bool {
        ctx.shared_store
            .get::<Arc<Self>>()
            .is_some_and(|apps| apps.0.contains(&app))
            && Callbacks::get(ctx).is_some_and(|callbacks| callbacks.resolve(app).is_some())
    }
}

struct InboxConsumer(sea_orm::DatabaseConnection);

#[async_trait::async_trait]
impl CallbackConsumer for InboxConsumer {
    async fn receive(&self, event: VerifiedCallback<AppId>) -> CallbackOutcome {
        let Ok(CustomerServiceEvent::Text(text)) = parse(event) else {
            return CallbackOutcome::Malformed;
        };
        match inbox::receive(&self.0, text).await {
            Ok(inbox::ReceiveOutcome::Stored) => CallbackOutcome::Committed,
            Ok(inbox::ReceiveOutcome::Equivalent) => CallbackOutcome::Duplicate,
            Ok(
                inbox::ReceiveOutcome::Conflict
                | inbox::ReceiveOutcome::Expired
                | inbox::ReceiveOutcome::RejectedTime,
            ) => CallbackOutcome::Malformed,
            Err(_) => CallbackOutcome::Unavailable,
        }
    }
}
