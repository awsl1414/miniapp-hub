use sea_orm::prelude::Uuid;

use crate::platform::applications::AppId;

use super::summary::{MAX_SAFE, valid_token};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Denial {
    NotFound,
    Unauthenticated,
    ConsentRequired,
    StaleConsent,
    NoticeChanged,
    Ineligible,
    Conflict,
    ClaimConflict,
    RevisionConflict,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Subject {
    Guest(Uuid),
    Account(Uuid),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Scope {
    pub deployment: Uuid,
    pub app: AppId,
    pub subject: Subject,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct TransactionTime(u64);

impl TransactionTime {
    pub(crate) fn new(now: u64, authoritative_floor: u64) -> Result<Self, Denial> {
        // 时钟回拨不能让已关的原动作窗口重新开放。下界须来自事务权威，不来自请求。
        if !(authoritative_floor..=MAX_SAFE).contains(&now) {
            return Err(Denial::Unavailable);
        }
        Ok(Self(now))
    }

    pub(crate) fn ms(self) -> u64 {
        self.0
    }
}

// 只供事务适配层填充：UUID 或请求声明本身不构成凭证，也不构成产品启用事实。
pub(crate) struct CredentialFacts {
    pub scope: Scope,
    pub expires_at_ms: u64,
    pub revoked: bool,
}

pub(crate) struct CurrentActor<'a>(&'a CredentialFacts, TransactionTime);

impl<'a> CurrentActor<'a> {
    pub(crate) fn verify(
        credential: &'a CredentialFacts,
        deployment: Uuid,
        enabled_app: AppId,
        now: TransactionTime,
    ) -> Result<Self, Denial> {
        if credential.scope.deployment != deployment
            || credential.scope.app != enabled_app
            || credential.revoked
            || !(now.ms() < credential.expires_at_ms && credential.expires_at_ms <= MAX_SAFE)
        {
            return Err(Denial::Unauthenticated);
        }
        Ok(Self(credential, now))
    }

    pub(crate) fn scope(&self) -> Scope {
        self.0.scope
    }

    pub(crate) fn current_at(&self, now: TransactionTime) -> bool {
        self.1 == now
    }

    pub(crate) fn expires_at_ms(&self) -> u64 {
        self.0.expires_at_ms
    }

    pub(crate) fn now(&self) -> TransactionTime {
        self.1
    }
}

pub(crate) fn canonical_v4(value: &str) -> Option<Uuid> {
    let uuid = Uuid::parse_str(value).ok()?;
    (uuid.get_version_num() == 4
        && (uuid.as_bytes()[8] & 0xc0) == 0x80
        && uuid.hyphenated().to_string() == value)
        .then_some(uuid)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Revision(String);

impl Revision {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        valid_token(value).then(|| Self(value.to_owned()))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}
