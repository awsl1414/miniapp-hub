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
        CandidatePublication, DownloadPlan, Unavailable,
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
    /// 客户端的下行方式：`direct` 用部署配置的直链，`node` 用本轮节点的 `/download`。
    ///
    /// 故意不给缺省值：它决定客户端本轮能否量到下行，缺少或写错会让测速
    /// 完全不可用，所以启动预检就拒绝，逼运维显式选一个。
    download_source: Option<DownloadSource>,
    /// 直链地址，`download_source: direct` 时必填。
    ///
    /// 地址指向哪个 CDN 是部署方的事：换 CDN 只改这个值，代码不改。`node` 模式下
    /// 不读它，但填了仍然校验。
    download_url: Option<String>,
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
            download_url: None,
        }
    }
}

/// `settings.products.precision_speed.candidates.download_source` 的两个取值。
///
/// 只允许二选一，不存在「优先直链、直链挂了再走节点」这类运行期列表：
/// 同一部署同一时间只有一种下行方式，换了配置下一轮才生效。取值描述下载方式而非
/// 供应商，换 CDN 不改代码。
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DownloadSource {
    Direct,
    Node,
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
    /// `direct` 与 `node` 只差地址：`direct` 用部署配置的直链，`node` 用本轮节点的
    /// `/download`，两者都落到同一个 `DownloadPlan`，不另写一份测量或校验实现。
    pub(crate) fn download(&self) -> Result<DownloadPlan> {
        let source = self
            .download_source
            .ok_or_else(|| Error::string("精准测速候选缺少 download_source"))?;
        // 填了的地址都要合法，不只是当前方式那一份：切方式时不该才发现地址写错了。
        let direct = self
            .download_url
            .as_deref()
            .map(Self::planned)
            .transpose()?;
        match source {
            DownloadSource::Node => Ok(DownloadPlan::Node),
            DownloadSource::Direct => {
                direct.ok_or_else(|| Error::string("精准测速直链下载源需要 download_url"))
            }
        }
    }

    /// 直链地址校验的唯一入口：https 绝对地址、必须有路径、不带 query 与 fragment。
    fn planned(raw: &str) -> Result<DownloadPlan> {
        DownloadPlan::direct(raw).ok_or_else(|| Error::string("精准测速直链下载地址无效"))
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

    /// 不可用时解释「缺哪一步证据」。
    ///
    /// 只用于日志：不改变准入结果，也不参与响应。默认不解释，夹具实现直接沿用。
    async fn report_unavailable(&self, _app: &Binding, _now_ms: u64) {}
}

/// 生产发布读取器：按应用分派的权威来源与持久证据。
///
/// 装配只给绑定到 Precision Speed 的应用登记来源；没有来源、微信双栏未写入、
/// 目录过期或缺少健康/计量证据时，`current` 返回 `Ok(None)`，路由按设计 503。
///
/// 地域提示进同一读视图：候选排序需要它，投影拿到的是「这次请求看到的节点 + 这次
/// 请求的地域」这一份快照，而不是全局预排序结果。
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
        hint: Option<&RegionHint>,
        now_ms: u64,
    ) -> std::result::Result<Option<CurrentPublication>, Unavailable> {
        let Some(source) = self.sources.get(&app.id()) else {
            return Ok(None);
        };
        publication_snapshot::current(&self.db, source, self.evidence.as_ref(), app, hint, now_ms)
            .await
    }

    /// 503 分因：直接回答缺目录、双栏、端点事实、健康还是计量。
    ///
    /// 读视图把各类不可用统一成 `Unavailable`（那是读侧准入的事），排查时则不然：
    /// 一次 503 不说明原因，只能靠猜。这里用证据台账的只读汇总给出最上游的缺口，
    /// 不复制准入判据：它回答「台账里缺什么」，不回答「这条节点能不能下发」。
    async fn report_unavailable(&self, app: &Binding, now_ms: u64) {
        match crate::miniapps::precision_speed::catalog::health::evidence_state(
            &self.db, app, now_ms,
        )
        .await
        {
            Ok(state) => crate::log_warn!(
                LogDomain::MINIAPP_PRECISION_SPEED,
                app = app.key(),
                missing = state.missing().unwrap_or("none"),
                members = state.members,
                endpoint_facts = state.endpoint_facts,
                health = state.health,
                metering = state.metering,
                earliest_deadline_ms = state.earliest_deadline_ms.unwrap_or(0),
                "precision_speed_candidates_unavailable"
            ),
            // 诊断失败时也留下原因分类：只写 `evidence_unreadable` 会把「目录载荷
            // 指纹不符」与「数据库读失败」混成一条，排查时又只能靠猜。
            Err(error) => crate::log_warn!(
                LogDomain::MINIAPP_PRECISION_SPEED,
                app = app.key(),
                missing = "evidence_unreadable",
                reason = evidence_error(&error),
                "precision_speed_candidates_unavailable"
            ),
        }
    }
}

