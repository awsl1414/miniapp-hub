use std::{collections::HashSet, time::Duration};

use async_trait::async_trait;
use loco_rs::app::AppContext;
use sea_orm::DatabaseConnection;
use tokio::time::{Instant, timeout_at};

use super::ClientBuildError;
use crate::{
    platform::{
        applications::AppId,
        auth::{Authenticated, EnabledApp},
        content_safety::text::{TextSafety, TextScene, TextVerdict},
    },
    telemetry::observe_dependency,
};

mod transport;

#[cfg(test)]
#[path = "../../../tests/fixtures/miniapp_text_safety_t1/tests.rs"]
mod tests;

#[cfg(test)]
#[derive(Clone, Copy)]
struct LoopbackFixture(std::net::SocketAddr);

use transport::{Reply, TextClient};

const MAX_CONTENT_CHARS: usize = 2500;
const MAX_BUDGET: Duration = Duration::from_secs(2);

pub struct WechatTextSafety {
    client: TextClient,
    enabled_apps: HashSet<AppId>,
}

impl WechatTextSafety {
    pub fn new(enabled_apps: impl IntoIterator<Item = AppId>) -> Result<Self, ClientBuildError> {
        Ok(Self {
            client: TextClient::new()?,
            enabled_apps: enabled_apps.into_iter().collect(),
        })
    }

    pub(crate) fn initialize(
        _ctx: &AppContext,
        enabled_apps: HashSet<AppId>,
    ) -> Result<Self, ClientBuildError> {
        #[cfg(test)]
        if let Some(LoopbackFixture(addr)) = _ctx.shared_store.get::<LoopbackFixture>() {
            return Ok(Self {
                client: TextClient::loopback(addr),
                enabled_apps,
            });
        }
        Self::new(enabled_apps)
    }

    async fn check_once(
        &self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        scene: TextScene,
        canonical_text: &str,
        deadline: Instant,
    ) -> Result<TextVerdict, Failure> {
        if app.id() != actor.app_id() {
            return Err(Failure::Identity);
        }
        if !self.enabled_apps.contains(&app.id()) || !app.stable_token_enabled() {
            return Err(Failure::Disabled);
        }
        if canonical_text.is_empty()
            || canonical_text.chars().take(MAX_CONTENT_CHARS + 1).count() > MAX_CONTENT_CHARS
        {
            return Err(Failure::Input);
        }

        // Hub 会话只证明调用主体。微信是否承认近两小时访问，由 V2 当次判定。
        let open_id = app
            .open_id_for_actor(db, actor)
            .await
            .map_err(|_| Failure::Identity)?;
        let lease = app
            .access_token(deadline)
            .await
            .map_err(|_| Failure::Token)?;
        let token = app.token_for_request(&lease).map_err(|_| Failure::Token)?;
        let reply = self
            .client
            .check(token, open_id.as_str(), scene, canonical_text, deadline)
            .await?;
        match reply {
            Reply::Pass => Ok(TextVerdict::Pass),
            Reply::Rejected => Ok(TextVerdict::Rejected),
            Reply::InvalidToken => {
                app.reject_access_token(&lease);
                Err(Failure::Token)
            }
        }
    }
}

#[async_trait]
impl TextSafety for WechatTextSafety {
    async fn check(
        &self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        scene: TextScene,
        canonical_text: &str,
        deadline: Instant,
    ) -> TextVerdict {
        let deadline = deadline.min(Instant::now() + MAX_BUDGET);
        observe_dependency(
            match scene {
                TextScene::Profile => "wechat.msg_sec_check.profile",
                TextScene::Reply => "wechat.msg_sec_check.reply",
                TextScene::PostOrTopic => "wechat.msg_sec_check.post_or_topic",
            },
            async {
                if Instant::now() >= deadline {
                    return Err(Failure::Timeout);
                }
                let result = timeout_at(
                    deadline,
                    self.check_once(db, app, actor, scene, canonical_text, deadline),
                )
                .await;
                if Instant::now() >= deadline {
                    return Err(Failure::Timeout);
                }
                result.map_err(|_| Failure::Timeout)?
            },
            |result| match result {
                Ok(TextVerdict::Pass) => "pass",
                Ok(TextVerdict::Rejected) => "rejected",
                Ok(TextVerdict::Unavailable) => "unavailable",
                Err(failure) => failure.outcome(),
            },
        )
        .await
        .unwrap_or(TextVerdict::Unavailable)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    Disabled,
    Identity,
    Input,
    Token,
    Timeout,
    Transport,
    Upstream,
    RecentVisit,
    Protocol,
}

impl Failure {
    const fn outcome(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Identity => "identity_unavailable",
            Self::Input => "invalid_text",
            Self::Token => "token_unavailable",
            Self::Timeout => "timeout",
            Self::Transport => "transport_failure",
            Self::Upstream => "upstream_unavailable",
            Self::RecentVisit => "recent_visit_required",
            Self::Protocol => "invalid_response",
        }
    }
}
