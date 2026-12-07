use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, UNIX_EPOCH},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use loco_rs::{Error, app::AppContext};
use serde::Deserialize;

use sea_orm::{DatabaseConnection, prelude::Uuid};
use tokio::time::Instant;

use super::privacy::valid_version;
use crate::{
    integrations::wechat::SecretReader,
    integrations::wechat::phone::{
        DedicatedPhoneCode, PhoneFailure, PhoneRejection, VerifiedPhone, WechatPhone,
    },
    models::{
        miniapp_phone_bindings::{self as bindings, SealedPhone},
        miniapp_phone_claims as claims,
        miniapp_privacy::{PHONE, PrivacyError, PrivacyNotice, Result, Subject, WriteSubject},
    },
    platform::{
        applications::AppId,
        auth::{Authenticated, EnabledApp},
        runtime::PlatformRuntime,
        settings::{EnabledSettings, Object, SecretRef, WechatSettings},
    },
    telemetry::LogDomain,
};

mod crypto;
pub(crate) use crypto::PhoneKeys;

#[cfg(test)]
#[path = "../../../tests/fixtures/miniapp_phone_p3/persistence.rs"]
mod tests;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PhoneSettings {
    pub claim_key_env: SecretRef,
    current_key_version: i32,
    encryption_keys: Vec<Object<EncryptionKey>>,
}

/// 手机号域的配置声明：开关与内容（密钥引用）分开。
///
/// 密钥引用缺失属于「依赖没配齐」，按 `missing_secret` 跳过；引用的**形状**写错
/// （小写、重复版本）仍拒启，因为那是配了但配错。
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct PhoneDomains {
    pub enabled: Option<bool>,
    claim_key_env: Option<SecretRef>,
    current_key_version: Option<i32>,
    encryption_keys: Vec<Object<EncryptionKey>>,
}

impl PhoneDomains {
    pub(crate) fn enabled(&self) -> bool {
        self.enabled.unwrap_or(true)
    }

    pub(crate) fn is_declared(&self) -> bool {
        self.enabled.is_some()
            || self.claim_key_env.is_some()
            || self.current_key_version.is_some()
            || !self.encryption_keys.is_empty()
    }

    /// 只在本域真正装配时才调用：内容不齐时返回 `None`，由装配按 `missing_secret` 跳过。
    pub(crate) fn content(&self) -> Option<PhoneSettings> {
        Some(PhoneSettings {
            claim_key_env: self.claim_key_env.clone()?,
            current_key_version: self.current_key_version?,
            encryption_keys: self.encryption_keys.clone(),
        })
    }