/// 不可用诊断的最小间隔。持续 503 时客户端会反复重试，无限频会把日志刷满，
/// 而排查真正需要的是「是什么原因」，30 秒一条足够跟上状态变化。
const UNAVAILABLE_REPORT_INTERVAL: Duration = Duration::from_secs(30);

/// 诊断读失败的稳定分类，不记错误原文（同 `precision_speed_evidence_row_unreadable`
/// 的口径：分类能聚合告警，原文会随结构体字段名漂移）。
fn evidence_error(
    error: &crate::miniapps::precision_speed::catalog::publication_gate::publication_facts::StoreError,
) -> &'static str {
    use crate::miniapps::precision_speed::catalog::publication_gate::publication_facts::StoreError;
    match error {
        StoreError::InvalidInput => "invalid_input",
        StoreError::Inconsistent => "inconsistent",
        StoreError::ClockUnavailable => "clock_unavailable",
        StoreError::CommitUnknown(_) => "commit_unknown",
        StoreError::Database(_) => "database",
        StoreError::Encoding(_) => "encoding",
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
    /// 不可用诊断的限频：同一应用 30 秒内只打一条，避免持续 503 时刷屏。
    unavailable_reports: Mutex<HashMap<AppId, Instant>>,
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
            unavailable_reports: Mutex::new(HashMap::new()),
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
        let outcome = self.read_publication(app, raw, peer, headers).await;
        // 503 时补一条分因告警：读视图把各类不可用统一成同一个结果，排查时不然。
        if outcome
            .as_ref()
            .is_err_and(|error| *error == CandidateError::Unavailable)
        {
            self.report_unavailable(app).await;
        }
        outcome
    }

    /// 解释本次不可用缺哪一步证据；按应用限频，且不改变准入结果。
    async fn report_unavailable(&self, app: AppId) {
        let Some((binding, _)) = self.apps.get(&app) else {
            return;
        };
        if !self.should_report(app) {
            return;
        }
        let Ok(now_ms) = self.now_ms() else {
            return;
        };
        match self.source.as_ref() {
            Some(source) => source.report_unavailable(binding, now_ms).await,
            // 没有装配来源：这个部署根本没登记该应用的权威事实，不是证据过期。
            None => crate::log_warn!(
                LogDomain::MINIAPP_PRECISION_SPEED,
                app = binding.key(),
                missing = "source",
                "precision_speed_candidates_unavailable"
            ),
        }
    }

    fn should_report(&self, app: AppId) -> bool {
        let now = Instant::now();
        let mut reports = self
            .unavailable_reports
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match reports.get(&app) {
            Some(last) if now.saturating_duration_since(*last) < UNAVAILABLE_REPORT_INTERVAL => {
                false
            }
            _ => {
                reports.insert(app, now);
                true
            }
        }
    }

    async fn read_publication(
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
