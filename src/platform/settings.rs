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
    users::{
        phone::{PhoneDomains, PhoneSettings},
        privacy::{PrivacyDomains, PrivacySettings},
    },
};
use crate::integrations::{
    redis::RedisFailure,
    storage::local::private_root,
    wechat::{SecretReader, media_safety::ReviewOrigin},
};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Settings<P: Default> {
    products: Object<P>,
    #[serde(deserialize_with = "object")]
    platform: PlatformSettings,
    #[serde(rename = "telemetry")]
    _telemetry: Option<de::IgnoredAny>,
    /// 日志域级别由 telemetry 自己解析，平台设置只做到不当成未知字段。
    #[serde(rename = "logging")]
    _logging: Option<de::IgnoredAny>,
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

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct PlatformSettings {
    apps: Vec<Object<AppSettings>>,
    #[serde(deserialize_with = "object")]
    private_files: FileSettings,
    #[serde(deserialize_with = "object")]
    redis: RedisSettings,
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
    /// 平台域声明；不写的域按「开」处理。
    #[serde(default, deserialize_with = "object")]
    platform: PlatformDomains,
    /// 应用级私有文件域，与 `platform` 平级：它管「本应用是否暴露文件接口」，
    /// `platform.private_files.enabled` 管「本部署是否配好独占私有存储」，两者风险不同。
    #[serde(default, deserialize_with = "object")]
    files: Domain,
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

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CallbackSettings {
    pub token_env: SecretRef,
    pub encoding_aes_key_env: SecretRef,
}

/// 单个域的开关。`enabled` 缺省为开；`None` 只表示「没写」，用于识别停用应用是否
/// 显式声明了能力。
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Domain {
    pub enabled: Option<bool>,
}

impl Domain {
    fn enabled(&self) -> bool {
        self.enabled.unwrap_or(true)
    }

    fn is_declared(&self) -> bool {
        self.enabled.is_some()
    }
}

/// 平台域声明：域 = API 模块。
///
/// 域的 `enabled` 只说「要不要」，域内容（`version`、`purposes`、`origin`、密钥引用）
/// 说「填什么」。两者分开表达，内容写错按内容错误报，不会被解释成「域没开」。
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct PlatformDomains {
    auth: Domain,
    content_safety: ContentSafetyDomains,
    customer_service: Domain,
    profile: ProfileDomains,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ContentSafetyDomains {
    pub enabled: Option<bool>,
    pub text: Domain,
    pub media: MediaDomains,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ProfileDomains {
    pub privacy: PrivacyDomains,
    pub phone: PhoneDomains,
    pub avatar: Domain,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct MediaDomains {
    pub enabled: Option<bool>,
    /// 微信抓图回源地址；只有媒体审核装配时才使用。
    origin: Option<String>,
}

impl ContentSafetyDomains {
    fn enabled(&self) -> bool {
        self.enabled.unwrap_or(true)
    }

    fn is_declared(&self) -> bool {
        self.enabled.is_some()
            || self.text.is_declared()
            || self.media.enabled.is_some()
            || self.media.origin.is_some()
    }
}

impl MediaDomains {
    fn enabled(&self) -> bool {
        self.enabled.unwrap_or(true)
    }
}
pub(crate) struct ValidatedPlatform {
    pub bindings: Vec<Binding>,
    pub products: ProductBindings,
    app_secret_refs: HashSet<SecretRef>,
    pub enabled: Vec<EnabledSettings>,
    pub private_files: bool,
    pub redis: ValidatedRedis,
}

/// 域已启用但依赖不满足时的原因闭集。
///
/// 新增原因必须同时改这里与设计文档：告警规则按这些字面量聚合，拼接动态字符串会
/// 让规则随文案漂移。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SkipReason {
    MissingStableToken,
    MissingCallback,
    MissingPrivateFiles,
    InvalidOrigin,
    MissingSecret,
}

impl SkipReason {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::MissingStableToken => "missing_stable_token",
            Self::MissingCallback => "missing_callback",
            Self::MissingPrivateFiles => "missing_private_files",
            Self::InvalidOrigin => "invalid_origin",
            Self::MissingSecret => "missing_secret",
        }
    }
}

/// 域的稳定名称：日志、能力发现与配置键共用同一套字面量。
pub(crate) mod domain {
    pub(crate) const AUTH: &str = "auth";
    pub(crate) const CONTENT_SAFETY_TEXT: &str = "content_safety.text";
    pub(crate) const CONTENT_SAFETY_MEDIA: &str = "content_safety.media";
    pub(crate) const CUSTOMER_SERVICE: &str = "customer_service";
    pub(crate) const PROFILE_PRIVACY: &str = "profile.privacy";
    pub(crate) const PROFILE_PHONE: &str = "profile.phone";
    pub(crate) const PROFILE_AVATAR: &str = "profile.avatar";
    pub(crate) const FILES: &str = "files";
}

/// 一个应用的实际装配结果。
///
/// `domains` 是下游消费的能力视图；`assembled`/`skipped`/`disabled` 是给启动日志和
/// 能力发现用的同一份事实，三者在装配时就已互斥定好，不在请求期重新推导。
pub(crate) struct Assembly {
    pub domains: Domains,
    pub assembled: Vec<&'static str>,
    pub skipped: Vec<(&'static str, SkipReason)>,
    pub disabled: Vec<&'static str>,
}

pub(crate) struct EnabledSettings {
    pub binding: Binding,
    pub wechat: WechatSettings,
    pub assembly: Assembly,
}

impl EnabledSettings {
    pub(crate) fn domains(&self) -> &Domains {
        &self.assembly.domains
    }
}

/// 装配后的能力视图。字段含义与请求期判断一致：`None`/`false` 表示该能力不可用，
/// 调用方不得把它当作「暂时未知」。
#[derive(Default)]
pub(crate) struct Domains {
    pub text_safety: bool,
    pub media_review: Option<MediaReviewSettings>,
    pub customer_service_inbox: bool,
    pub profile_privacy: Option<PrivacySettings>,
    pub phone_verification: Option<PhoneSettings>,
    pub profile_avatar: bool,
    pub files: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MediaReviewSettings {
    pub origin: String,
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
            Some(raw) => {
                // 旧键在类型化解析前就拦下：`deny_unknown_fields` 只说「未知字段」，
                // 而部署方需要的是「这个词已经搬到哪」。
                reject_legacy_capabilities(raw)?;
                reject_unknown_product(raw)?;
                object(raw).map_err(|_| Error::string("平台设置格式无效"))?
            }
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
            for reference in app.platform.profile.phone.secret_refs() {
                app_secret_refs.insert(reference);
            }
        }
        let redis = platform.redis.validate()?;
        let private_files = platform.private_files.enabled;
        let mut enabled = Vec::new();
        for (Object(app), binding) in platform.apps.into_iter().zip(&bindings) {
            let wechat = WechatSettings {
                secret_env: app.wechat.0.secret_env.clone(),
                stable_token: app.wechat.0.stable_token,
                callback: app.wechat.0.callback.clone(),
            };
            if !app.enabled {
                require_no_declaration(&app)?;
                continue;
            }
            validate_callback_secrets(&wechat)?;
            let assembly = assemble(&app, &wechat, private_files)?;
            enabled.push(EnabledSettings {
                binding: binding.clone(),
                wechat,
                assembly,
            });
        }
        Ok((
            ValidatedPlatform {
                bindings,
                products,
                app_secret_refs,
                enabled,
                private_files,
                redis,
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

/// 旧 `capabilities` 键的迁移去向。旧键写入即拒启，不做别名、不做双读。
const LEGACY_CAPABILITIES: &[(&str, &str)] = &[
    ("text_safety", "platform.content_safety.text.enabled"),
    ("media_review", "platform.content_safety.media"),
    (
        "customer_service_inbox",
        "platform.customer_service.enabled",
    ),
    ("profile_privacy", "platform.profile.privacy"),
    ("phone_verification", "platform.profile.phone"),
    ("profile_avatar", "platform.profile.avatar.enabled"),
];

/// 在类型化解析前拦住旧 `capabilities` 块，并逐项给出新键路径。
///
/// 一次列出全部旧键而不是修一个报一个：部署方只迁一次，不该靠重启发现第二个。
fn reject_legacy_capabilities(settings: &serde_json::Value) -> Result<()> {
    let Some(apps) = settings
        .get("platform")
        .and_then(|platform| platform.get("apps"))
        .and_then(serde_json::Value::as_array)
    else {
        return Ok(());
    };
    let mut found: Vec<String> = Vec::new();
    for app in apps {
        let Some(capabilities) = app.get("capabilities") else {
            continue;
        };
        let keys: Vec<&String> = capabilities
            .as_object()
            .map(|object| object.keys().collect())
            .unwrap_or_default();
        if keys.is_empty() {
            found.push("capabilities（空块）已删除，改用 platform.* 与 files".to_owned());
        }
        for key in keys {
            match LEGACY_CAPABILITIES
                .iter()
                .find(|(legacy, _)| legacy == key)
                .map(|(_, new)| *new)
            {
                Some(new) => found.push(format!("capabilities.{key} → {new}")),
                None => found.push(format!(
                    "capabilities.{key} 没有对应新键；能力清单见 docs/platform-configuration.md"
                )),
            }
        }
    }
    if found.is_empty() {
        return Ok(());
    }
    found.dedup();
    Err(Error::string(&format!(
        "旧配置键 capabilities 已退役，按以下路径改写后重启：{}",
        found.join("；")
    )))
}

/// 在类型化解析前核对 `apps[].product`，把合法取值直接写进拒启信息。
///
/// 类型化解析的错误会被下面的 `object` 统一成「平台设置格式无效」，部署方看不到
/// 该填什么；产品键是每个应用都要写的字段，写错必须当场知道合法取值。逐应用收集
/// 后一次报全，不留「重启才发现第二个应用也写错」。
fn reject_unknown_product(settings: &serde_json::Value) -> Result<()> {
    let Some(apps) = settings
        .get("platform")
        .and_then(|platform| platform.get("apps"))
        .and_then(serde_json::Value::as_array)
    else {
        return Ok(());
    };
    let mut found: Vec<String> = Vec::new();
    for app in apps {
        let Some(product) = app.get("product").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if let Err(error) = Product::try_from(product) {
            let key = app
                .get("key")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("（未知应用键）");
            found.push(format!("应用 {key}：{error}"));
        }
    }
    if found.is_empty() {
        return Ok(());
    }
    Err(Error::string(&found.join("；")))
}

/// 安全回调的凭据必须与微信 Secret 独立，且写成大写引用。
///
/// 这与域名无关，属于回调凭据本身的形状要求，所以写在依赖校验之外。
fn validate_callback_secrets(wechat: &WechatSettings) -> Result<()> {
    let Some(callback) = &wechat.callback else {
        return Ok(());
    };
    if !callback.token_env.is_uppercase()
        || !callback.encoding_aes_key_env.is_uppercase()
        || callback.token_env == callback.encoding_aes_key_env
        || callback.token_env == wechat.secret_env
        || callback.encoding_aes_key_env == wechat.secret_env
    {
        return Err(Error::string("微信回调需要独立的大写秘密引用"));
    }
    Ok(())
}

/// 停用的应用不得声明任何能力。
///
/// 默认全开后「没写」等于「开」，所以此处只拒绝显式写在停用应用下的键：这类声明
/// 要么是删应用时漏删，要么是把能力挂错了应用，两种都不该带进运行态。
fn require_no_declaration(app: &AppSettings) -> Result<()> {
    let mut declared = Vec::new();
    let mut note = |key: &str, present: bool| {
        if present {
            declared.push(key.to_owned());
        }
    };
    note("wechat.stable_token", app.wechat.0.stable_token);
    note("wechat.callback", app.wechat.0.callback.is_some());
    let platform = &app.platform;
    note("platform.auth.enabled", platform.auth.is_declared());
    note(
        "platform.content_safety",
        platform.content_safety.is_declared(),
    );
    note(
        "platform.customer_service.enabled",
        platform.customer_service.is_declared(),
    );
    note(
        "platform.profile.privacy",
        platform.profile.privacy.is_declared(),
    );
    note(
        "platform.profile.phone",
        platform.profile.phone.is_declared(),
    );
    note(
        "platform.profile.avatar.enabled",
        platform.profile.avatar.is_declared(),
    );
    note("files.enabled", app.files.is_declared());
    if declared.is_empty() {
        return Ok(());
    }
    Err(Error::string(&format!(
        "停用的小程序不得声明启用能力：{}",
        declared.join("、")
    )))
}

/// 逐域装配：依赖满足就装，缺依赖就跳过，只有配置本身矛盾才拒启。
///
/// 顺序固定为 auth → content_safety → customer_service → profile → files，因为
/// avatar 依赖 media、phone/avatar 依赖 privacy，而 privacy 的 `purposes` 又要按
/// 实际装配的 phone/avatar 校验。下面每一步只决定自己的结果，不回头改前一步。
fn assemble(app: &AppSettings, wechat: &WechatSettings, private_files: bool) -> Result<Assembly> {
    let declared = &app.platform;
    let callback = wechat.callback.is_some();
    let mut domains = Domains::default();
    let mut assembled = Vec::new();
    let mut skipped: Vec<(&'static str, SkipReason)> = Vec::new();
    let mut disabled = Vec::new();

    // auth：只依赖应用登记本身，应用启用即装配。
    if declared.auth.enabled() {
        assembled.push(domain::AUTH);
    } else {
        disabled.push(domain::AUTH);
    }

    // content_safety：文本要稳定票据；图片还要安全回调、私有存储和合法回源地址。
    let safety = &declared.content_safety;
    if !safety.enabled() {
        disabled.extend([domain::CONTENT_SAFETY_TEXT, domain::CONTENT_SAFETY_MEDIA]);
    } else {
        if !safety.text.enabled() {
            disabled.push(domain::CONTENT_SAFETY_TEXT);
        } else if wechat.stable_token {
            domains.text_safety = true;
            assembled.push(domain::CONTENT_SAFETY_TEXT);
        } else {
            skipped.push((domain::CONTENT_SAFETY_TEXT, SkipReason::MissingStableToken));
        }
        if !safety.media.enabled() {
            disabled.push(domain::CONTENT_SAFETY_MEDIA);
        } else if let Some(reason) = media_skip_reason(safety, wechat, private_files) {
            skipped.push((domain::CONTENT_SAFETY_MEDIA, reason));
        } else {
            let origin = safety.media.origin.clone().unwrap_or_default();
            domains.media_review = Some(MediaReviewSettings { origin });
            assembled.push(domain::CONTENT_SAFETY_MEDIA);
        }
    }

    // customer_service：只依赖安全回调。
    if !declared.customer_service.enabled() {
        disabled.push(domain::CUSTOMER_SERVICE);
    } else if callback {
        domains.customer_service_inbox = true;
        assembled.push(domain::CUSTOMER_SERVICE);
    } else {
        skipped.push((domain::CUSTOMER_SERVICE, SkipReason::MissingCallback));
    }

    // profile.privacy：没有外部依赖，但必须有内容才谈得上装配。只登记应用、没配
    // 隐私的部署按未配置处理，而不是替它编一份声明。
    let profile = &declared.profile;
    let privacy_enabled = profile.privacy.enabled() && profile.privacy.is_configured();
    if privacy_enabled {
        assembled.push(domain::PROFILE_PRIVACY);
    } else {
        disabled.push(domain::PROFILE_PRIVACY);
    }
    // 理由闭集里没有「隐私声明没配」这一项；这类部署输入缺口按 `missing_secret`
    // 归类，避免为它新造一个字面量让告警规则漂移（见交付报告的设计问题一节）。
    let missing_privacy = (!privacy_enabled).then_some(SkipReason::MissingSecret);

    // profile.phone：要稳定票据、独立密钥引用和隐私声明。
    if !profile.phone.enabled() {
        disabled.push(domain::PROFILE_PHONE);
    } else if !wechat.stable_token {
        skipped.push((domain::PROFILE_PHONE, SkipReason::MissingStableToken));
    } else if let Some(phone) = profile.phone.content() {
        phone.validate_keyring(wechat)?;
        if let Some(reason) = missing_privacy {
            skipped.push((domain::PROFILE_PHONE, reason));
        } else {
            domains.phone_verification = Some(phone);
            assembled.push(domain::PROFILE_PHONE);
        }
    } else {
        skipped.push((domain::PROFILE_PHONE, SkipReason::MissingSecret));
    }

    // profile.avatar：头像字节要图片审核链路，因此依赖 media 与 privacy。
    let media_skip = skipped
        .iter()
        .find(|(name, _)| *name == domain::CONTENT_SAFETY_MEDIA)
        .map(|(_, reason)| *reason);
    if !profile.avatar.enabled() {
        disabled.push(domain::PROFILE_AVATAR);
    } else if let Some(reason) = media_skip.or(missing_privacy) {
        // 头像没有自己的原因：它缺的正是上游缺的那一项，沿用同一个原因才能让
        // 告警按「哪类依赖最常缺」聚合。
        skipped.push((domain::PROFILE_AVATAR, reason));
    } else if domains.media_review.is_some() {
        domains.profile_avatar = true;
        assembled.push(domain::PROFILE_AVATAR);
    } else {
        // media 被显式关闭：头像没有可用的审核链路，同样按依赖缺口跳过。
        skipped.push((domain::PROFILE_AVATAR, SkipReason::MissingSecret));
    }

    // files：本部署要配好独占私有存储，否则跳过而不是拒启。
    if !app.files.enabled() {
        disabled.push(domain::FILES);
    } else if private_files {
        domains.files = true;
        assembled.push(domain::FILES);
    } else {
        skipped.push((domain::FILES, SkipReason::MissingPrivateFiles));
    }

    // privacy 的内容校验按实际装配的 phone/avatar 进行：被跳过的域不该逼着部署方
    // 声明用不上的用途。
    if privacy_enabled {
        let notice = profile.privacy.content()?;
        let phone = domains.phone_verification.is_some();
        let avatar = domains.profile_avatar;
        if !notice.is_valid(phone, avatar) {
            return Err(Error::string(
                "小程序资料隐私声明无效：purposes 必须恰好覆盖昵称与已装配的手机号、头像用途",
            ));
        }
        domains.profile_privacy = Some(notice);
    }

    Ok(Assembly {
        domains,
        assembled,
        skipped,
        disabled,
    })
}

fn media_skip_reason(
    safety: &ContentSafetyDomains,
    wechat: &WechatSettings,
    private_files: bool,
) -> Option<SkipReason> {
    if !wechat.stable_token {
        return Some(SkipReason::MissingStableToken);
    }
    if wechat.callback.is_none() {
        return Some(SkipReason::MissingCallback);
    }
    if !private_files {
        return Some(SkipReason::MissingPrivateFiles);
    }
    let origin = safety.media.origin.as_deref().unwrap_or_default();
    if ReviewOrigin::from_system_config(origin).is_err() {
        return Some(SkipReason::InvalidOrigin);
    }
    None
}

impl ValidatedPlatform {
    pub(crate) fn is_independent_app_secret(&self, reference: &SecretRef) -> bool {
        reference.is_uppercase() && !self.app_secret_refs.contains(reference)
    }

    pub fn validate_start(&self, config: &Config) -> Result<()> {
        if configured_request_timeout(config).is_none_or(|timeout| timeout.is_zero()) {
            return Err(Error::string(
                "请求总预算必须大于零：外部调用的网络超时全部取 server.middlewares.timeout_request.timeout",
            ));
        }
        if self.private_files {
            validate_private_root(config)?;
        }
        for app in &self.enabled {
            if let Some(phone) = &app.domains().phone_verification {
                phone.validate_keyring(&app.wechat)?;
            }
        }
        Ok(())
    }

    pub fn validate_standard_callbacks(&self) -> Result<()> {
        if self.enabled.iter().any(|app| {
            app.wechat.callback.is_some()
                && !app.domains().customer_service_inbox
                && app.domains().media_review.is_none()
        }) {
            return Err(Error::string("已启用的微信回调应用缺少消费者"));
        }
        Ok(())
    }
}

/// 全仓唯一的网络超时：请求自身的总预算。
///
/// 微信兑换、凭证刷新与各条审核链都直接取这个数，不再各自定义更短的预算：
/// 外部调用本来就发生在请求处理链里，请求链上已经有一个截止时间，多造一层只会
/// 让慢凭证把后一段挤没。
///
/// `validate_start` 已拒绝缺失或为零的部署，因此这里按启动不变量直接取值。
pub(crate) fn request_timeout(config: &Config) -> Duration {
    configured_request_timeout(config).expect("启动校验已保证请求总预算已配置且大于零")
}

fn configured_request_timeout(config: &Config) -> Option<Duration> {
    config
        .server
        .middlewares
        .timeout_request
        .as_ref()
        .map(|timeout| Duration::from_millis(timeout.timeout))
}

#[derive(Clone, Default)]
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