    /// 所有秘密引用，用于平台级的跨能力复用检查。
    pub(crate) fn secret_refs(&self) -> Vec<SecretRef> {
        self.claim_key_env
            .iter()
            .chain(self.encryption_keys.iter().map(|Object(key)| &key.key_env))
            .cloned()
            .collect()
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct EncryptionKey {
    version: i32,
    key_env: SecretRef,
}

impl PhoneSettings {
    pub(crate) fn validate_keyring(&self, wechat: &WechatSettings) -> loco_rs::Result<()> {
        let valid_ref = |reference: &SecretRef| {
            reference.is_uppercase()
                && reference != &wechat.secret_env
                && wechat.callback.as_ref().is_none_or(|callback| {
                    reference != &callback.token_env && reference != &callback.encoding_aes_key_env
                })
        };
        let mut versions = std::collections::HashSet::new();
        if !valid_ref(&self.claim_key_env)
            || !(1..=8).contains(&self.encryption_keys.len())
            || !self.encryption_keys.iter().all(|Object(entry)| {
                entry.version > 0 && versions.insert(entry.version) && valid_ref(&entry.key_env)
            })
            || !versions.contains(&self.current_key_version)
        {
            return Err(Error::string("手机号能力密钥配置无效"));
        }
        Ok(())
    }
}

pub(crate) struct Phones {
    apps: HashMap<AppId, PhoneApp>,
    wechat: Option<WechatPhone>,
    /// 一次验证从认领到写回的窗口：请求总预算。凭证与换取都在同一个请求里，
    /// 各自再短一点只会把慢凭证挤成失败。
    timeout: Duration,
}

struct PhoneApp {
    version: String,
    keys: PhoneKeys,
    key_tags: Vec<(i32, [u8; 32])>,
}

impl Phones {
    pub fn prepare(
        apps: &[EnabledSettings],
        secrets: &dyn SecretReader,
        loopback: Option<std::net::SocketAddr>,
        timeout: Duration,
    ) -> loco_rs::Result<Self> {
        let mut configured = HashMap::new();
        let mut used_keys = Vec::new();
        for app in apps {
            let Some(settings) = &app.domains().phone_verification else {
                continue;
            };
            let unavailable = || Error::string("手机号能力密钥配置无效");
            let mut key = |reference: &SecretRef| -> loco_rs::Result<[u8; 32]> {
                let encoded = reference.read(secrets, "手机号能力密钥不可用")?;
                let decoded: [u8; 32] = URL_SAFE_NO_PAD
                    .decode(encoded)
                    .ok()
                    .and_then(|bytes| bytes.try_into().ok())
                    .ok_or_else(unavailable)?;
                if decoded == [0; 32] || used_keys.contains(&decoded) {
                    return Err(unavailable());
                }
                used_keys.push(decoded);
                Ok(decoded)
            };
            let claim = key(&settings.claim_key_env)?;
            let ring = settings
                .encryption_keys
                .iter()
                .map(|Object(entry)| Ok((entry.version, key(&entry.key_env)?)))
                .collect::<loco_rs::Result<Vec<_>>>()?;
            let keys = PhoneKeys::new(settings.current_key_version, &ring, &claim)
                .map_err(|_| unavailable())?;
            let key_tags = ring
                .iter()
                .map(|(version, bytes)| {
                    (
                        *version,
                        crypto::encryption_tag(app.binding.id(), *version, bytes),
                    )
                })
                .collect();
            let notice = app
                .domains()
                .profile_privacy
                .as_ref()
                .ok_or_else(unavailable)?;
            configured.insert(
                app.binding.id(),
                PhoneApp {
                    version: notice.version.clone(),
                    keys,
                    key_tags,
                },
            );
        }
        let wechat = if configured.is_empty() {
            None
        } else {
            if let Some(addr) = loopback {
                return Ok(Self {
                    apps: configured,
                    wechat: Some(WechatPhone::loopback_fixture(
                        addr,
                        std::time::SystemTime::now,
                    )),
                    timeout,
                });
            }
            Some(WechatPhone::new().map_err(Error::wrap)?)
        };
        Ok(Self {
            apps: configured,
            wechat,
            timeout,
        })
    }

    pub fn get(ctx: &AppContext, app: AppId) -> Option<Arc<Self>> {
        PlatformRuntime::get(ctx)
            .map(|rt| Arc::clone(&rt.phones))
            .filter(|phones| phones.apps.contains_key(&app))
    }

    fn policy(&self, app: AppId) -> Option<(&str, [u8; 32])> {
        self.apps.get(&app).map(|configured| {
            (
                configured.version.as_str(),
                configured.keys.claim_tag(app.as_uuid().as_bytes()),
            )
        })
    }

    pub async fn publish(&self, db: &sea_orm::DatabaseTransaction, app: AppId) -> Result<()> {
        bindings::publish_policy(db, app.as_uuid(), self.policy(app)).await?;
        if let Some(configured) = self.apps.get(&app) {
            for &(version, tag) in &configured.key_tags {
                bindings::register_key_version(db, app.as_uuid(), version, tag).await?;
            }
            if bindings::stored_key_versions(db, app.as_uuid())
                .await?
                .into_iter()
                .any(|version| !configured.keys.can_read(version))
            {
                return Err(PrivacyError::Unavailable);
            }
        }
        Ok(())
    }

    pub async fn verify(
        &self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        code: DedicatedPhoneCode,
    ) -> Result<MaskedPhone> {
        let configured = self.apps.get(&app.id()).ok_or(PrivacyError::NotFound)?;
        let wechat = self.wechat.as_ref().ok_or(PrivacyError::Unavailable)?;
        let result = async {
            let pending = begin(
                db,
                actor,
                &configured.keys,
                PHONE,
                &configured.version,
                code,
                self.timeout,
            )
            .await?;
            pending
                .redeem(db, app, actor, wechat)
                .await
                .finish(db, actor, &configured.keys)
                .await
        }
        .await;
        match &result {
            Ok(_) => crate::log_info!(LogDomain::PLATFORM, "phone_verified"),
            // 换绑手机号涉及凭证与微信接口，失败必须能区分是哪一类。
            Err(error) => crate::log_warn!(
                LogDomain::PLATFORM,
                error = ?error,
                "phone_verification_failed"
            ),
        }
        result.map_err(dependency_failure)
    }

    pub async fn unlink(&self, db: &DatabaseConnection, actor: &Authenticated) -> Result<()> {
        let subject = Subject::for_phone_write(db, actor)
            .await
            .map_err(dependency_failure)?;
        let (version, tag) = self.policy(actor.app_id()).ok_or(PrivacyError::NotFound)?;
        if !bindings::is_current(&subject, version, tag)
            .await
            .map_err(dependency_failure)?
        {
            return Err(PrivacyError::NotFound);
        }
        invalidate_in_transaction(&subject)
            .await
            .map_err(dependency_failure)?;
        subject.commit().await.map_err(dependency_failure)?;
        crate::log_info!(LogDomain::PLATFORM, "phone_unlinked");
        Ok(())
    }

    pub async fn own_copy(&self, subject: &Subject, app: AppId) -> Result<Option<OwnPhoneCopy>> {
        let Some(configured) = self.apps.get(&app) else {
            return Ok(None);
        };
        own_copy_in_transaction(subject, &configured.keys, PHONE).await
    }
}

fn dependency_failure(error: PrivacyError) -> PrivacyError {
    match error {
        PrivacyError::Storage => PrivacyError::Unavailable,
        other => other,
    }
}

pub(crate) struct PendingPhone {
    attempt: Attempt,
    code: DedicatedPhoneCode,
}

pub(crate) struct PhoneReply {
    attempt: Attempt,
    result: Result<VerifiedPhone>,
}

struct Attempt {
    app: AppId,
    user: Uuid,
    id: Uuid,
    purpose: String,
    version: String,
    grant: i64,
    actor: Authenticated,
    claim_tag: [u8; 32],
    deadline: Instant,
}

#[derive(serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MaskedPhone {
    pub masked_phone: String,
    pub verified_at_ms: i64,
}

pub(crate) struct OwnPhoneCopy {
    pub number: String,
    pub purpose: String,
    pub verified_at_ms: i64,
}

struct BindingContext<'a> {
    app: Uuid,
    user: Uuid,
    purpose: &'a str,
    version: &'a str,
    grant: i64,
    verified_at_ms: i64,
}

