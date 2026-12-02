use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use loco_rs::{Error, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{
    candidates::CandidateSettings, community::Community, ingress::Ingress,
    public_egress::PublicEgressSettings,
};
use crate::{
    integrations::wechat::SecretReader,
    platform::{
        applications::Product,
        auth::Clock,
        content_safety::text::TextSafety,
        settings::{SecretRef, ValidatedPlatform},
    },
};

/// 社区模块的部署级开关。
///
/// 关闭时整组 `/community/**` 路由不注册，请求因此是 `404`（这里没有这个资源），不是
/// 表示临时故障的 `503`。它回答的是「这个部署有没有社区模块」，不是社区内部的功能
/// 开关：D-10 反对的是同一部署里把某项功能半开着，模块级的部署决定不属于那一类。
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "snake_case")]
pub(crate) struct CommunitySettings {
    /// 缺省开启：社区与测速同属一个产品，默认可用。
    pub(crate) enabled: bool,
}

impl Default for CommunitySettings {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// 成绩域配置；只有上报受理范围是部署开关，其余是数值政策。
///
/// 上报属服务条款范围（履行服务所必需），默认接收，客户端无权逐人关闭；
/// 是否接收新轮次由部署侧 `reporting_enabled` 决定。只有公开上榜需要逐条确认。
/// 上榜与匿名比较是产品直接功能（D-10），不设开关，始终可用。
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "snake_case")]
pub(crate) struct ResultsSettings {
    /// 部署侧成绩上报总开关。关闭时客户端保存一律返回 disabled、不落库。
    pub(crate) reporting_enabled: bool,
    /// 私有保留期（毫秒）。
    pub(crate) retention_ms: u64,
    /// 允许的完成时间超前量（毫秒）。
    pub(crate) max_future_skew_ms: u64,
    /// 允许的提交时限（毫秒）。
    pub(crate) max_submit_age_ms: u64,
    /// 下载、上传、时延的读数上限；拆成三个标量，配置里可按行写模板。
    pub(crate) max_download_bps: u64,
    pub(crate) max_upload_bps: u64,
    pub(crate) max_latency_ms: u64,
    /// 游客身份凭证有效期（毫秒）。
    pub(crate) guest_ttl_ms: u64,
    /// 认领票据有效期（毫秒）。
    pub(crate) claim_ticket_ttl_ms: u64,
    /// 原动作回执可查期限（毫秒）。
    pub(crate) receipt_ttl_ms: u64,
}

impl Default for ResultsSettings {
    fn default() -> Self {
        Self {
            // 默认接收上报，与部署显式关闭前的行为一致。
            reporting_enabled: true,
            retention_ms: 30 * 24 * 60 * 60 * 1_000,
            max_future_skew_ms: 5 * 60 * 1_000,
            max_submit_age_ms: 60 * 60 * 1_000,
            max_download_bps: 1_000_000_000,
            max_upload_bps: 1_000_000_000,
            max_latency_ms: 6_000,
            guest_ttl_ms: 24 * 60 * 60 * 1_000,
            claim_ticket_ttl_ms: 24 * 60 * 60 * 1_000,
            receipt_ttl_ms: 7 * 24 * 60 * 60 * 1_000,
        }
    }
}

impl ResultsSettings {
    /// 三个读数上限按下载、上传、时延排列；调用方只关心这个三元组。
    pub(crate) fn max_readings(&self) -> [u64; 3] {
        [
            self.max_download_bps,
            self.max_upload_bps,
            self.max_latency_ms,
        ]
    }

