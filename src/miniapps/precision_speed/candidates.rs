use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    num::NonZeroU32,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::http::HeaderMap;
use loco_rs::{Error, Result, app::AppContext};
use sea_orm::DatabaseConnection;
use tokio::time::{Instant, timeout_at};

use super::{
    catalog::publication_gate::{
        CandidatePublication, DownloadPlan, MirrorSource, Unavailable,
        publication_snapshot::{self, CurrentPublication, EvidenceReader, TrustedSource},
    },
    ingress::{Ingress, IngressMode},
    ip_region::{COMMUNITY_V3_19_0, OfflineRegionLookup, RegionHint, RegionLookup},
    public_read::QuotaWindow,
};
use crate::{
    platform::{
        applications::{AppId, Binding},
        query::{Field, KeyIssue, Parser, QueryError},
    },
    telemetry::LogDomain,
};

#[derive(serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct CandidateSettings {
    requests_per_minute: NonZeroU32,
    query_timeout_ms: u64,
    ingress: IngressMode,
    trusted_proxies: Vec<IpAddr>,
    xdb_directory: Option<PathBuf>,
    /// 允许下发的适配器键。默认只登记已按实测协议实现的白名单；
    /// 即使登记，节点仍须具备当前健康与计量证据才会进入候选。
    #[serde(default = "default_adapters")]
    adapters: Vec<String>,
    /// 客户端的下行来源：`tuna` / `apple` 走镜像，`node` 走节点。
    ///
    /// 故意不给缺省值：它决定客户端本轮能否量到下行，缺少或写错会让测速
    /// 完全不可用，所以启动预检就拒绝，逼运维显式选一个。
    download_source: Option<DownloadSource>,
    /// 镜像地址，`download_source: tuna` 时必填。
    ///
    /// `node` 模式下不读它，但填了仍然校验。
    mirror_url: Option<String>,
    /// Apple 公开固件 CDN 上的 IPSW 地址，`download_source: apple` 时必填。
    ///
    /// 与 `mirror_url` 分开是因为两者是不同站点的不同文件；校验与下载路径完全共用，
    /// 只有地址本身不同。
    apple_mirror_url: Option<String>,
}

impl Default for CandidateSettings {
    fn default() -> Self {
        Self {
            requests_per_minute: NonZeroU32::new(600).unwrap_or(NonZeroU32::MIN),
            query_timeout_ms: 1000,
            ingress: IngressMode::Unknown,
            trusted_proxies: Vec::new(),
            xdb_directory: None,
            adapters: default_adapters(),
            download_source: None,
            mirror_url: None,
            apple_mirror_url: None,
        }
    }
}

/// `settings.products.precision_speed.candidates.download_source` 的三个取值。
///
/// 只允许三选一，不存在「优先镜像、镜像挂了再走节点」这类运行期列表：
/// 同一部署同一时间只有一种下行来源，换了配置下一轮才生效。`tuna` 与 `apple`
/// 的客户端协议相同（`Range` 分段），在 `DownloadPlan` 里共用镜像分支。
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DownloadSource {
    Tuna,
    Node,
    Apple,
}

/// `speedtest-cn-v3` 是 T5 实测的 ver=2 节点协议族：延迟走 WS 回显，
/// 吞吐走同主机 `/download` 与 `/upload`。后缀 `-v3` 是采集口径版本，
/// 与客户端 `SPEEDTEST_CN_V3_ADAPTER_ID` 必须同值。其他适配器默认不放行。
fn default_adapters() -> Vec<String> {
    vec![crate::miniapps::precision_speed::catalog::bridge::WEB_JOB_ADAPTER.to_owned()]
}

impl CandidateSettings {
    pub(crate) fn validated_ingress(&self) -> Result<Ingress> {
        Ingress::validate(self.ingress, &self.trusted_proxies)
            .map_err(|_| Error::string("精准测速候选设置无效"))
    }

    fn budget(&self) -> Result<Duration> {
        if !(1..=1500).contains(&self.query_timeout_ms) {
            return Err(Error::string("精准测速候选设置无效"));
        }
        Ok(Duration::from_millis(self.query_timeout_ms))
    }

    pub(crate) fn adapters(&self) -> &[String] {
        &self.adapters
    }

