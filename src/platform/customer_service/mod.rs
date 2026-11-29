pub mod inbox;
pub mod jobs;

use std::{collections::HashSet, sync::Arc};

use loco_rs::{Result, app::AppContext};
use sea_orm::DatabaseConnection;

use crate::{
    integrations::wechat::{
        callback::{CallbackConsumer, CallbackHandlers, CallbackOutcome, VerifiedCallback},
        customer_service_events::{CustomerServiceEvent, TEXT_CALLBACK_KIND, parse},
    },
    platform::{applications::AppId, runtime::PlatformRuntime, settings::EnabledSettings},
};

pub(crate) struct ProgramApps(HashSet<AppId>);

impl ProgramApps {
    pub(crate) fn prepare(
        db: &DatabaseConnection,
        apps: &[EnabledSettings],
        handlers: &mut CallbackHandlers,
    ) -> Result<Self> {
        let mut programs = HashSet::new();
        for app in apps
            .iter()
            .filter(|app| app.capabilities.customer_service_inbox)
        {
            handlers.register(
                app.binding.key(),
                TEXT_CALLBACK_KIND.0,
                TEXT_CALLBACK_KIND.1,
                Arc::new(InboxConsumer(db.clone())),
            )?;
            programs.insert(app.binding.id());
        }
        Ok(Self(programs))
    }

    pub(crate) fn enabled(ctx: &AppContext, app: AppId) -> bool {
        PlatformRuntime::get(ctx).is_some_and(|runtime| runtime.programs.0.contains(&app))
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
