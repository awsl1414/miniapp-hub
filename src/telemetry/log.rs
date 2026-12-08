//! 日志域与级别约定。
//!
//! 域写在 tracing 的 `target` 上，而不是只写进事件字段：`EnvFilter` 只按 target
//! 前缀匹配级别，字段不参与过滤。因此「按域单独设级别」必须让域成为 target。
//! 事件同时带上 `domain` 字段，供日志聚合和跨服务检索使用；两处取值都来自同一
//! 个常量，不存在两份需要同步维护的字符串。
//!
//! 目标前缀统一为 `miniapp_hub::log::`，域路径用 `::` 分隔，前缀匹配因此能覆盖
//! 整组：
//!
//! - `miniapp_hub::log::task` 覆盖全部定时任务；
//! - `miniapp_hub::log::task::precision_speed_web_job` 只覆盖单个任务；
//! - `miniapp_hub::log::miniapp` 覆盖全部小程序，`miniapp::precision_speed` 只覆盖一个。
//!
//! 解析器按 `starts_with` 比较，不做词边界判断，所以域路径必须保持「整段是前缀」
//! 的关系：新增域名时不要出现 `task` 与 `tasks_extra` 这种既非并列也非父子关系。

use std::collections::BTreeMap;

use loco_rs::{Error, Result, app::Hooks, config::Config, logger::LogLevel};
use serde::Deserialize;
use tracing_subscriber::EnvFilter;

use crate::app::App;

/// 写一条带域的事件，域写在 `target` 和 `domain` 字段两处。
///
/// `$domain` 必须是 [`LogDomain`] 常量；消息用稳定的 snake_case 事件名，
/// 可变的诊断数据放字段，便于按事件名告警和按字段检索。
#[macro_export]
macro_rules! log_info {
    ($domain:expr, $($fields:tt)*) => {
        ::tracing::info!(target: $domain.target(), domain = %$domain.path(), $($fields)*)
    };
}

/// 见 [`log_info`]。
#[macro_export]
macro_rules! log_warn {
    ($domain:expr, $($fields:tt)*) => {
        ::tracing::warn!(target: $domain.target(), domain = %$domain.path(), $($fields)*)
    };
}

/// 见 [`log_info`]。
#[macro_export]
macro_rules! log_error {
    ($domain:expr, $($fields:tt)*) => {
        ::tracing::error!(target: $domain.target(), domain = %$domain.path(), $($fields)*)
    };
}

/// 见 [`log_info`]。
#[macro_export]
macro_rules! log_debug {
    ($domain:expr, $($fields:tt)*) => {
        ::tracing::debug!(target: $domain.target(), domain = %$domain.path(), $($fields)*)
    };
}

/// 见 [`log_info`]。
#[macro_export]
macro_rules! log_trace {
    ($domain:expr, $($fields:tt)*) => {
        ::tracing::trace!(target: $domain.target(), domain = %$domain.path(), $($fields)*)
    };
}

/// 一个显式日志域。
///
/// 通过 [`LogDomain`] 的常量使用，不要自行构造：域清单集中在本模块，才能一眼
/// 审阅全部可过滤的域，也才能保证 `target` 与 `domain` 字段始终一致。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogDomain {
    path: &'static str,
    target: &'static str,
}