    /// 把配置解析成读侧的单一取值。
    ///
    /// 没有缺省值：它决定客户端本轮能不能量到下行，缺失或写错会让测速完全不可用。
    /// 调用方只在真的下发候选时才要求它（见 `startup::Settings::validate` 与
    /// `prepare_with_ingress`），没启用 precision-speed 的部署不受影响。
    ///
    /// `tuna` 与 `apple` 只差地址与标签：两者都经 `DownloadPlan::mirror` 校验、都落到
    /// `DownloadPlan::Mirror`，不另写一份测量或校验实现。两份地址都填了也只校验、不合成
    /// 优先级：同一部署同一时间只有一种下行源。
    pub(crate) fn download(&self) -> Result<DownloadPlan> {
        let source = self
            .download_source
            .ok_or_else(|| Error::string("精准测速候选缺少 download_source"))?;
        // 填了的地址都要合法，不只是当前来源那一份：切来源时不该才发现地址写错了。
        let tuna = self
            .mirror_url
            .as_deref()
            .map(|raw| Self::planned(raw, MirrorSource::Tuna))
            .transpose()?;
        let apple = self
            .apple_mirror_url
            .as_deref()
            .map(|raw| Self::planned(raw, MirrorSource::Apple))
            .transpose()?;
        match source {
            DownloadSource::Node => Ok(DownloadPlan::Node),
            DownloadSource::Tuna => {
                tuna.ok_or_else(|| Error::string("精准测速镜像下载源需要 mirror_url"))
            }
            DownloadSource::Apple => {
                apple.ok_or_else(|| Error::string("精准测速 Apple CDN 下载源需要 apple_mirror_url"))
            }
        }
    }

    /// 镜像地址校验的唯一入口。`tuna` 与 `apple` 的地址要求相同（https 绝对地址、
    /// 必须有路径、不带 query 与 fragment），所以不因为多了一个来源就拷一份判据：
    /// 两份判据迟早会分叉，而客户端只认一套口径。
    fn planned(raw: &str, source: MirrorSource) -> Result<DownloadPlan> {
        DownloadPlan::mirror(raw, source).ok_or_else(|| Error::string("精准测速镜像地址无效"))
    }

    /// 启用 TUNA 时点名它的已知风险。
    ///
    /// 公共镜像站服务 apt 下载，带宽成本敏感；测速每轮要拉几百 MB，对它们等于滥用。
    /// 实测 TUNA 按 `Referer` 封 `servicewechat.com`（微信客户端自动附加，代码去不掉），
    /// 华为云 WAF 连发几段后封 IP、阿里云跳到已不可达的主机、南大依赖小程序带不上的
    /// cookie。因此镜像源保留协议实现但默认关闭（`node`），这里不拒绝启动——开关要能
    /// 开——只在启动日志里留下证据，提醒运维先拿真实小程序验证目标镜像是否可用。
    ///
    /// Apple CDN 实测不按 `Referer` 封（2026-12-04，真实微信头连续 60 秒单连接
    /// 915.5 MB、无 429），上面那条风险在它身上不存在，所以不为它打 warn：固件路径随
    /// Apple 发版失效属于配置维护，变 404 会直接体现为测速失败，不需要一条每次启动都
    /// 刷的警告来提醒。只为真实存在的运行期风险告警。
    fn warn_mirror_risk(download: &DownloadPlan) {
        let DownloadPlan::Mirror { url, source } = download else {
            return;
        };
        if *source != MirrorSource::Tuna {
            return;
        }
        crate::log_warn!(
            LogDomain::MINIAPP_PRECISION_SPEED,
            source = source.channel().token(),
            mirror = %url,
            risk = "公共镜像站可能按 Referer 或频率封禁微信小程序流量，启用前请先用真实小程序验证",
            "precision_speed_mirror_download_source_enabled"
        );
    }

    pub(crate) fn validate(&self) -> Result<Ingress> {
        self.budget()?;
        if self.adapters.len() > 8
            || self.adapters.iter().any(|key| {
                key.is_empty()
                    || key.len() > 128
                    || !key
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
            })
        {
            return Err(Error::string("精准测速候选适配器名单无效"));
        }
        self.validated_ingress()
    }
}

