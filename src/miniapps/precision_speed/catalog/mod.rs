//! 测速目录：网页采集、发布事实与候选投影。

pub(crate) mod bridge;
pub(crate) mod publication_gate;
pub(crate) mod web_job;

#[cfg(test)]
#[path = "chain_tests.rs"]
mod chain_tests;

/// 目录事实的权威来源键。采集作业与发布事实必须使用同一键，否则读侧视为他源。
pub(crate) const CATALOG_SOURCE: &str = web_job::source::SOURCE;

/// 微信双栏事实的来源键。读取器实现前没有写口，因此候选保持 503。
#[allow(dead_code, reason = "微信 getDomainInfo 写口尚未接入，候选保持 503")]
pub(crate) const DOMAIN_SOURCE: &str = "wechat/get-domain-info";