macro_rules! domains {
    ($($(#[$doc:meta])* $name:ident => $path:literal;)*) => {
        impl LogDomain {
            $(
                $(#[$doc])*
                pub const $name: Self = Self {
                    path: $path,
                    target: concat!("miniapp_hub::log::", $path),
                };
            )*

            /// 全部域。由本宏生成，新增域时不会漏进校验和文档。
            pub const ALL: &'static [Self] = &[$(Self::$name),*];
        }
    };
}

domains! {
    /// 通用能力：认证与会话、内容安全、私有文件、资料与隐私、运行态。
    PLATFORM => "platform";
    /// HTTP 入口：请求完成、鉴权失败、路由分发。
    HTTP => "http";
    /// 跨小程序的最小域：不绑定具体应用的平台级小程序调用点。
    MINIAPP => "miniapp";
    /// 精准测速小程序的业务日志。
    MINIAPP_PRECISION_SPEED => "miniapp::precision_speed";
    /// 微信服务端接口适配：凭证、登录码、文本审核、图片审核、回调、手机号。
    INTEGRATION_WECHAT => "integration::wechat";

    /// 社区配图待审版推进。
    TASK_ADVANCE_COMMUNITY_MEDIA => "task::advance_community_media";
    /// 网页采集。
    TASK_PRECISION_SPEED_WEB_JOB => "task::precision_speed_web_job";
    /// 采集结果到候选发布事实的桥接。
    TASK_PRECISION_SPEED_CATALOG_BRIDGE => "task::precision_speed_catalog_bridge";
    /// 微信服务器域名双栏同步。
    TASK_PRECISION_SPEED_DOMAIN_SYNC => "task::precision_speed_domain_sync";
    /// 节点健康与计量测量。
    TASK_PRECISION_SPEED_HEALTH_MEASURE => "task::precision_speed_health_measure";
    /// 候选证据链启动预热：按序调用采集、桥接、双栏与健康。
    TASK_PRECISION_SPEED_EVIDENCE_CHAIN => "task::precision_speed_evidence_chain";
    /// 本人头像审核收敛。
    TASK_RECONCILE_PROFILE_AVATARS => "task::reconcile_profile_avatars";
    /// 图片审核领取与收件清理。
    TASK_SWEEP_MEDIA_REVIEWS => "task::sweep_media_reviews";
    /// 私有文件回收。
    TASK_MINIAPP_PRIVATE_FILE_REAP => "task::miniapp_private_file_reap";
    /// 过期会话清理。
    TASK_PURGE_MINIAPP_SESSIONS => "task::purge_miniapp_sessions";
    /// 过期手机号认领与尝试清理。
    TASK_MINIAPP_PHONE_PURGE => "task::miniapp_phone_purge";
    /// 资料擦除栅栏清理。
    TASK_MINIAPP_PRIVACY_PURGE => "task::miniapp_privacy_purge";
}

impl LogDomain {
    /// 全部日志域共享的目标前缀；`EnvFilter` 的域指令都以它开头。
    pub const TARGET_PREFIX: &str = "miniapp_hub::log::";

    /// tracing 目标；`EnvFilter` 按它设级别。
    #[must_use]
    pub const fn target(self) -> &'static str {
        self.target
    }

    /// 事件 `domain` 字段值，即去掉公共前缀后的域路径。
    #[must_use]
    pub const fn path(self) -> &'static str {
        self.path
    }
}

/// 配置里的域前缀是否落在已登记的域上。
///
/// 只接受「整段前缀」：`task` 覆盖 `task::sweep_media_reviews`，`tas` 不覆盖。
/// 未登记的域前缀直接拒绝，避免拼错的域
/// 在运行期静默地什么也不匹配——那种错在生产上表现为「日志突然没了」。
fn covers_known_domain(prefix: &str) -> bool {
    LogDomain::ALL.iter().any(|domain| {
        domain.path == prefix
            || domain
                .path
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with("::"))
    })
}

/// 可用于配置的域前缀：顶层分组与完整路径。
///
/// 用于配置错误的提示，让人不必翻源码就知道能写什么。
fn configurable_prefixes() -> Vec<&'static str> {
    let mut prefixes = Vec::new();
    for domain in LogDomain::ALL {
        for prefix in [
            domain.path,
            domain.path.split("::").next().unwrap_or(domain.path),
        ] {
            if !prefixes.contains(&prefix) {
                prefixes.push(prefix);
            }
        }
    }
    prefixes
}

/// 运行期日志级别配置（`settings.logging`）。
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LoggingSettings {
    /// 域前缀到级别的覆盖，优先于 `logger.level`。
    domain_levels: BTreeMap<String, LogLevel>,
}

impl LoggingSettings {
    fn parse(config: &Config) -> Result<Self> {
        #[derive(Deserialize)]
        struct Settings {
            #[serde(default)]
            logging: LoggingSettings,
        }

        let settings = config
            .settings::<Settings>()
            .map_err(|_| Error::string("日志配置格式无效"))?;
        for prefix in settings.logging.domain_levels.keys() {
            if !covers_known_domain(prefix) {
                return Err(Error::string(&format!(
                    "日志域 {prefix:?} 未登记；可用域：{}",
                    configurable_prefixes().join("、")
                )));
            }
        }
        Ok(settings.logging)
    }
}

/// 构造生效的日志过滤层。
///
/// 优先级从高到低：
///
/// 1. `RUST_LOG`：现场排障时整层接管，不需要改配置重启；
/// 2. `logger.override_filter`：整层替换基础指令，域覆盖仍在其上叠加；
/// 3. `logger.level`：基础指令，`loco_rs` 与本站目标都按它放行。
///
/// `loco_rs` 必须放行：启动、调度与 worker 的生命周期日志都在框架目标下，过滤掉
/// 它们正是「定时任务的执行看不到」的原因之一。
pub(crate) fn env_filter(config: &Config) -> Result<EnvFilter> {
    if let Ok(filter) = EnvFilter::try_from_default_env() {
        return Ok(filter);
    }
    let level = directive_level(&config.logger.level);
    let base = config
        .logger
        .override_filter
        .clone()
        .unwrap_or_else(|| format!("loco_rs={level},{}={level}", <App as Hooks>::app_name()));
    compose(&base, &LoggingSettings::parse(config)?.domain_levels)
}