#[async_trait::async_trait]
pub(crate) trait PublicationReader: Send + Sync {
    async fn current(
        &self,
        app: &Binding,
        hint: Option<&RegionHint>,
        now_ms: u64,
    ) -> std::result::Result<Option<CurrentPublication>, Unavailable>;
}

/// 生产发布读取器：按应用分派的权威来源与持久证据。
///
/// 装配只给绑定到 Precision Speed 的应用登记来源；没有来源、微信双栏未写入、
/// 目录过期或缺少健康/计量证据时，`current` 返回 `Ok(None)`，路由按设计 503。
pub(crate) struct SnapshotReader {
    pub(crate) db: DatabaseConnection,
    pub(crate) sources: HashMap<AppId, TrustedSource>,
    pub(crate) evidence: Arc<dyn EvidenceReader>,
}

#[async_trait::async_trait]
impl PublicationReader for SnapshotReader {
    async fn current(
        &self,
        app: &Binding,
        _hint: Option<&RegionHint>,
        now_ms: u64,
    ) -> std::result::Result<Option<CurrentPublication>, Unavailable> {
        let Some(source) = self.sources.get(&app.id()) else {
            return Ok(None);
        };
        publication_snapshot::current(&self.db, source, self.evidence.as_ref(), app, now_ms).await
    }
}

pub(crate) struct CandidateRuntime {
    apps: HashMap<AppId, (Binding, Quota)>,
    budget: Duration,
    limit: NonZeroU32,
    ingress: Arc<Ingress>,
    region: OfflineRegionLookup,
    source: Option<Arc<dyn PublicationReader>>,
    adapters: Vec<String>,
    /// 已校验的下行来源；读侧只按它填响应级 `download`，不再回退到候选端点。
    download: DownloadPlan,
    #[cfg(test)]
    fixture_now: Option<u64>,
}

#[derive(Default)]
struct Quota(Mutex<QuotaWindow>);

impl Quota {
    fn take(&self, now: Instant, limit: NonZeroU32) -> std::result::Result<(), u64> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take(now, limit)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CandidateError {
    NotFound,
    BadRequest,
    /// 查询键被拒绝：未知键或已声明键的值不合法，逐条带回显项。
    InvalidInput(Vec<KeyIssue>),
    Limited(u64),
    Unavailable,
}

#[derive(Debug, Default)]
struct Selection {
    has_system_proxy: Option<bool>,
    use_ip_hint: bool,
}

impl Selection {
    fn parse(raw: Option<&str>) -> std::result::Result<Self, CandidateError> {
        let mut parser = Parser::new(raw.unwrap_or_default());
        let (mut proxy, mut hint) = (None, None);
        while let Some(Field { key, value }) =
            parser.next().map_err(|_| CandidateError::BadRequest)?
        {
            match (key.as_str(), value.as_str()) {
                ("has_system_proxy" | "use_ip_hint", "true" | "false") => {
                    let slot = if key == "has_system_proxy" {
                        &mut proxy
                    } else {
                        &mut hint
                    };
                    if slot.replace(value == "true").is_some() {
                        parser.invalid(&key);
                    }
                }
                ("has_system_proxy" | "use_ip_hint", _) => parser.invalid(&key),
                _ => parser.unknown(&key),
            }
        }
        let selection = parser.finish(Self {
            has_system_proxy: proxy,
            use_ip_hint: hint.unwrap_or(false),
        });
        selection.map_err(|error| match error {
            QueryError::Malformed => CandidateError::BadRequest,
            QueryError::Issues(issues) => CandidateError::InvalidInput(issues),
        })
    }

    async fn hint(
        &self,
        ingress: &Ingress,
        lookup: &impl RegionLookup,
        peer: Option<SocketAddr>,
        headers: &HeaderMap,
    ) -> Option<RegionHint> {
        if !self.use_ip_hint || self.has_system_proxy == Some(true) {
            return None;
        }
        lookup.lookup(ingress.source(peer, headers)?).await
    }
}

impl CandidateRuntime {
    #[cfg(test)]
    pub(crate) async fn prepare<'a>(
        settings: CandidateSettings,
        apps: impl Iterator<Item = &'a Binding>,
        source: Option<Arc<dyn PublicationReader>>,
    ) -> Result<Self> {
        let ingress = Arc::new(settings.validated_ingress()?);
        Self::prepare_with_ingress(settings, ingress, apps, source).await
    }

