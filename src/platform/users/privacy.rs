use std::{collections::HashMap, sync::Arc};

use loco_rs::app::AppContext;
use serde::Deserialize;

use crate::{
    dtos::profile_privacy::{Consent, Consents, PersonalData},
    models::{
        miniapp_privacy::{
            AVATAR, NICKNAME, PHONE, PrivacyError, PrivacyNotice, Purpose, Result, Subject,
        },
        miniapp_profile::Profile,
    },
    platform::{
        applications::AppId, auth::Authenticated, runtime::PlatformRuntime, settings::Object,
    },
    telemetry::LogDomain,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PrivacySettings {
    pub version: String,
    purposes: Vec<Object<Purpose>>,
}

impl PrivacySettings {
    pub fn is_valid(&self, phone: bool, avatar: bool) -> bool {
        let bounded = |text: &str, max: usize| {
            !text.trim().is_empty() && text.len() <= max && !text.contains('\0')
        };
        valid_version(&self.version)
            && self.purposes.len() == 1 + usize::from(phone) + usize::from(avatar)
            && self
                .purposes
                .iter()
                .filter(|Object(p)| p.id == NICKNAME)
                .count()
                == 1
            && self
                .purposes
                .iter()
                .filter(|Object(p)| p.id == PHONE)
                .count()
                == usize::from(phone)
            && self
                .purposes
                .iter()
                .filter(|Object(p)| p.id == AVATAR)
                .count()
                == usize::from(avatar)
            && self.purposes.iter().all(|Object(p)| {
                bounded(&p.description, 1024)
                    && (1..=8).contains(&p.data_types.len())
                    && p.data_types.iter().all(|text| bounded(text, 64))
            })
    }

    pub fn into_publication(self, app: AppId, avatar: bool) -> Publication {
        Publication {
            app,
            version: self.version,
            avatar,
            purposes: self
                .purposes
                .into_iter()
                .map(|Object(purpose)| purpose)
                .collect(),
        }
    }
}

pub(crate) struct Publication {
    pub app: AppId,
    pub avatar: bool,
    version: String,
    purposes: Vec<Purpose>,
}

impl Publication {
    pub async fn publish(&self, txn: &sea_orm::DatabaseTransaction) -> Result<()> {
        PrivacyNotice::publish(txn, self.app, &self.version, &self.purposes).await
    }
}

pub(crate) struct Privacy(HashMap<AppId, (String, bool)>);

impl Privacy {
    pub fn prepare(publications: &[Publication]) -> Self {
        Self(
            publications
                .iter()
                .map(|p| (p.app, (p.version.clone(), p.avatar)))
                .collect(),
        )
    }

    pub fn get(ctx: &AppContext, app: AppId) -> Result<Arc<Self>> {
        PlatformRuntime::get(ctx)
            .map(|runtime| Arc::clone(&runtime.privacy))
            .filter(|privacy| privacy.0.contains_key(&app))
            .ok_or(PrivacyError::NotFound)
    }

    pub fn permits_avatar(&self, app: AppId) -> bool {
        self.0.get(&app).is_some_and(|(_, avatar)| *avatar)
    }

    pub async fn notice(
        &self,
        db: &impl sea_orm::ConnectionTrait,
        app: AppId,
    ) -> Result<PrivacyNotice> {
        PrivacyNotice::current(db, app)
            .await?
            .filter(|notice| {
                self.0
                    .get(&app)
                    .is_some_and(|(version, _)| *version == notice.version)
            })
            .ok_or(PrivacyError::NotFound)
    }

    pub async fn consents(&self, ctx: &AppContext, actor: &Authenticated) -> Result<Consents> {
        let subject = Subject::for_read(&ctx.db, actor).await?;
        let notice = PrivacyNotice::current(&subject.db, actor.app_id())
            .await?
            .ok_or(PrivacyError::NotFound)?;
        let copy = consent_projection(&subject, notice).await?;
        subject.commit().await?;
        Ok(copy)
    }

    pub async fn consent(
        &self,
        ctx: &AppContext,
        actor: &Authenticated,
        purpose: &str,
        version: Option<&str>,
    ) -> Result<()> {
        let subject = Subject::for_write(&ctx.db, actor).await?;
        // 撤回是本人权利：滚动发布期间旧实例也不能阻止撤回，且撤回覆盖旧版同用途。
        let notice = PrivacyNotice::current(&subject.db, actor.app_id())
            .await?
            .ok_or(PrivacyError::NotFound)?;
        if !notice.allows(purpose) {
            return Err(PrivacyError::NotFound);
        }
        if version.is_some_and(|version| {
            version != notice.version
                || !self
                    .0
                    .get(&actor.app_id())
                    .is_some_and(|(version, _)| *version == notice.version)
        }) {
            return Err(PrivacyError::Conflict);
        }
        subject
            .set_consent(&notice.version, purpose, version.is_some())
            .await?;
        if version.is_none() {
            match purpose {
                PHONE => super::phone::invalidate_in_transaction(&subject).await?,
                AVATAR => super::avatar::clear_in(&subject).await?,
                _ => (),
            }
        }
        let granted = version.is_some();
        subject.commit().await?;
        // 同意与撤回都必须留痕：撤回会连带清掉手机号与头像，出问题要能定位是哪一次。
        crate::log_info!(
            LogDomain::PLATFORM,
            purpose,
            granted,
            "privacy_consent_changed"
        );
        Ok(())
    }

    pub async fn copy(&self, ctx: &AppContext, actor: &Authenticated) -> Result<PersonalData> {
        let subject = Subject::for_read(&ctx.db, actor).await?;
        let mut profile = Profile::read(&subject).await?;
        super::avatar::project(ctx, actor.app_id(), &subject, &mut profile, true).await?;
        let notice = PrivacyNotice::current(&subject.db, actor.app_id())
            .await?
            .ok_or(PrivacyError::NotFound)?;
        let consents = consent_projection(&subject, notice).await?;
        let phone = match super::phone::Phones::get(ctx, actor.app_id()) {
            Some(phones) => phones.own_copy(&subject, actor.app_id()).await?,
            None => None,
        };
        actor.revalidate(&subject.db).await?;
        subject.commit().await?;
        Ok(PersonalData {
            profile,
            consents,
            phone: phone.map(Into::into),
        })
    }

    pub async fn erase(ctx: &AppContext, actor: &Authenticated) -> Result<()> {
        let subject = Subject::for_write(&ctx.db, actor).await?;
        super::phone::invalidate_in_transaction(&subject).await?;
        super::avatar::clear_in(&subject).await?;
        subject.erase().await?;
        subject.commit().await?;
        crate::log_info!(LogDomain::PLATFORM, "personal_data_erased");
        Ok(())
    }
}

async fn consent_projection(subject: &Subject, notice: PrivacyNotice) -> Result<Consents> {
    let mut consents = Vec::with_capacity(notice.purposes.len());
    for purpose in notice.purposes {
        let granted = subject
            .grant_event(&notice.version, &purpose.id)
            .await?
            .is_some();
        consents.push(Consent {
            purpose: purpose.id,
            granted,
        });
    }
    Ok(Consents {
        version: notice.version,
        consents,
    })
}

pub(crate) fn valid_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 64
        && version.as_bytes()[0].is_ascii_alphanumeric()
        && version
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}
