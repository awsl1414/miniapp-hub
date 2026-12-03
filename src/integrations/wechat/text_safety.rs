use std::{collections::HashSet, time::Duration};

use async_trait::async_trait;
use sea_orm::DatabaseConnection;
use tokio::time::{Instant, timeout_at};

use super::ClientBuildError;
use crate::{
    observe_dependency,
    platform::{
        applications::AppId,
        auth::{Authenticated, EnabledApp},
        content_safety::text::{TextSafety, TextScene, TextVerdict},
    },
    telemetry::LogDomain,
};

mod transport;

#[cfg(test)]
#[path = "../../../tests/fixtures/miniapp_text_safety_t1/tests.rs"]
mod tests;

use transport::{Reply, TextClient};

const MAX_CONTENT_CHARS: usize = 2500;

/// 一次文本审核（取回稳定凭证 + 一次 `msg_sec_check`）的整链上限。
///
/// 凭证单次调用由 `access_token` 的 `REFRESH_BUDGET`（2 秒）约束；这里给整条链
/// 3.5 秒，覆盖「凭证刷新逼近 2 秒上限 + 一次判定」的极端组合，而不是把实测冷路径
/// （约 0.8 秒）放大若干倍。仍在请求超时（5 秒）之内，故障时回失败关闭而不是网关超时。
const MAX_BUDGET: Duration = Duration::from_millis(3_500);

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

    #[cfg(test)]
    pub(crate) fn loopback(
        addr: std::net::SocketAddr,
        enabled_apps: impl IntoIterator<Item = AppId>,
    ) -> Self {
        Self {
            client: TextClient::loopback(addr),
            enabled_apps: enabled_apps.into_iter().collect(),
        }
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
        let operation = match scene {
            TextScene::Profile => "wechat.msg_sec_check.profile",
            TextScene::Reply => "wechat.msg_sec_check.reply",
            TextScene::PostOrTopic => "wechat.msg_sec_check.post_or_topic",
        };
        let verdict = observe_dependency!(
            LogDomain::INTEGRATION_WECHAT,
            operation,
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
        .unwrap_or(TextVerdict::Unavailable);
        if verdict == TextVerdict::Rejected {
            // 拒绝是业务结论而不是故障：记录场景和被拒事实，不记录文本内容。
            crate::log_info!(
                LogDomain::INTEGRATION_WECHAT,
                operation,
                "wechat_text_check_rejected"
            );
        }
        verdict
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
    /// 上游明确返回的错误或非成功 HTTP 响应。errcode 与状态码必须保留：
    /// 只报「上游不可用」时，配置错、限流和上游故障在日志里长得一模一样。
    Upstream {
        errcode: Option<i64>,
        http_status: Option<u16>,
    },
    RecentVisit,
    Protocol,
}

impl crate::telemetry::DependencyFailure for Failure {
    fn errcode(&self) -> Option<i64> {
        match self {
            Self::Upstream { errcode, .. } => *errcode,
            _ => None,
        }
    }

    fn http_status(&self) -> Option<u16> {
        match self {
            Self::Upstream { http_status, .. } => *http_status,
            _ => None,
        }
    }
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
            Self::Upstream { .. } => "upstream_unavailable",
            Self::RecentVisit => "recent_visit_required",
            Self::Protocol => "invalid_response",
        }
    }
}