impl BindingContext<'_> {
    fn aad(&self, key_version: i32) -> Vec<u8> {
        let mut aad = b"miniapp-hub/phone-binding/v1\0".to_vec();
        aad.extend_from_slice(self.app.as_bytes());
        aad.extend_from_slice(self.user.as_bytes());
        aad.extend_from_slice(&key_version.to_be_bytes());
        aad.extend_from_slice(&self.grant.to_be_bytes());
        aad.extend_from_slice(&self.verified_at_ms.to_be_bytes());
        aad.extend_from_slice(self.purpose.as_bytes());
        aad.push(0);
        aad.extend_from_slice(self.version.as_bytes());
        aad
    }
}

async fn grant(subject: &Subject, purpose: &str, version: &str) -> Result<i64> {
    let (app, _) = subject.binding_ids();
    let app = AppId::new(app).map_err(|_| PrivacyError::Storage)?;
    let notice = PrivacyNotice::current(&subject.db, app)
        .await?
        .ok_or(PrivacyError::Conflict)?;
    if notice.version != version || !notice.allows(purpose) {
        return Err(PrivacyError::Conflict);
    }
    subject
        .grant_event(version, purpose)
        .await?
        .ok_or(PrivacyError::Conflict)
}

/// 配置须先确认唯一手机号用途及当前声明；只有提交认领后才能交给兑换端点。
pub(crate) async fn begin(
    db: &DatabaseConnection,
    actor: &Authenticated,
    keys: &PhoneKeys,
    purpose: &str,
    version: &str,
    code: DedicatedPhoneCode,
    timeout: Duration,
) -> Result<PendingPhone> {
    if purpose != PHONE || !valid_version(version) {
        return Err(PrivacyError::InvalidInput);
    }
    let deadline = Instant::now() + timeout;
    tokio::time::timeout_at(
        deadline,
        claim_attempt(
            db,
            actor,
            keys,
            (purpose, version),
            code,
            deadline,
            WriteSubject::commit,
        ),
    )
    .await
    .map_err(|_| PrivacyError::Unavailable)?
}

