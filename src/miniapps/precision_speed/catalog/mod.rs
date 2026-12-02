//! 测速目录：网页采集、发布事实与候选投影。

pub(crate) mod bridge;
pub(crate) mod domain_sync;
pub(crate) mod health;
pub(crate) mod publication_gate;
pub(crate) mod tls_roots;
pub(crate) mod web_job;

#[cfg(test)]
#[path = "chain_tests.rs"]
mod chain_tests;

use loco_rs::{Error, Result, config::Config};
use serde::Deserialize;

/// 目录事实的权威来源键。采集作业与发布事实必须使用同一键，否则读侧视为他源。
pub(crate) const CATALOG_SOURCE: &str = web_job::source::SOURCE;

/// 微信双栏事实的来源键。读取器 `getDomainInfo` 写口见 `domain_sync`。
pub(crate) const DOMAIN_SOURCE: &str = "wechat/get-domain-info";

/// 产品命名空间 `settings.products.precision_speed` 的作业参数。
///
/// 多个作业与运行态共用同一个产品块；这里只取作业参数，其余键由各自的
/// 严格解析器校验，因此本结构不拒绝未知键。子块仍严格校验，拼错会直接报错。
#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct JobSettings {
    pub(crate) catalog: web_job::Settings,
    pub(crate) health: health::Settings,
}

/// 读取产品块里的作业参数。子块仍严格校验，拼错会直接报错。
pub(crate) fn settings(config: &Config) -> Result<JobSettings> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Products {
        precision_speed: JobSettings,
    }

    #[derive(Deserialize)]
    struct Wrapper {
        #[serde(default)]
        products: Products,
    }

    let settings = config
        .settings::<Wrapper>()
        .map_err(|_| Error::string("精准测速作业配置格式无效"))?
        .products
        .precision_speed;
    Ok(JobSettings {
        catalog: settings.catalog.validated()?,
        health: settings.health.validated()?,
    })
}
