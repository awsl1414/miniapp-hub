use std::{collections::HashMap, sync::Arc};

use loco_rs::{Error, app::AppContext};
use sea_orm::TransactionTrait;
use serde::Deserialize;

use crate::{
    dtos::profile_privacy::{Consent, Consents, PersonalData},
    models::{
        miniapp_privacy::{NICKNAME, PrivacyError, PrivacyNotice, Purpose, Result, Subject},
        miniapp_profile::Profile,
    },
    platform::{
        applications::AppId,
        auth::{Authenticated, Sessions},
    },
};

#[derive(Default, Deserialize)]
struct Settings {
    #[serde(default)]
    miniapp_profile_privacy: HashMap<String, AppSettings>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppSettings {
    version: String,
    purposes: Vec<Purpose>,
}

pub(crate) struct Privacy(HashMap<AppId, String>);

impl Privacy {
    pub async fn initialize(ctx: &AppContext) -> loco_rs::Result<()> {
        let invalid = || Error::string("小程序资料隐私配置无效或声明版本已发布");
        let settings = ctx.config.settings::<Settings>().map_err(|_| invalid())?;
        if settings.miniapp_profile_privacy.is_empty() {
            return Ok(());
        }
        let sessions = Sessions::get(ctx).ok_or_else(invalid)?;
        let mut publications = Vec::new();
        for (key, settings) in settings.miniapp_profile_privacy {
            let app = sessions.resolve(&key).ok_or_else(invalid)?;
            if !valid_settings(&settings) {
                return Err(invalid());
            }
            publications.push((app.id(), settings));
        }
        publications.sort_by_key(|(id, _)| *id);
        let txn = ctx.db.begin().await.map_err(|_| invalid())?;
        let mut enabled = HashMap::new();
        for (app, settings) in publications {
            PrivacyNotice::publish(&txn, app, &settings.version, &settings.purposes)
                .await
                .map_err(|_| invalid())?;
            enabled.insert(app, settings.version);
        }
        txn.commit().await.map_err(|_| invalid())?;
        ctx.shared_store.insert(Arc::new(Self(enabled)));
        Ok(())
    }

    pub fn get(ctx: &AppContext, app: AppId) -> Result<Arc<Self>> {
        ctx.shared_store
            .get::<Arc<Self>>()
            .filter(|privacy| privacy.0.contains_key(&app))
            .ok_or(PrivacyError::NotFound)
    }

    pub async fn notice(
        &self,
        db: &impl sea_orm::ConnectionTrait,
        app: AppId,
    ) -> Result<PrivacyNotice> {
        PrivacyNotice::current(db, app)
            .await?
            .filter(|notice| self.0.get(&app) == Some(&notice.version))
            .ok_or(PrivacyError::NotFound)
    }

    pub async fn consents(&self, ctx: &AppContext, actor: &Authenticated) -> Result<Consents> {
        let subject = Subject::lock(&ctx.db, actor).await?;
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
        let subject = Subject::lock(&ctx.db, actor).await?;
        // 撤回是本人权利：滚动发布期间旧实例也不能阻止撤回，且撤回覆盖旧版同用途。
        let notice = PrivacyNotice::current(&subject.db, actor.app_id())
            .await?
            .ok_or(PrivacyError::NotFound)?;
        if !notice.allows(purpose) {
            return Err(PrivacyError::NotFound);
        }
        if version.is_some_and(|version| {
            version != notice.version || self.0.get(&actor.app_id()) != Some(&notice.version)
        }) {
            return Err(PrivacyError::Conflict);
        }
        subject
            .set_consent(&notice.version, purpose, version.is_some())
            .await?;
        subject.commit().await
    }

    pub async fn copy(&self, ctx: &AppContext, actor: &Authenticated) -> Result<PersonalData> {
        let subject = Subject::lock(&ctx.db, actor).await?;
        let profile = Profile::read(&subject).await?;
        let notice = PrivacyNotice::current(&subject.db, actor.app_id())
            .await?
            .ok_or(PrivacyError::NotFound)?;
        let consents = consent_projection(&subject, notice).await?;
        subject.commit().await?;
        Ok(PersonalData {
            profile,
            consents,
            phone: (),
        })
    }

    pub async fn erase(ctx: &AppContext, actor: &Authenticated) -> Result<()> {
        let subject = Subject::lock(&ctx.db, actor).await?;
        subject.erase().await?;
        subject.commit().await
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

fn valid_settings(settings: &AppSettings) -> bool {
    let [purpose] = settings.purposes.as_slice() else {
        return false;
    };
    let bounded = |text: &str, max: usize| {
        !text.trim().is_empty() && text.len() <= max && !text.contains('\0')
    };
    valid_version(&settings.version)
        && purpose.id == NICKNAME
        && bounded(&purpose.description, 1024)
        && (1..=8).contains(&purpose.data_types.len())
        && purpose.data_types.iter().all(|text| bounded(text, 64))
}