async fn claim_attempt(
    db: &DatabaseConnection,
    actor: &Authenticated,
    keys: &PhoneKeys,
    authorization: (&str, &str),
    code: DedicatedPhoneCode,
    deadline: Instant,
    confirm_claim: impl AsyncFnOnce(WriteSubject) -> Result<()>,
) -> Result<PendingPhone> {
    let (purpose, version) = authorization;
    let subject = Subject::for_phone_write(db, actor).await?;
    let app = actor.app_id();
    let claim_tag = keys.claim_tag(app.as_uuid().as_bytes());
    if !bindings::is_current(&subject, version, claim_tag).await? {
        return Err(PrivacyError::NotFound);
    }
    let user = actor.user_id();
    let grant = grant(&subject, purpose, version).await?;
    let digest = keys.claim(app.as_uuid().as_bytes(), code.as_bytes_for_claim());
    if !claims::claim(&subject, digest).await? {
        return Err(PrivacyError::Rejected);
    }
    let id = Uuid::new_v4();
    bindings::set_attempt(&subject, id).await?;
    if Instant::now() >= deadline {
        return Err(PrivacyError::Unavailable);
    }
    confirm_claim(subject)
        .await
        .map_err(|_| PrivacyError::Unavailable)?;
    Ok(PendingPhone {
        attempt: Attempt {
            app,
            user,
            id,
            purpose: purpose.into(),
            version: version.into(),
            grant,
            actor: *actor,
            claim_tag,
            deadline,
        },
        code,
    })
}

impl PendingPhone {
    pub(crate) async fn redeem(
        self,
        db: &DatabaseConnection,
        app: &EnabledApp,
        actor: &Authenticated,
        wechat: &WechatPhone,
    ) -> PhoneReply {
        // 主体锁只覆盖本地门禁；释放后网络请求可能已在途，仍须在完成事务检查。
        let Self { attempt, code } = self;
        let result = async {
            if app.id() != attempt.app
                || actor.app_id() != attempt.app
                || actor.user_id() != attempt.user
            {
                return Err(PrivacyError::Unauthorized);
            }
            attempt.check_send(db).await?;
            let mut gate_failure = None;
            let result = wechat
                .redeem_guarded(
                    db,
                    app,
                    &attempt.actor,
                    code,
                    attempt.deadline,
                    async || {
                        if let Err(error) = attempt.check_send(db).await {
                            gate_failure = Some(error);
                            false
                        } else {
                            true
                        }
                    },
                )
                .await;
            if let Some(error) = gate_failure {
                return Err(error);
            }
            match result {
                Ok(phone) => Ok(phone),
                Err(PhoneFailure::Rejected(
                    PhoneRejection::CodeOrBinding | PhoneRejection::Watermark,
                )) => Err(PrivacyError::Rejected),
                Err(PhoneFailure::Unauthorized) => Err(PrivacyError::Unauthorized),
                Err(_) => Err(PrivacyError::Unavailable),
            }
        }
        .await;
        PhoneReply { attempt, result }
    }
}

impl PhoneReply {
    pub(crate) async fn finish(
        self,
        db: &DatabaseConnection,
        actor: &Authenticated,
        keys: &PhoneKeys,
    ) -> Result<MaskedPhone> {
        let deadline = self.attempt.deadline;
        tokio::time::timeout_at(deadline, self.finish_in_window(db, actor, keys))
            .await
            .map_err(|_| PrivacyError::Unavailable)?
    }

