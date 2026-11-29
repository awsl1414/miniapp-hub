use loco_rs::{Error, Result};
use serde::Deserialize;

use crate::{
    mailers::operations::SmtpSettings,
    platform::settings::{Object, SecretRef},
};

use super::templates::{EnvironmentLabel, Event};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct NotificationSettings {
    enabled: bool,
    smoke_enabled: bool,
    environment_label: String,
    #[serde(deserialize_with = "crate::platform::settings::object")]
    routes: Routes,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
struct Routes {
    #[serde(deserialize_with = "present")]
    ops_maintenance: Option<Object<Route>>,
    #[serde(deserialize_with = "present")]
    smoke_sink: Option<Object<Route>>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Route {
    #[serde(deserialize_with = "present")]
    smtp: Option<Object<SmtpSettings>>,
    #[serde(deserialize_with = "present")]
    telegram: Option<Object<TelegramSettings>>,
    #[serde(deserialize_with = "present")]
    bark: Option<Object<BarkSettings>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TelegramSettings {
    pub bot_token_env: SecretRef,
    pub chat_id_env: SecretRef,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BarkSettings {
    pub origin_env: SecretRef,
    pub device_key_env: SecretRef,
}

impl NotificationSettings {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.enabled && self.label().is_none() {
            return Err(Error::string("通知部署环境标签无效"));
        }
        for route in [
            self.routes.ops_maintenance.as_ref(),
            self.routes.smoke_sink.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if route.0.is_empty() {
                return Err(Error::string("通知目标至少需要声明一个渠道"));
            }
        }
        if self.enabled && self.smoke_enabled && self.routes.smoke_sink.is_none() {
            return Err(Error::string("通知样例需要独立目标"));
        }
        if let (Some(ops), Some(smoke)) = (&self.routes.ops_maintenance, &self.routes.smoke_sink)
            && (ops
                .0
                .smtp()
                .zip(smoke.0.smtp())
                .is_some_and(|(a, b)| a.same_recipient_ref(b))
                || ops
                    .0
                    .telegram()
                    .zip(smoke.0.telegram())
                    .is_some_and(|(a, b)| {
                        a.chat_id_env == b.chat_id_env || a.bot_token_env == b.bot_token_env
                    })
                || ops
                    .0
                    .bark()
                    .zip(smoke.0.bark())
                    .is_some_and(|(a, b)| a.device_key_env == b.device_key_env))
        {
            return Err(Error::string("通知样例与维护须使用独立秘密引用"));
        }
        Ok(())
    }

    pub(super) fn label(&self) -> Option<EnvironmentLabel<'_>> {
        EnvironmentLabel::new(&self.environment_label)
    }

    pub(super) fn route(&self, event: Event) -> Option<&Route> {
        if !self.enabled {
            return None;
        }
        match event {
            Event::SessionPurgeUnconfirmed => self.routes.ops_maintenance.as_ref(),
            Event::ConfigSmoke if self.smoke_enabled => self.routes.smoke_sink.as_ref(),
            Event::ConfigSmoke => None,
        }
        .map(|route| &route.0)
    }
}

impl Route {
    fn is_empty(&self) -> bool {
        self.smtp.is_none() && self.telegram.is_none() && self.bark.is_none()
    }

    pub(super) fn smtp(&self) -> Option<&SmtpSettings> {
        self.smtp.as_ref().map(|config| &config.0)
    }

    pub(super) fn telegram(&self) -> Option<&TelegramSettings> {
        self.telegram.as_ref().map(|config| &config.0)
    }

    pub(super) fn bark(&self) -> Option<&BarkSettings> {
        self.bark.as_ref().map(|config| &config.0)
    }
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<Object<T>>, D::Error> {
    Object::deserialize(d).map(Some)
}