    fn validate(self) -> Result<Self> {
        if self.retention_ms == 0
            || self.retention_ms > (1 << 53) - 1
            || self.max_submit_age_ms == 0
            || self.max_submit_age_ms > (1 << 53) - 1
            || self.max_future_skew_ms > (1 << 53) - 1
            || self.guest_ttl_ms == 0
            || self.guest_ttl_ms > (1 << 53) - 1
            || self.claim_ticket_ttl_ms == 0
            || self.claim_ticket_ttl_ms > (1 << 53) - 1
            || self.receipt_ttl_ms == 0
            || self.receipt_ttl_ms > (1 << 53) - 1
            || [
                self.max_download_bps,
                self.max_upload_bps,
                self.max_latency_ms,
            ]
            .into_iter()
            .any(|value| value > (1 << 53) - 1)
        {
            return Err(Error::string("Precision Speed 成绩数值政策超出有效范围"));
        }
        Ok(self)
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    #[serde(deserialize_with = "crate::platform::settings::present_secret_ref")]
    community_cursor_key_env: Option<SecretRef>,
    /// 社区模块部署开关；省略即开启。
    community: CommunitySettings,
    /// 成绩部署标识；同一部署共享不透明游标和公开版本签名域。缺失时成绩路由不装配。
    #[serde(deserialize_with = "crate::platform::settings::present_secret_ref")]
    results_deployment_env: Option<SecretRef>,
    candidates: crate::platform::settings::Object<CandidateSettings>,
    public_egress: crate::platform::settings::Object<PublicEgressSettings>,
    /// 采集作业参数由采集进程自己解析；这里登记该键，产品命名空间才能继续严格校验。
    #[allow(dead_code, reason = "采集作业在独立调度进程里读取该字段")]
    catalog: crate::platform::settings::Object<super::catalog::web_job::Settings>,
    /// 健康测量作业参数同理只在调度进程读取；启动只做结构校验。
    #[allow(dead_code, reason = "健康测量作业在独立调度进程里读取该字段")]
    health: crate::platform::settings::Object<super::catalog::health::Settings>,
    /// 成绩域配置；缺失时使用默认值（上报接收，上榜与比较对外提供）。
    results: ResultsSettings,
}

pub(crate) struct Startup {
    pub(crate) community: CommunityStartup,
    /// 社区模块是否随本次启动装配（路由与运行时都看它）。
    community_enabled: bool,
    pub(crate) candidates: CandidateSettings,
    pub(crate) ingress: Arc<Ingress>,
    pub(crate) public_egress: PublicEgressSettings,
    pub(crate) results: ResultsStartup,
}

/// 成绩路由的部署游标键；缺失时保持闭锁，不生成合成部署。
pub(crate) struct ResultsStartup {
    deployment: Option<SecretRef>,
    settings: ResultsSettings,
}

pub(crate) struct CommunityStartup(Option<SecretRef>);

impl Settings {
    pub(crate) fn validate(self, platform: &ValidatedPlatform) -> Result<Startup> {
        let ingress = Arc::new(self.candidates.0.validate()?);
        if self
            .community_cursor_key_env
            .as_ref()
            .is_some_and(|reference| !platform.is_independent_app_secret(reference))
        {
            return Err(Error::string(
                "Precision Speed 社区需要独立的大写游标签名秘密引用",
            ));
        }
        let community = if platform.products.has_enabled(Product::PrecisionSpeed) {
            Some(
                self.community_cursor_key_env
                    .ok_or_else(|| Error::string("Precision Speed 社区需要独立游标签名秘密引用"))?,
            )
        } else {
            None
        };
        if self
            .results_deployment_env
            .as_ref()
            .is_some_and(|reference| !platform.is_independent_app_secret(reference))
        {
            return Err(Error::string(
                "Precision Speed 成绩需要独立的大写部署与游标秘密引用",
            ));
        }
        Ok(Startup {
            community: CommunityStartup(community),
            community_enabled: self.community.enabled,
            candidates: self.candidates.0,
            ingress,
            public_egress: self.public_egress.0,
            results: ResultsStartup {
                deployment: self.results_deployment_env,
                settings: self.results.validate()?,
            },
        })
    }
}

impl Startup {
    /// 路由装配据此决定整组 `/community/**` 是否登记；关闭时这些路径不存在。
    pub(crate) fn community_enabled(&self) -> bool {
        self.community_enabled
    }
}

impl CommunityStartup {
    pub(crate) fn prepare(
        self,
        secrets: &dyn SecretReader,
        clock: Option<Clock>,
        review: Option<Arc<dyn TextSafety>>,
    ) -> Result<Option<Arc<Community>>> {
        let Some(reference) = self.0 else {
            return Ok(None);
        };
        let invalid = || Error::string("Precision Speed 社区游标签名秘密不可用或不足 32 字节");
        let value = reference.read_value(secrets).ok_or_else(invalid)?;
        let key = STANDARD.decode(value).map_err(|_| invalid())?;
        if key.len() < 32 {
            return Err(invalid());
        }
        let clock = clock.unwrap_or_else(|| {
            Arc::new(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64
            })
        });
        Ok(Some(Arc::new(Community::new(
            clock,
            Sha256::digest(key).into(),
            review,
            Duration::from_millis(700),
        ))))
    }
}

impl ResultsStartup {
    /// 读取部署标识与游标键；任何缺失都返回 `None`，成绩路由因此保持不可用。
    pub(crate) fn prepare(
        self,
        secrets: &dyn SecretReader,
    ) -> Result<Option<super::results::production::DeploymentKeys>> {
        let Some(reference) = self.deployment else {
            return Ok(None);
        };
        let invalid = || Error::string("Precision Speed 成绩部署秘密不可用或不足 32 字节");
        let value = reference.read_value(secrets).ok_or_else(invalid)?;
        // 秘密内容是「部署 UUID」或「部署 UUID:游标键 base64」；缺游标键时按应用与部署派生。
        let (deployment, cursor_key) = match value.split_once(':') {
            Some((deployment, cursor)) => {
                let key = STANDARD.decode(cursor).map_err(|_| invalid())?;
                if key.len() < 32 {
                    return Err(invalid());
                }
                (deployment, Sha256::digest(key).into())
            }
            None => (value.as_str(), [0; 32]),
        };
        let deployment = deployment.parse().map_err(|_| invalid())?;
        Ok(Some(super::results::production::DeploymentKeys::new(
            deployment,
            cursor_key,
            self.settings,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::ResultsSettings;

    /// D-01：上报受理范围仍由部署自己决定，缺省接收，不能悄悄变成拒收。
    /// 上榜与比较没有开关可断言，它们不再有「关闭」这个状态。
    #[test]
    fn results_default_to_accepting_reports() {
        let settings = ResultsSettings::default();
        assert!(settings.reporting_enabled);
    }
}
