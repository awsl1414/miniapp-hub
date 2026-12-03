use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use loco_rs::{Error, Result};
use serde::Deserialize;

use super::{
    candidates::CandidateSettings,
    catalog::publication_gate::{
        Budget, DIRECTION_MAX_MS, DOWNLOAD_MAX_BYTES, DownloadPlan, UPLOAD_MAX_BYTES,
    },
    community::Community,
    ingress::Ingress,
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
    /// 下载、上传、时延的读数上限；拆成三个标量，配置里可按行写模板。
    /// 单位是 bit/s（沿用字段名的 `bps` 契约）：下载 8_000_000_000 即 1 GB/s，
    /// 上传 800_000_000 即 100 MB/s，与 10 秒测速时长的预算上限对应。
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
            max_download_bps: 8_000_000_000,
            max_upload_bps: 800_000_000,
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

/// 候选下发的测速预算：`settings.products.precision_speed.budget`。
///
/// 只配四个方向上限，总量取两者之和：单独配一个总量会和方向上限形成两套
/// 互相矛盾的边界，健康测量按总量切分时又会悄悄削减上传目标。
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct BudgetSettings {
    pub(crate) download_max_ms: u64,
    pub(crate) upload_max_ms: u64,
    pub(crate) download_max_bytes: u64,
    pub(crate) upload_max_bytes: u64,
}

impl Default for BudgetSettings {
    fn default() -> Self {
        Self {
            download_max_ms: DIRECTION_MAX_MS,
            upload_max_ms: DIRECTION_MAX_MS,
            download_max_bytes: DOWNLOAD_MAX_BYTES,
            upload_max_bytes: UPLOAD_MAX_BYTES,
        }
    }
}

impl BudgetSettings {
    /// 越界值在启动预检就拒启；通过后的额度原样下发，读侧不再裁剪。
    fn validated(self) -> Result<Budget> {
        let in_range = |value: u64, max: u64| (1..=max).contains(&value);
        if !in_range(self.download_max_ms, DIRECTION_MAX_MS)
            || !in_range(self.upload_max_ms, DIRECTION_MAX_MS)
            || !in_range(self.download_max_bytes, DOWNLOAD_MAX_BYTES)
            || !in_range(self.upload_max_bytes, UPLOAD_MAX_BYTES)
        {
            return Err(Error::string("精准测速预算超出允许范围"));
        }
        Ok(Budget {
            // 选择预算只测 `PING` 回显往返，不随吞吐预算变化。
            selection_max_ms: 1_200,
            selection_max_requests: 1,
            download_max_ms: self.download_max_ms,
            upload_max_ms: self.upload_max_ms,
            download_max_bytes: self.download_max_bytes,
            upload_max_bytes: self.upload_max_bytes,
            total_max_bytes: self.download_max_bytes + self.upload_max_bytes,
        })
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    /// 社区模块部署开关；省略即开启。
    community: CommunitySettings,
    /// 候选下发的测速预算；省略即用默认值。
    budget: BudgetSettings,
    /// 成绩部署标识；同一部署共享公开版本签名域。缺失时成绩路由不装配。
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
    /// 候选下发的测速预算，桥接时写进每个节点的端点事实。
    pub(crate) budget: Budget,
}

/// 成绩路由的部署标识；缺失时保持闭锁，不生成合成部署。
pub(crate) struct ResultsStartup {
    deployment: Option<SecretRef>,
    settings: ResultsSettings,
    /// 下行来源；成绩行记下每条读数的下行是从镜像还是节点量的。
    download: Option<DownloadPlan>,
}

/// 是否存在启用的 precision-speed 应用；决定装配不装配社区路由。
pub(crate) struct CommunityStartup(bool);

impl Settings {
    pub(crate) fn validate(self, platform: &ValidatedPlatform) -> Result<Startup> {
        let ingress = Arc::new(self.candidates.0.validate()?);
        let community = platform.products.has_enabled(Product::PrecisionSpeed);
        // 下行源只在下发候选或接收成绩时才必需：既没启用 precision-speed 应用、也没
        // 配置成绩部署的部署不提供这两项能力，不必凑一个用不到的下载源。两种能力任一
        // 打开就必须显式选：候选要按它下发，成绩要按它记下每条读数的来源。
        let download = if community || self.results_deployment_env.is_some() {
            Some(self.candidates.0.download()?)
        } else {
            None
        };
        if self
            .results_deployment_env
            .as_ref()
            .is_some_and(|reference| !platform.is_independent_app_secret(reference))
        {
            return Err(Error::string(
                "Precision Speed 成绩需要独立的大写部署秘密引用",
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
                download,
            },
            budget: self.budget.validated()?,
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
    /// `review_timeout` 是请求总预算，审核链直接用它。
    pub(crate) fn prepare(
        self,
        clock: Option<Clock>,
        review: Option<Arc<dyn TextSafety>>,
        review_timeout: Duration,
    ) -> Result<Option<Arc<Community>>> {
        if !self.0 {
            return Ok(None);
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
            review,
            review_timeout,
        ))))
    }
}

impl ResultsStartup {
    /// 读取部署标识；缺失时返回 `None`，成绩路由因此保持不可用。
    pub(crate) fn prepare(
        self,
        secrets: &dyn SecretReader,
    ) -> Result<Option<super::results::production::DeploymentKeys>> {
        let Some(reference) = self.deployment else {
            return Ok(None);
        };
        // 启动预检已保证配置了成绩部署的部署选了下载源；这里仍按硬错误处理，
        // 不给「来源不明的成绩」留一条静默路径。
        let Some(download) = self.download else {
            return Err(Error::string("Precision Speed 成绩需要已选定的下行来源"));
        };
        let invalid = || Error::string("Precision Speed 成绩部署秘密不可用或不是部署 UUID");
        let value = reference.read_value(secrets).ok_or_else(invalid)?;
        let deployment = value.parse().map_err(|_| invalid())?;
        Ok(Some(super::results::production::DeploymentKeys::new(
            deployment,
            self.settings,
            download.token(),
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::{BudgetSettings, ResultsSettings};

    /// D-01：上报受理范围仍由部署自己决定，缺省接收，不能悄悄变成拒收。
    /// 上榜与比较没有开关可断言，它们不再有「关闭」这个状态。
    #[test]
    fn results_default_to_accepting_reports() {
        let settings = ResultsSettings::default();
        assert!(settings.reporting_enabled);
    }

    /// 读数上限按字节速率换算：下行 1 GB/s、上行 100 MB/s，测速时长 10 秒。
    #[test]
    fn results_reading_caps_default_to_one_gigabyte_per_second() {
        let settings = ResultsSettings::default();
        assert_eq!(settings.max_readings(), [8_000_000_000, 800_000_000, 6_000]);
    }

    /// 提交窗就是保留期；已删除的 `max_submit_age_ms` 必须按未知键拒启，不能静默忽略。
    #[test]
    fn results_settings_reject_the_removed_submit_window_key() {
        assert!(
            serde_json::from_str::<ResultsSettings>(r#"{"max_submit_age_ms":3600000}"#).is_err(),
            "提交窗已并入 retention_ms，旧键必须拒启"
        );
    }

    /// 不写 budget 也要能用：默认就是用户裁定的「每方向 10 秒或流量上限，先到先停」。
    #[test]
    fn budget_defaults_to_ten_seconds_or_traffic_cap() {
        let budget = BudgetSettings::default().validated().unwrap();
        assert_eq!(budget.download_max_ms, 10_000);
        assert_eq!(budget.upload_max_ms, 10_000);
        assert_eq!(budget.download_max_bytes, 10_000_000_000);
        assert_eq!(budget.upload_max_bytes, 1_000_000_000);
        // 总量由两个方向相加，不再单独配置，也不在运行期裁剪。
        assert_eq!(budget.total_max_bytes, 11_000_000_000);
    }

    /// 越界值在启动预检拒启，不留给运行期悄悄收窄。
    #[test]
    fn budget_rejects_zero_and_over_limit_values() {
        let invalid = [
            BudgetSettings {
                download_max_ms: 0,
                ..Default::default()
            },
            BudgetSettings {
                upload_max_ms: 10_001,
                ..Default::default()
            },
            BudgetSettings {
                download_max_bytes: 0,
                ..Default::default()
            },
            BudgetSettings {
                download_max_bytes: 10_000_000_001,
                ..Default::default()
            },
            BudgetSettings {
                upload_max_bytes: 1_000_000_001,
                ..Default::default()
            },
        ];
        for settings in invalid {
            assert!(settings.validated().is_err(), "{settings:?}");
        }
    }

    /// 配置只接受四个方向上限；写总量会被当作未知键拒启，避免出现第二套边界。
    #[test]
    fn budget_settings_accept_only_direction_caps() {
        let parsed: BudgetSettings = serde_json::from_str(
            r#"{"download_max_ms":1000,"upload_max_ms":2000,"download_max_bytes":4096,"upload_max_bytes":1024}"#,
        )
        .unwrap();
        assert_eq!(parsed.download_max_ms, 1_000);
        assert!(
            serde_json::from_str::<BudgetSettings>(r#"{"total_max_bytes":2048}"#).is_err(),
            "总量是派生值，不作为配置键"
        );
    }
}