/// 把域覆盖叠加到基础指令之后。
///
/// `EnvFilter` 取最长匹配的指令，因此域指令天然比 `logger.level` 的基础指令更
/// 具体：全局 `info` 下仍能单独把某个域开到 `debug`，反之亦然。
fn compose(base: &str, domain_levels: &BTreeMap<String, LogLevel>) -> Result<EnvFilter> {
    let directives = std::iter::once(base.to_owned())
        .chain(domain_levels.iter().map(|(prefix, level)| {
            format!(
                "{}{}={}",
                LogDomain::TARGET_PREFIX,
                prefix,
                directive_level(level)
            )
        }))
        .collect::<Vec<_>>()
        .join(",");
    EnvFilter::try_new(&directives).map_err(|_| Error::string("日志过滤指令无效"))
}

/// `EnvFilter` 指令里的级别名，与配置里的级别取值一致。
const fn directive_level(level: &LogLevel) -> &'static str {
    match level {
        LogLevel::Off => "off",
        LogLevel::Trace => "trace",
        LogLevel::Debug => "debug",
        LogLevel::Info => "info",
        LogLevel::Warn => "warn",
        LogLevel::Error => "error",
    }
}

/// 供其他测试模块复用：在以给定过滤层装配的订阅器里执行闭包，返回日志文本。
#[cfg(test)]
/// 在以本层过滤的订阅器里执行闭包，返回收集到的日志。
///
/// 用线程局部的 `with_default` 而不是全局订阅器：同一个测试进程里多个用例
/// 各自要不同的过滤配置。
pub(crate) fn capture(filter: &EnvFilter, run: impl FnOnce()) -> String {
    use std::{
        io,
        sync::{Arc, Mutex},
    };
    use tracing_subscriber::{Layer, layer::SubscriberExt};

    #[derive(Clone, Default)]
    struct Buffer(Arc<Mutex<String>>);
    impl io::Write for Buffer {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0
                .lock()
                .unwrap()
                .push_str(&String::from_utf8_lossy(bytes));
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let buffer = Buffer::default();
    let writer = buffer.clone();
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .with_filter(filter.clone()),
    );
    tracing::subscriber::with_default(subscriber, run);
    buffer.0.lock().unwrap().clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_target_is_the_prefixed_path() {
        for domain in LogDomain::ALL {
            assert_eq!(
                domain.target().strip_prefix(LogDomain::TARGET_PREFIX),
                Some(domain.path()),
                "域的 target 必须是公共前缀加上域路径"
            );
        }
    }

    #[test]
    fn domain_paths_are_prefix_consistent() {
        // 配置里的域前缀靠 `starts_with` 匹配，存不下两个既非并列也非父子的路径。
        for domain in LogDomain::ALL {
            for other in LogDomain::ALL {
                assert!(
                    !other.path().starts_with(domain.path())
                        || other.path() == domain.path()
                        || other.path()[domain.path().len()..].starts_with("::"),
                    "{} 与 {} 不是整段前缀关系",
                    domain.path(),
                    other.path()
                );
            }
        }
    }

    #[test]
    fn only_registered_domain_prefixes_are_configurable() {
        for prefix in [
            "platform",
            "http",
            "miniapp",
            "miniapp::precision_speed",
            "integration::wechat",
            "task",
            "task::sweep_media_reviews",
        ] {
            assert!(covers_known_domain(prefix), "{prefix} 应可用");
        }
        // 拼错的域必须在启动时就会报错，而不是运行期静默丢弃日志。
        for prefix in ["taks", "tas", "miniapp::precision", "task::", ""] {
            assert!(!covers_known_domain(prefix), "{prefix} 不应可用");
        }
    }

    #[test]
    fn domain_level_overrides_global_level() {
        let levels = BTreeMap::from([
            ("task".to_owned(), LogLevel::Debug),
            ("miniapp".to_owned(), LogLevel::Warn),
        ]);
        let filter = compose("loco_rs=info,miniapp_hub=info", &levels).unwrap();
        let logs = capture(&filter, || {
            crate::log_debug!(LogDomain::TASK_SWEEP_MEDIA_REVIEWS, "task_progress");
            crate::log_debug!(LogDomain::MINIAPP_PRECISION_SPEED, "miniapp_progress");
            crate::log_warn!(LogDomain::MINIAPP_PRECISION_SPEED, "miniapp_warning");
        });
        assert!(
            logs.contains("task_progress"),
            "task 域被单独开到 debug，应能看到：{logs}"
        );
        assert!(
            !logs.contains("miniapp_progress"),
            "miniapp 域被压到 warn，不应看到 debug：{logs}"
        );
        assert!(
            logs.contains("miniapp_warning"),
            "miniapp 域应保留 warn：{logs}"
        );
        assert!(
            logs.contains("domain=task::sweep_media_reviews"),
            "事件必须带 domain 字段供聚合检索：{logs}"
        );
    }
}
