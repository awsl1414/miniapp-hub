use std::{
    collections::{BTreeMap, HashSet},
    fmt,
    marker::PhantomData,
    time::Duration,
};

use loco_rs::{Error, Result, config::Config};
use sea_orm::prelude::Uuid;
use serde::{
    Deserialize, Deserializer,
    de::{self, DeserializeOwned},
};

use super::{
    applications::{AppId, Binding, Product, ProductBindings, validate_bindings},
    notifications::settings::NotificationSettings,
    users::{phone::PhoneSettings, privacy::PrivacySettings},
};
use crate::{
    integrations::{
        redis::RedisFailure,
        storage::local::private_root,
        wechat::{DEFAULT_EXCHANGE_TIMEOUT, SecretReader, media_safety::ReviewOrigin},
    },
    miniapps::precision_speed::candidates::CandidateSettings,
};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Settings<P: Default> {
    products: Object<P>,
    #[serde(deserialize_with = "object")]
    platform: PlatformSettings,
    #[serde(deserialize_with = "object")]
    precision_speed_catalog: PrecisionSpeedCatalogSettings,
    #[serde(rename = "telemetry")]
    _telemetry: Option<de::IgnoredAny>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct TelemetrySettings {
    pub otlp_traces_endpoint: String,
}

impl TelemetrySettings {
    pub(crate) fn parse(config: &Config) -> Result<Self> {
        #[derive(Deserialize)]
        struct Settings {
            #[serde(default)]
            telemetry: TelemetrySettings,
        }

        config
            .settings::<Settings>()
            .map(|settings| settings.telemetry)
            .map_err(|_| Error::string("链路追踪配置格式无效"))
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct PlatformSettings {
    apps: Vec<Object<AppSettings>>,
    #[serde(deserialize_with = "object")]
    private_files: FileSettings,
    #[serde(deserialize_with = "object")]
    notifications: NotificationSettings,
    #[serde(deserialize_with = "object")]
    redis: RedisSettings,
    #[serde(deserialize_with = "object")]
    speed_test_candidates: CandidateSettings,
    code_exchange_timeout_ms: u64,
}

impl Default for PlatformSettings {
    fn default() -> Self {
        Self {
            apps: Vec::new(),
            private_files: FileSettings::default(),
            notifications: NotificationSettings::default(),
            redis: RedisSettings::default(),
            speed_test_candidates: CandidateSettings::default(),
            code_exchange_timeout_ms: DEFAULT_EXCHANGE_TIMEOUT.as_millis() as u64,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct PrecisionSpeedCatalogSettings {
    sync_enabled: bool,
    health_enabled: bool,
    health_slot: Option<std::path::PathBuf>,
    health_endpoints: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct FileSettings {
    enabled: bool,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RedisSettings {
    enabled: bool,
    #[serde(deserialize_with = "present_secret_ref")]
    uri_env: Option<SecretRef>,
}

pub(crate) fn present_secret_ref<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<SecretRef>, D::Error> {
    SecretRef::deserialize(deserializer).map(Some)
}

pub(crate) enum ValidatedRedis {
    Disabled,
    Enabled(SecretRef),
}

impl RedisSettings {
    fn validate(self) -> Result<ValidatedRedis> {
        if self
            .uri_env
            .as_ref()
            .is_some_and(|reference| !reference.is_uppercase())
        {
            return Err(Error::wrap(RedisFailure::InvalidConfig));
        }
        if self.enabled {
            self.uri_env
                .map(ValidatedRedis::Enabled)
                .ok_or_else(|| Error::wrap(RedisFailure::InvalidConfig))
        } else {
            Ok(ValidatedRedis::Disabled)
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppSettings {
    key: String,
    id: Uuid,
    enabled: bool,
    #[serde(default, deserialize_with = "present_product")]
    product: Option<Product>,
    wechat: Object<WechatDeclaration>,
    #[serde(default, deserialize_with = "object")]
    capabilities: Capabilities,
}

fn present_product<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<Product>, D::Error> {
    Product::try_from(String::deserialize(deserializer)?.as_str())
        .map(Some)
        .map_err(de::Error::custom)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WechatDeclaration {
    app_id: String,
    pub secret_env: SecretRef,
    #[serde(default)]
    pub stable_token: bool,
    #[serde(default, deserialize_with = "present_object")]
    pub callback: Option<CallbackSettings>,
}

pub(crate) struct WechatSettings {
    pub secret_env: SecretRef,
    pub stable_token: bool,
    pub callback: Option<CallbackSettings>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CallbackSettings {
    pub token_env: SecretRef,
    pub encoding_aes_key_env: SecretRef,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Capabilities {
    pub text_safety: bool,
    #[serde(deserialize_with = "present_object")]
    pub media_review: Option<MediaReviewSettings>,
    pub speed_test_candidates: bool,
    pub customer_service_inbox: bool,
    #[serde(deserialize_with = "present_object")]
    pub profile_privacy: Option<PrivacySettings>,
    #[serde(deserialize_with = "present_object")]
    pub phone_verification: Option<PhoneSettings>,
    pub profile_avatar: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MediaReviewSettings {
    pub origin: String,
}

pub(crate) struct ValidatedPlatform {
    pub bindings: Vec<Binding>,
    pub products: ProductBindings,
    app_secret_refs: HashSet<SecretRef>,
    pub enabled: Vec<EnabledSettings>,
    pub private_files: bool,
    pub notifications: NotificationSettings,
    pub redis: ValidatedRedis,
    pub speed_test_candidates: CandidateSettings,
    pub precision_speed_catalog_sync_enabled: bool,
    pub precision_speed_catalog_health_enabled: bool,
    pub precision_speed_catalog_health_slot: Option<std::path::PathBuf>,
    pub precision_speed_catalog_health_endpoints: Vec<String>,
    code_exchange_timeout_ms: u64,
}

pub(crate) struct EnabledSettings {
    pub binding: Binding,
    pub wechat: WechatSettings,
    pub capabilities: Capabilities,
}

#[derive(Clone, Deserialize, PartialEq, Eq, Hash)]
#[serde(try_from = "String")]
pub(crate) struct SecretRef(String);

impl TryFrom<String> for SecretRef {
    type Error = &'static str;

    fn try_from(name: String) -> std::result::Result<Self, Self::Error> {
        let mut bytes = name.bytes();
        if !matches!(bytes.next(), Some(b'A'..=b'Z' | b'a'..=b'z' | b'_'))
            || !bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return Err("秘密引用格式无效");
        }
        Ok(Self(name))
    }
}

impl SecretRef {
    pub(crate) fn is_uppercase(&self) -> bool {
        !self.0.bytes().any(|byte| byte.is_ascii_lowercase())
    }

    pub fn read(&self, reader: &dyn SecretReader, error: &'static str) -> Result<String> {
        self.read_value(reader).ok_or_else(|| Error::string(error))
    }

    pub fn read_value(&self, reader: &dyn SecretReader) -> Option<String> {
        reader
            .read(&self.0)
            .ok()
            .filter(|value| !value.trim().is_empty())
    }
}

// 平台任务不选择产品；标准启动由 App 提供具体类型并严格校验产品字段。
type UnselectedProducts = BTreeMap<String, serde_json::Value>;

impl<P: Default + DeserializeOwned> Settings<P> {
    fn parse(config: &Config) -> Result<(Self, Vec<Binding>)> {
        let settings = match config.settings.as_ref() {
            None => Settings::default(),
            Some(raw) => object(raw).map_err(|_| Error::string("平台设置格式无效"))?,
        };
        let bindings = settings
            .platform
            .apps
            .iter()
            .map(|Object(app)| {
                AppId::new(app.id)
                    .and_then(|id| Binding::new(id, app.key.clone(), app.wechat.0.app_id.clone()))
            })
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|err| Error::string(&err.to_string()))?;
        validate_bindings(&bindings).map_err(|err| Error::string(&err.to_string()))?;
        Ok((settings, bindings))
    }
}

impl PlatformSettings {
    pub fn validate_reap(config: &Config) -> Result<()> {
        Self::validate_reap_with_products::<UnselectedProducts>(config)
    }

    pub(crate) fn validate_reap_with_products<P: Default + DeserializeOwned>(
        config: &Config,
    ) -> Result<()> {
        let (settings, _) = Settings::<P>::parse(config)?;
        if !settings.platform.private_files.enabled {
            return Err(Error::string("私有文件未启用"));
        }
        validate_private_root(config)
    }

    pub fn parse(config: &Config) -> Result<ValidatedPlatform> {
        Self::parse_with_products::<UnselectedProducts>(config).map(|(platform, _)| platform)
    }

    pub(crate) fn parse_with_products<P: Default + DeserializeOwned>(
        config: &Config,
    ) -> Result<(ValidatedPlatform, P)> {
        let (
            Settings {
                platform,
                products: Object(product_settings),
                precision_speed_catalog,
                ..
            },
            bindings,
        ) = Settings::<P>::parse(config)?;
        let declarations: Vec<_> = platform
            .apps
            .iter()
            .zip(&bindings)
            .map(|(Object(app), binding)| (binding.clone(), app.enabled, app.product))
            .collect();
        let products = ProductBindings::register(&declarations)
            .map_err(|err| Error::string(&err.to_string()))?;
        let mut app_secret_refs = HashSet::new();
        for Object(app) in &platform.apps {
            let wechat = &app.wechat.0;
            app_secret_refs.insert(wechat.secret_env.clone());
            if let Some(callback) = &wechat.callback {
                app_secret_refs.insert(callback.token_env.clone());
                app_secret_refs.insert(callback.encoding_aes_key_env.clone());
            }
            if let Some(phone) = &app.capabilities.phone_verification {
                app_secret_refs.insert(phone.claim_key_env.clone());
            }
        }
        let redis = platform.redis.validate()?;
        platform.notifications.validate()?;
        let mut enabled = Vec::new();
        for (Object(app), binding) in platform.apps.into_iter().zip(&bindings) {
            let Object(WechatDeclaration {
                secret_env,
                stable_token,
                callback,
                ..
            }) = app.wechat;
            let wechat = WechatSettings {
                secret_env,
                stable_token,
                callback,
            };
            let capabilities = app.capabilities;
            let callback = wechat.callback.as_ref();
            if !app.enabled
                && (wechat.stable_token
                    || callback.is_some()
                    || capabilities.speed_test_candidates
                    || capabilities.media_review.is_some()
                    || capabilities.text_safety
                    || capabilities.customer_service_inbox
                    || capabilities.profile_privacy.is_some()
                    || capabilities.phone_verification.is_some()
                    || capabilities.profile_avatar)
            {
                return Err(Error::string("停用的小程序不得声明启用能力"));
            }
            if let Some(media) = &capabilities.media_review
                && (!platform.private_files.enabled
                    || !wechat.stable_token
                    || callback.is_none()
                    || ReviewOrigin::from_system_config(&media.origin).is_err())
            {
                return Err(Error::string(
                    "微信图片审核需要私有文件、稳定凭证、安全回调和专用 HTTPS 源",
                ));
            }
            if capabilities.text_safety && !wechat.stable_token {
                return Err(Error::string("微信文本审核需要启用稳定凭证"));
            }
            if capabilities.customer_service_inbox && callback.is_none() {
                return Err(Error::string("程序客服需要安全回调绑定"));
            }
            if let Some(callback) = callback
                && (!callback.token_env.is_uppercase()
                    || !callback.encoding_aes_key_env.is_uppercase()
                    || callback.token_env == callback.encoding_aes_key_env
                    || callback.token_env == wechat.secret_env
                    || callback.encoding_aes_key_env == wechat.secret_env)
            {
                return Err(Error::string("微信回调需要独立的大写秘密引用"));
            }
            if capabilities.profile_avatar
                && (capabilities.media_review.is_none() || capabilities.profile_privacy.is_none())
            {
                return Err(Error::string("头像需要同应用图片审核和隐私声明"));
            }
            if capabilities.profile_privacy.as_ref().is_some_and(|notice| {
                !notice.is_valid(
                    capabilities.phone_verification.is_some(),
                    capabilities.profile_avatar,
                )
            }) {
                return Err(Error::string("小程序资料隐私声明无效"));
            }
            if let Some(phone) = &capabilities.phone_verification
                && (!wechat.stable_token
                    || capabilities.profile_privacy.is_none()
                    || !phone.claim_key_env.is_uppercase())
            {
                return Err(Error::string(
                    "手机号能力需要同应用稳定凭证、隐私声明和独立秘密引用",
                ));
            }
            if app.enabled {
                enabled.push(EnabledSettings {
                    binding: binding.clone(),
                    wechat,
                    capabilities,
                });
            }
        }
        Ok((
            ValidatedPlatform {
                bindings,
                products,
                app_secret_refs,
                enabled,
                private_files: platform.private_files.enabled,
                redis,
                notifications: platform.notifications,
                speed_test_candidates: platform.speed_test_candidates,
                precision_speed_catalog_sync_enabled: precision_speed_catalog.sync_enabled,
                precision_speed_catalog_health_enabled: precision_speed_catalog.health_enabled,
                precision_speed_catalog_health_slot: precision_speed_catalog.health_slot,
                precision_speed_catalog_health_endpoints: precision_speed_catalog.health_endpoints,
                code_exchange_timeout_ms: platform.code_exchange_timeout_ms,
            },
            product_settings,
        ))
    }
}

fn validate_private_root(config: &Config) -> Result<()> {
    private_root(&config.storage)
        .map(|_| ())
        .map_err(|_| Error::string("私有文件需要独占绝对 Local 根目录"))
}

impl ValidatedPlatform {
    pub(crate) fn is_independent_app_secret(&self, reference: &SecretRef) -> bool {
        reference.is_uppercase() && !self.app_secret_refs.contains(reference)
    }

    pub fn validate_start(&self, config: &Config) -> Result<Option<Duration>> {
        let budget = self.exchange_budget(config)?;
        if self.private_files {
            validate_private_root(config)?;
        }
        self.speed_test_candidates.validate()?;
        for app in &self.enabled {
            if let Some(phone) = &app.capabilities.phone_verification {
                phone.validate_keyring(&app.wechat)?;
            }
        }
        Ok(budget)
    }

    pub fn validate_standard_callbacks(&self) -> Result<()> {
        if self.enabled.iter().any(|app| {
            app.wechat.callback.is_some()
                && !app.capabilities.customer_service_inbox
                && app.capabilities.media_review.is_none()
        }) {
            return Err(Error::string("已启用的微信回调应用缺少消费者"));
        }
        Ok(())
    }

    fn exchange_budget(&self, config: &Config) -> Result<Option<Duration>> {
        if self.enabled.is_empty() {
            return Ok(None);
        }
        let budget = self.code_exchange_timeout_ms;
        if budget == 0
            || config
                .server
                .middlewares
                .timeout_request
                .as_ref()
                .is_none_or(|timeout| !timeout.enable || budget >= timeout.timeout)
        {
            return Err(Error::string(
                "微信兑换预算必须大于零且小于启用的请求总预算",
            ));
        }
        Ok(Some(Duration::from_millis(budget)))
    }
}

#[derive(Default)]
pub(crate) struct Object<T>(pub T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        object(deserializer).map(Self)
    }
}

// Serde 的结构体也可接受位置数组；平台设置只允许键值映射。
pub(crate) fn object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> std::result::Result<T, D::Error> {
    struct Map<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>> de::Visitor<'de> for Map<T> {
        type Value = T;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("键值映射")
        }
        fn visit_map<A: de::MapAccess<'de>>(self, map: A) -> std::result::Result<T, A::Error> {
            T::deserialize(de::value::MapAccessDeserializer::new(map))
        }
    }
    deserializer.deserialize_map(Map(PhantomData))
}

fn present_object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> std::result::Result<Option<T>, D::Error> {
    object(deserializer).map(Some)
}
