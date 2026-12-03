use std::{
    fmt,
    time::{Duration, SystemTime},
};

use sea_orm::DatabaseConnection;
use tokio::time::{Instant, timeout_at};

use super::ClientBuildError;
use crate::{
    observe_dependency,
    platform::auth::{AuthError, Authenticated, EnabledApp},
    telemetry::LogDomain,
};

mod transport;
use transport::{PhoneClient, Reply, WatermarkCheck};

#[cfg(test)]
#[path = "../../../tests/fixtures/miniapp_phone_p3/tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
pub(crate) fn verified_fixture(number: &str) -> VerifiedPhone {
    VerifiedPhone {
        canonical_number: number.into(),
        watermark_at: std::time::UNIX_EPOCH + Duration::from_secs(1_800_000_000),
    }
}

/// 一次手机号换取（取回稳定凭证 + 一次 `get_user_phone_number`）的整链上限。
///
/// 凭证单次调用由 `access_token` 的 `REFRESH_BUDGET`（2 秒）约束；这里给整条链
/// 3.5 秒，覆盖「凭证刷新逼近 2 秒上限 + 一次换取」的极端组合。仍在请求超时（5 秒）之内。
const MAX_BUDGET: Duration = Duration::from_millis(3_500);
const MAX_CODE_BYTES: usize = 256;

/// 只从手机号组件的专用字段构造。微信码是不可解析的，来源不能靠字符形状或前缀证明。
pub struct DedicatedPhoneCode(String);

impl DedicatedPhoneCode {
    pub fn parse(value: String) -> Result<Self, PhoneFailure> {
        if value.is_empty()
            || value.len() > MAX_CODE_BYTES
            || !value.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(PhoneFailure::NotSent);
        }
        Ok(Self(value))
    }

    pub(crate) fn as_bytes_for_claim(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl fmt::Debug for DedicatedPhoneCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DedicatedPhoneCode").finish_non_exhaustive()
    }
}

/// 只供发起兑换的绑定流程临用；不能据此识别账户或跳过授权、版本及隐私栅栏的事务复核。
pub struct VerifiedPhone {
    canonical_number: String,
    watermark_at: SystemTime,
}

impl VerifiedPhone {
    pub fn number_for_binding(&self) -> &str {
        &self.canonical_number
    }

    pub const fn watermark_at(&self) -> SystemTime {
        self.watermark_at
    }
}

impl fmt::Debug for VerifiedPhone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VerifiedPhone").finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhoneFailure {
    NotSent,
    Unauthorized,
    Rejected(PhoneRejection),
    Unknown,
    UnknownTimeout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhoneRejection {
    CodeOrBinding,
    Watermark,
    Credential,
}

impl crate::telemetry::DependencyFailure for PhoneFailure {}

impl PhoneFailure {
    fn identity_failure(error: AuthError) -> Self {
        match error {
            AuthError::Unauthorized => Self::Unauthorized,
            _ => Self::NotSent,
        }
    }

    const fn outcome(self) -> &'static str {
        match self {
            Self::NotSent => "not_sent",
            Self::Unauthorized => "unauthorized",
            Self::Rejected(PhoneRejection::CodeOrBinding) => "code_or_binding_rejected",
            Self::Rejected(PhoneRejection::Watermark) => "watermark_rejected",
            Self::Rejected(PhoneRejection::Credential) => "credential_rejected",
            Self::Unknown => "unknown",
            Self::UnknownTimeout => "unknown_timeout",
        }
    }
}

pub struct WechatPhone {
    client: PhoneClient,
    now: fn() -> SystemTime,
}

impl WechatPhone {
    pub(crate) fn loopback_fixture(addr: std::net::SocketAddr, now: fn() -> SystemTime) -> Self {
        Self {
            client: PhoneClient::loopback(addr),
            now,
        }
    }

    pub fn new() -> Result<Self, ClientBuildError> {
        Ok(Self {
            client: PhoneClient::new()?,
            now: SystemTime::now,
        })
    }

    /// 调用者须先通过该应用的手机号开关、用途同意及防重门禁；网络等待不应占用事务，本层不重发专用码。
    #[cfg(test)]
    pub async fn redeem(
        &self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        code: DedicatedPhoneCode,
        deadline: Instant,
    ) -> Result<VerifiedPhone, PhoneFailure> {
        self.redeem_guarded(db, app, actor, code, deadline, async || true)
            .await
    }

    pub async fn redeem_guarded(
        &self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        code: DedicatedPhoneCode,
        deadline: Instant,
        gate: impl AsyncFnOnce() -> bool,
    ) -> Result<VerifiedPhone, PhoneFailure> {
        let started_at = (self.now)();
        let deadline = deadline.min(Instant::now() + MAX_BUDGET);
        observe_dependency!(
            LogDomain::INTEGRATION_WECHAT,
            "wechat.get_user_phone_number",
            async {
                if app.id() != actor.app_id()
                    || !app.stable_token_enabled()
                    || Instant::now() >= deadline
                {
                    return Err(PhoneFailure::NotSent);
                }
                let (open_id, lease) = timeout_at(deadline, async {
                    let _ = app
                        .open_id_for_actor(db, actor)
                        .await
                        .map_err(PhoneFailure::identity_failure)?;
                    let lease = app
                        .access_token(deadline)
                        .await
                        .map_err(|_| PhoneFailure::NotSent)?;
                    if !gate().await {
                        return Err(PhoneFailure::NotSent);
                    }
                    let open_id = app
                        .open_id_for_actor(db, actor)
                        .await
                        .map_err(PhoneFailure::identity_failure)?;
                    Ok((open_id, lease))
                })
                .await
                .map_err(|_| PhoneFailure::NotSent)??;
                let token = app
                    .token_for_request(&lease)
                    .map_err(|_| PhoneFailure::NotSent)?;
                let watermark = WatermarkCheck {
                    app_id: app.wechat_app_id(),
                    started_at,
                    now: self.now,
                };
                match self
                    .client
                    .exchange(token, open_id.as_str(), code, watermark, deadline)
                    .await?
                {
                    Reply::Verified(phone) => Ok(phone),
                    Reply::InvalidToken => {
                        app.reject_access_token(&lease);
                        Err(PhoneFailure::Rejected(PhoneRejection::Credential))
                    }
                }
            },
            |result| match result {
                Ok(_) => "verified",
                Err(failure) => failure.outcome(),
            },
        )
        .await
    }
}
