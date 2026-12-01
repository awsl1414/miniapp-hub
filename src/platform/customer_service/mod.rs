pub mod inbox;

use std::sync::Arc;

use loco_rs::Result;
use sea_orm::DatabaseConnection;

use crate::{
    integrations::wechat::{
        callback::{CallbackConsumer, CallbackHandlers, CallbackOutcome, VerifiedCallback},
        customer_service_events::{TEXT_CALLBACK_KIND, parse_text},
    },
    platform::{applications::AppId, settings::EnabledSettings},
};

pub(crate) fn register_program_consumers(
    db: &DatabaseConnection,
    apps: &[EnabledSettings],
    handlers: &mut CallbackHandlers,
) -> Result<()> {
    for app in apps
        .iter()
        .filter(|app| app.capabilities.customer_service_inbox)
    {
        handlers.register(
            app.binding.id(),
            TEXT_CALLBACK_KIND.0,
            TEXT_CALLBACK_KIND.1,
            Arc::new(InboxConsumer(db.clone())),
        )?;
    }
    Ok(())
}

struct InboxConsumer(sea_orm::DatabaseConnection);

#[async_trait::async_trait]
impl CallbackConsumer for InboxConsumer {
    async fn receive(&self, event: VerifiedCallback<AppId>) -> CallbackOutcome {
        let Ok(text) = parse_text(event) else {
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