    async fn finish_in_window(
        self,
        db: &DatabaseConnection,
        actor: &Authenticated,
        keys: &PhoneKeys,
    ) -> Result<MaskedPhone> {
        let Self { attempt, result } = self;
        let phone = result?;
        if actor.app_id() != attempt.app || actor.user_id() != attempt.user {
            return Err(PrivacyError::Unauthorized);
        }
        let subject = Subject::for_phone_write(db, &attempt.actor).await?;
        attempt.check_policy(&subject).await?;
        let (app, user) = subject.binding_ids();
        if !bindings::take_attempt(&subject, attempt.id).await? {
            return Err(PrivacyError::Conflict);
        }
        let verified_at_ms = phone
            .watermark_at()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|ts| i64::try_from(ts.as_millis()).ok())
            .filter(|ts| *ts > 0)
            .ok_or(PrivacyError::Rejected)?;
        let binding = BindingContext {
            app,
            user,
            purpose: &attempt.purpose,
            version: &attempt.version,
            grant: attempt.grant,
            verified_at_ms,
        };
        let number = phone.number_for_binding();
        let sealed = keys.seal(&binding, number)?;
        bindings::replace(&subject, sealed).await?;
        actor.revalidate(&subject.db).await?;
        attempt.actor.revalidate(&subject.db).await?;
        if Instant::now() >= attempt.deadline {
            return Err(PrivacyError::Unavailable);
        }
        subject
            .commit()
            .await
            .map_err(|_| PrivacyError::Unavailable)?;
        Ok(MaskedPhone {
            masked_phone: mask(number),
            verified_at_ms,
        })
    }
}

impl Attempt {
    async fn check_send(&self, db: &DatabaseConnection) -> Result<()> {
        tokio::time::timeout_at(self.deadline, async {
            let subject = Subject::for_phone_write(db, &self.actor).await?;
            self.check_policy(&subject).await?;
            if !bindings::active_attempt(&subject, self.id).await? {
                return Err(PrivacyError::Conflict);
            }
            subject
                .commit()
                .await
                .map_err(|_| PrivacyError::Unavailable)
        })
        .await
        .map_err(|_| PrivacyError::Unavailable)?
    }

    async fn check_policy(&self, subject: &Subject) -> Result<()> {
        if !bindings::is_current(subject, &self.version, self.claim_tag).await? {
            return Err(PrivacyError::Conflict);
        }
        if grant(subject, &self.purpose, &self.version).await? != self.grant {
            return Err(PrivacyError::Conflict);
        }
        Ok(())
    }
}

fn mask(number: &str) -> String {
    if number.len() <= 5 {
        "****".into()
    } else {
        format!("****{}", &number[number.len() - 4..])
    }
}

/// 解绑、对应撤回和擦除须在持有同一主体锁时调用；摘要不随解绑撤销，防止旧码重新出站。
pub(crate) async fn invalidate_in_transaction(subject: &WriteSubject) -> Result<()> {
    bindings::remove(subject).await
}

/// 只供本域本人副本调用；公布新声明或授权事件变化后，旧绑定不得通过普通读取。
pub(crate) async fn own_copy_in_transaction(
    subject: &Subject,
    keys: &PhoneKeys,
    enabled_purpose: &str,
) -> Result<Option<OwnPhoneCopy>> {
    let Some(mut sealed) = bindings::read(subject).await? else {
        return Ok(None);
    };
    if sealed.purpose != enabled_purpose {
        return Ok(None);
    }
    let (app, user) = subject.binding_ids();
    match grant(subject, &sealed.purpose, &sealed.notice_version).await {
        Ok(grant) if grant == sealed.grant_event => (),
        Ok(_) | Err(PrivacyError::Conflict) => return Ok(None),
        Err(error) => return Err(error),
    }
    let purpose = sealed.purpose.clone();
    let version = sealed.notice_version.clone();
    if !bindings::is_current(subject, &version, keys.claim_tag(app.as_bytes())).await? {
        return Ok(None);
    }
    let binding = BindingContext {
        app,
        user,
        purpose: &purpose,
        version: &version,
        grant: sealed.grant_event,
        verified_at_ms: sealed.verified_at_ms,
    };
    let number = keys.open(&binding, &mut sealed)?;
    Ok(Some(OwnPhoneCopy {
        number,
        purpose,
        verified_at_ms: sealed.verified_at_ms,
    }))
}

pub(crate) async fn purge_expired(db: &DatabaseConnection) -> Result<(u64, u64)> {
    Ok((
        claims::purge_expired_claims(db).await?,
        bindings::purge_expired_attempts(db).await?,
    ))
}