    pub(crate) async fn prepare_with_ingress<'a>(
        settings: CandidateSettings,
        ingress: Arc<Ingress>,
        apps: impl Iterator<Item = &'a Binding>,
        source: Option<Arc<dyn PublicationReader>>,
    ) -> Result<Self> {
        let budget = settings.budget()?;
        let download = settings.download()?;
        CandidateSettings::warn_mirror_risk(&download);
        let apps: HashMap<_, _> = apps
            .map(|app| (app.id(), (app.clone(), Quota::default())))
            .collect();
        let region = OfflineRegionLookup::default();
        if !ingress.is_unknown()
            && let Some(directory) = settings.xdb_directory
            && region.reload(directory, COMMUNITY_V3_19_0).await.is_err()
        {
            crate::log_warn!(
                LogDomain::MINIAPP_PRECISION_SPEED,
                "precision_speed_dual_stack_region_unavailable"
            );
        }
        Ok(Self {
            apps,
            budget,
            limit: settings.requests_per_minute,
            ingress,
            region,
            source,
            adapters: settings.adapters,
            download,
            #[cfg(test)]
            fixture_now: None,
        })
    }

    pub(crate) fn get(ctx: &AppContext) -> Option<Arc<Self>> {
        ctx.shared_store.get()
    }

    fn now_ms(&self) -> std::result::Result<u64, CandidateError> {
        #[cfg(test)]
        if let Some(now) = self.fixture_now {
            return Ok(now);
        }
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|duration| duration.as_millis().try_into().ok())
            .ok_or(CandidateError::Unavailable)
    }

    pub(crate) async fn read(
        &self,
        app: AppId,
        raw: Option<&str>,
        peer: Option<SocketAddr>,
        headers: &HeaderMap,
    ) -> std::result::Result<CandidatePublication, CandidateError> {
        let (binding, quota) = self.apps.get(&app).ok_or(CandidateError::NotFound)?;
        let selection = Selection::parse(raw)?;
        quota
            .take(Instant::now(), self.limit)
            .map_err(CandidateError::Limited)?;
        let source = self.source.as_ref().ok_or(CandidateError::Unavailable)?;
        let deadline = Instant::now() + self.budget;
        let (publication, started_at_ms) = timeout_at(deadline, async {
            let hint = selection
                .hint(&self.ingress, &self.region, peer, headers)
                .await;
            let started_at_ms = self.now_ms()?;
            let publication = source
                .current(binding, hint.as_ref(), started_at_ms)
                .await
                .map_err(|_| CandidateError::Unavailable)?
                .ok_or(CandidateError::Unavailable)?;
            Ok((publication, started_at_ms))
        })
        .await
        .map_err(|_| CandidateError::Unavailable)??;
        let now_ms = self.now_ms()?;
        if now_ms < started_at_ms {
            return Err(CandidateError::Unavailable);
        }
        let result = self.project(binding, publication, now_ms);
        if Instant::now() >= deadline {
            return Err(CandidateError::Unavailable);
        }
        result
    }

    fn project(
        &self,
        binding: &Binding,
        publication: CurrentPublication,
        now: u64,
    ) -> std::result::Result<CandidatePublication, CandidateError> {
        // 投放给客户端的能力由已登记的适配器决定，不按数据猜测：生产只放行
        // `adapters` 中登记且已按实测协议实现的协议族；测试装配改用夹具适配器。
        // 白名单本身不构成发布资格，缺少健康或计量证据时仍 503。
        #[cfg(test)]
        if self.fixture_now.is_some() {
            return publication
                .snapshot
                .project_fixture(
                    binding.wechat_app_id(),
                    &publication.hub_url,
                    now,
                    &self.download,
                )
                .map_err(|_| CandidateError::Unavailable);
        }
        publication
            .snapshot
            .project_supported(
                binding.wechat_app_id(),
                &publication.hub_url,
                now,
                &self.download,
                |key| self.adapters.iter().any(|adapter| adapter == key),
            )
            .map_err(|_| CandidateError::Unavailable)
    }
}

#[cfg(test)]
#[path = "candidate_tests.rs"]
mod tests;
