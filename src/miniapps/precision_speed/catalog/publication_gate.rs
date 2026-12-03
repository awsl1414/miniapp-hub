use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

pub(crate) const VERSION: u8 = 1;
/// 一次响应最多下发多少条候选：合格节点更多时按目录成员顺序截断。
///
/// 它是下发条数的契约常量，改它要同步 schema `max_items`、控制器描述、OpenAPI、
/// 文档和客户端校验；它不是 `health.max_nodes`（可配置 1–16，控制健康作业每轮
/// 测几个），两者取值相同不意味着可以绑定。也不是目录规模或择优名额，更不是
/// `MAX_RESPONSE_BYTES` 的反推值：客户端拿到清单后对每条候选各做一次延迟交换
/// （`selectionMaxRequests` 固定为 1），清单越长，客户端选站阶段的探测次数和总等待
/// 越长，所以这个数由客户端探测预算的口径给定，与目录里有几个合格节点无关。取舍
/// 顺序仍由客户端用省份邻近、运营商和实测延迟完成，读侧只按目录成员原始顺序截断，
/// 不排序也不按地域挑选。
pub(crate) const MAX_PUBLISHED_CANDIDATES: usize = 6;
pub(crate) const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
pub(crate) const MAX_RESPONSE_BYTES: usize = 32 * 1024;

/// 测速预算的上界。客户端契约、OpenAPI 的 `maximum` 与配置预检共用这三个上限；
/// 具体取值由 `settings.products.precision_speed.budget` 给出，读侧不再二次裁剪。
///
/// 业务规则：上行、下行各自「时长或流量先到先停」——各最多测 10 秒；按下行
/// 1 GB/s、上行 100 MB/s 换算，下行累计最多 10 GB、上行累计最多 1 GB。总量是
/// 两个方向上限之和，不单独配置。
pub(crate) const DIRECTION_MAX_MS: u64 = 10_000;
pub(crate) const DOWNLOAD_MAX_BYTES: u64 = 10_000_000_000;
pub(crate) const UPLOAD_MAX_BYTES: u64 = 1_000_000_000;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CandidatePublication {
    #[schema(minimum = 1, maximum = 1)]
    version: u8,
    #[schema(pattern = "^[A-Za-z0-9._-]{1,128}$")]
    snapshot_version: String,
    #[schema(maximum = 9_007_199_254_740_991_u64)]
    as_of_ms: u64,
    #[schema(maximum = 9_007_199_254_740_991_u64)]
    expires_at_ms: u64,
    download: DownloadSource,
    #[schema(min_items = 1, max_items = 6)]
    candidates: Vec<Candidate>,
}

/// 客户端下行测量的来源。部署级单一取值，整条响应只有这一个，不由候选携带。
///
/// `source` 是显式的来源标签，客户端按它分派各自的测量协议：镜像走 `Range` 分段读，
/// 节点走自己的 `?size=`，两源不共用请求形状。客户端不靠比对主机名或 URL 形状猜来源。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DownloadSource {
    #[schema(pattern = "^https://", max_length = 2048)]
    url: String,
    source: DownloadChannel,
}

/// 下行来源的稳定标签，取值与成绩行保存的 `download_source` 令牌相同。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DownloadChannel {
    Tuna,
    Node,
    Apple,
}

impl DownloadChannel {
    /// 落库与响应共用同一组字符串，避免两处各写一套映射后漂移。
    pub(crate) fn token(self) -> &'static str {
        match self {
            Self::Tuna => "tuna",
            Self::Node => "node",
            Self::Apple => "apple",
        }
    }
}

/// 镜像来源。TUNA 与 Apple 的分发协议相同（`Range` 分段、只接受 `206`），所以共用
/// `DownloadPlan::Mirror` 这一条测量路径；区别只在响应标签与启动时点名的风险。
/// 单独成型是为了让 `Mirror` 不可能配上 `node` 标签：镜像与节点不是同一类来源。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MirrorSource {
    Tuna,
    Apple,
}

impl MirrorSource {
    pub(crate) fn channel(self) -> DownloadChannel {
        match self {
            Self::Tuna => DownloadChannel::Tuna,
            Self::Apple => DownloadChannel::Apple,
        }
    }
}

impl DownloadSource {
    /// 客户端要能真正请求到该地址：下行与上行共用同一条 requestdomain 证据。
    /// 镜像源没在微信请求域名里登记时整条响应不可用（503），而不是下发一个
    /// 客户端一定会失败的地址。
    fn permitted(
        url: String,
        channel: DownloadChannel,
        domains: &Domains,
    ) -> Result<Self, Unavailable> {
        let endpoint = Endpoint::parse(&url, "https").ok_or(Unavailable)?;
        domains
            .allows_request(&endpoint)
            .then_some(Self {
                url,
                source: channel,
            })
            .ok_or(Unavailable)
    }
}

/// 启动时由配置解析出的下行来源。读侧只按它取一个值，既不按候选回退，
/// 也不在同一响应里混用两种来源。
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum DownloadPlan {
    /// 镜像：整条响应用同一个固定地址。`tuna` 与 `apple` 走同一条协议，只有 `source`
    /// 不同——它决定响应标签与（仅 `tuna` 有的）启动风险提示，不改变任何测量逻辑。
    Mirror { url: String, source: MirrorSource },
    /// 节点：用本轮唯一候选所属节点的 `/download`。
    Node,
}

impl DownloadPlan {
    /// 镜像地址必须是 https 绝对地址、必须有路径，且不带查询与片段：客户端会自己拼
    /// `?size=N`，地址里已有查询参数会让测量目标不可控。
    ///
    /// 路径这一条与前端 DTO 同口径（`candidate-dto-v1.ts` 的 `downloadSource` 要求
    /// `https://<host>/<至少一个字符>`）：裸 origin 或根路径不构成一次下载，前端会整批
    /// 拒掉这个响应，所以启动预检就不同意——不能 Hub 放行、客户端必拒。
    ///
    /// 两个镜像来源共用这一个入口，不各写一份校验：Apple CDN 与 TUNA 对客户端的要求
    /// 一样，分开校验只会让其中一份悄悄放宽。
    pub(crate) fn mirror(raw: &str, source: MirrorSource) -> Option<Self> {
        let endpoint = Endpoint::parse(raw, "https")?;
        (endpoint.has_path() && !raw.contains('?')).then(|| Self::Mirror {
            url: raw.to_owned(),
            source,
        })
    }

    /// 落库用的稳定令牌。成绩行只记这个令牌，不记完整镜像地址：换镜像或换来源后同一类
    /// 下行仍可对得上，而具体 URL 已在部署配置里逐份保留。
    #[allow(dead_code, reason = "只由成绩保存路径取用；只读测试装配不需要")]
    pub(crate) fn token(&self) -> &'static str {
        self.channel().token()
    }

    /// 响应级 `download.source` 的取值，与 `token()` 同源。
    fn channel(&self) -> DownloadChannel {
        match self {
            Self::Mirror { source, .. } => source.channel(),
            Self::Node => DownloadChannel::Node,
        }
    }

    /// 一条响应最多下发几条候选。
    ///
    /// 节点模式下只能下发一条：下载与上传必须落在同一节点。成绩按
    /// `(nodeId, methodId)` 归档，若下载取自甲节点而客户端选中的是乙节点，
    /// 榜单会把甲节点（或镜像）的下行速率记在乙节点名下。镜像模式没有这个
    /// 约束，候选的下载来源与节点无关，仍按目录顺序下发前 `MAX_PUBLISHED_CANDIDATES` 条。
    fn candidate_limit(&self) -> usize {
        match self {
            Self::Mirror { .. } => MAX_PUBLISHED_CANDIDATES,
            Self::Node => 1,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    #[schema(pattern = "^[A-Za-z0-9._-]{1,128}$")]
    id: String,
    #[schema(min_length = 1, max_length = 80)]
    label: String,
    #[schema(required = true, min_length = 1, max_length = 80)]
    operator: Option<String>,
    #[schema(required = true, min_length = 1, max_length = 80)]
    province: Option<String>,
    #[schema(required = true, min_length = 1, max_length = 80)]
    city: Option<String>,
    #[schema(pattern = "^[A-Za-z0-9._-]{1,128}$")]
    adapter_id: String,
    #[schema(maximum = 9_007_199_254_740_991_u64)]
    expires_at_ms: u64,
    #[schema(pattern = "^wss://", max_length = 2048)]
    socket_url: String,
    #[schema(pattern = "^https://", max_length = 2048)]
    upload_url: String,
    control: Control,
    budget: Budget,
}

#[allow(dead_code, reason = "标准装配尚无已登记适配器生成控制入口")]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub(crate) enum Control {
    HttpsRequest {
        #[schema(pattern = "^https://", max_length = 2048)]
        url: String,
    },
    Socket,
}

/// 节点下发的测速预算。
///
/// 取值来自 `settings.products.precision_speed.budget`，由启动预检保证落在上界内；
/// 这里不再按产品上限裁剪，避免同一件事同时由配置和运行期两层表达。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Budget {
    #[schema(minimum = 1, maximum = 2000)]
    pub selection_max_ms: u64,
    #[schema(minimum = 1, maximum = 1)]
    pub selection_max_requests: u64,
    #[schema(minimum = 1, maximum = 10_000)]
    pub download_max_ms: u64,
    #[schema(minimum = 1, maximum = 10_000)]
    pub upload_max_ms: u64,
    #[schema(minimum = 1, maximum = 10_000_000_000_u64)]
    pub download_max_bytes: u64,
    #[schema(minimum = 1, maximum = 1_000_000_000_u64)]
    pub upload_max_bytes: u64,
    #[schema(minimum = 2, maximum = 11_000_000_000_u64)]
    pub total_max_bytes: u64,
}

/// 节点的实测端点。按 T5 协议实测：延迟走 `wss://…/ws` 文本回显，
/// 上行走同主机同端口的 `POST /upload`。
///
/// 候选契约只剩 socket 与 upload，二者必须存在、同属一个完整主机名且端口一致；
/// 缺任一端点时节点不可下发，否则客户端即使拿到候选也无处执行上行测量。
///
/// `download_url` 不再是候选字段，只是节点自身的 `/download` 事实：下行来源由部署
/// 配置决定（`DownloadPlan`），节点模式下才用它填响应级 `download.url`。它因此不进
/// 端点指纹、也不参与同主机同端口校验——否则换镜像源会让既有健康证据整体失效。
#[derive(Clone)]
pub(crate) struct Endpoints {
    pub socket_url: String,
    pub download_url: String,
    pub upload_url: String,
    pub control: Control,
}

impl Endpoints {
    // 使用原文绑定端点事实和健康；规范化会丢失微信 request 栏需要的显式 :443。
    pub(crate) fn fingerprint(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        let mut field = |text: &str| {
            hash.update((text.len() as u64).to_be_bytes());
            hash.update(text.as_bytes());
        };
        field(&self.socket_url);
        field(&self.upload_url);
        match &self.control {
            Control::HttpsRequest { url } => {
                field("https-request");
                field(url);
            }
            Control::Socket => field("socket"),
        }
        hash.finalize().into()
    }

    /// 返回 socket 与全部 HTTPS 端点（上传及可选控制入口）。
    /// 上传必须与 socket 同主机同端口：客户端按两项 effective port 一致
    /// 才授权整条候选，Hub 放行不同端口会让候选表面 200、客户端整条丢弃。
    /// 控制入口只要求同主机，其端口由 requestdomain 逐端口精确登记。
    pub(crate) fn validated(&self) -> Option<(Endpoint, Vec<Endpoint>)> {
        let socket = Endpoint::parse(&self.socket_url, "wss")?;
        let upload = Endpoint::parse(&self.upload_url, "https")?;
        if upload.host != socket.host || upload.effective_port() != socket.effective_port() {
            return None;
        }
        let mut https = vec![upload];
        if let Control::HttpsRequest { url } = &self.control {
            let request = Endpoint::parse(url, "https")?;
            if request.host != socket.host {
                return None;
            }
            https.push(request);
        }
        Some((socket, https))
    }
}

pub(crate) struct Endpoint {
    url: Url,
    pub(crate) host: String,
    pub(crate) explicit_port: Option<u16>,
}

impl Endpoint {
    fn parse(raw: &str, scheme: &str) -> Option<Self> {
        if raw.len() > 2048 || !raw.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') {
            return None;
        }
        let (actual_scheme, rest) = raw.split_once("://")?;
        if actual_scheme != scheme
            || raw.contains('#')
            || rest.split('%').skip(1).any(|suffix| {
                !suffix
                    .as_bytes()
                    .get(..2)
                    .is_some_and(|pair| pair.iter().all(u8::is_ascii_hexdigit))
            })
        {
            return None;
        }
        let authority = rest.split(['/', '?']).next()?;
        let (raw_host, explicit_port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(parse_port(port)?)),
            None => (authority, None),
        };
        if !dns_name(raw_host) {
            return None;
        }
        let url = Url::parse(raw).ok()?;
        let host = url.domain()?.to_owned();
        host.eq_ignore_ascii_case(raw_host).then_some(Self {
            url,
            host,
            explicit_port,
        })
    }

    pub(crate) fn effective_port(&self) -> u16 {
        self.explicit_port.unwrap_or(443)
    }

    /// 是否指向一个具体资源，而不是裸 origin 或根路径。
    ///
    /// 判据取自规范化后的路径：`https://host` 与 `https://host/` 都是 `/`，`/` 之后
    /// 至少一个字符才算一次下载。规范化只会让结果更严（`/%2e` 归一成根路径），方向是
    /// 安全的：Hub 绝不放行一个客户端会拒的地址。
    fn has_path(&self) -> bool {
        self.url.path().len() > 1
    }

    fn domain_origin(raw: &str, scheme: &str) -> Option<Self> {
        let endpoint = Self::parse(raw, scheme)?;
        let (_, rest) = raw.split_once("://")?;
        match rest.split_once('/') {
            Some((_, "")) | None if !rest.contains('?') => Some(endpoint),
            _ => None,
        }
    }
}

fn parse_port(raw: &str) -> Option<u16> {
    if !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port = raw.parse().ok()?;
    (port != 0).then_some(port)
}

fn dns_name(host: &str) -> bool {
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

/// 调用方从同一当前读视图取证；查询失败不构造空栏，也不刷新最后一次成功的截止。
#[derive(Clone)]
pub(crate) struct DomainEvidence {
    pub app_id: String,
    pub revision: String,
    pub expires_at_ms: u64,
    pub requestdomain: Vec<String>,
    pub wsrequestdomain: Vec<String>,
}

struct Domains {
    requests: HashSet<(String, Option<u16>)>,
    sockets: HashSet<String>,
}

impl Domains {
    fn parse(facts: &DomainEvidence) -> Option<Self> {
        Some(Self {
            requests: facts
                .requestdomain
                .iter()
                .map(|raw| {
                    let endpoint = Endpoint::domain_origin(raw, "https")?;
                    Some((endpoint.host, endpoint.explicit_port))
                })
                .collect::<Option<_>>()?,
            sockets: facts
                .wsrequestdomain
                .iter()
                .map(|raw| Some(Endpoint::domain_origin(raw, "wss")?.host))
                .collect::<Option<_>>()?,
        })
    }

    fn allows_request(&self, request: &Endpoint) -> bool {
        self.requests
            .contains(&(request.host.clone(), request.explicit_port))
    }
}

/// 节点的端点技术事实：该节点当前登记的地址、代次、端口和额度。
/// 投影只据此校验身份、代次、指纹、端口和截止；这里不含、也不要求任何许可或批准证据。
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct EndpointFacts {
    pub app_id: String,
    pub node_id: String,
    /// 端点/配置代次；换版后旧测量证据不能再用。
    pub endpoint_revision: String,
    pub adapter_id: String,
    pub endpoint_fingerprint: [u8; 32],
    pub socket_port: u16,
    pub expires_at_ms: u64,
    pub payload_limits: Budget,
}

/// 额度来自当前持久计量事实；旧探针已经完成不代表当前仍可发起新测量。
#[allow(dead_code, reason = "标准装配尚无计量读侧提供结果")]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Capacity {
    Available,
    Exhausted,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct MeasurementBinding {
    pub app_id: String,
    pub node_id: String,
    pub snapshot_version: String,
    pub catalog_revision: String,
    /// 端点/配置代次，与 `EndpointFacts::endpoint_revision` 对应。
    pub endpoint_revision: String,
    pub domain_revision: String,
    pub endpoint_fingerprint: [u8; 32],
    pub adapter_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct DownloadEnd {
    pub round: String,
    pub effective_bytes: u64,
    pub elapsed_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct UploadReceipt {
    pub ack_round: String,
    pub server_received_bytes: u64,
    pub elapsed_ms: u64,
}

/// 由已登记的适配实现认定结束和实收；升级、发送成功或部分进度不能构造结束证据。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Completion {
    pub binding: MeasurementBinding,
    pub round: String,
    pub completed_at_ms: u64,
    pub download_end: Option<DownloadEnd>,
    pub upload_end_receipt: Option<UploadReceipt>,
    pub consumed_payload: ConsumedPayload,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ConsumedPayload {
    pub download_bytes: u64,
    pub upload_bytes: u64,
}

impl ConsumedPayload {
    fn fits(&self, budget: Budget) -> bool {
        self.download_bytes <= budget.download_max_bytes
            && self.upload_bytes <= budget.upload_max_bytes
            && self
                .download_bytes
                .checked_add(self.upload_bytes)
                .is_some_and(|total| total <= budget.total_max_bytes)
    }
}

impl Completion {
    pub(crate) fn is_valid(
        &self,
        current: &MeasurementBinding,
        current_round: &str,
        budget: Budget,
        now_ms: u64,
        deadline_ms: u64,
    ) -> bool {
        let (Some(download), Some(upload)) = (&self.download_end, &self.upload_end_receipt) else {
            return false;
        };
        // 双向均在边界内完成时允许恰好用完该轮载荷；当前共享额度另行判断。
        &self.binding == current
            && now_ms < deadline_ms
            && deadline_ms <= MAX_SAFE_INTEGER
            && !current_round.is_empty()
            && self.round == current_round
            && download.round == current_round
            && upload.ack_round == current_round
            && self.completed_at_ms <= now_ms
            && (1..=budget.download_max_ms).contains(&download.elapsed_ms)
            && (1..=budget.upload_max_ms).contains(&upload.elapsed_ms)
            && (1..=self.consumed_payload.download_bytes).contains(&download.effective_bytes)
            && (1..=self.consumed_payload.upload_bytes).contains(&upload.server_received_bytes)
            && self.consumed_payload.fits(budget)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Health {
    pub expires_at_ms: u64,
    pub current_round: String,
    pub completion: Completion,
}

#[derive(Clone)]
pub(crate) struct Node {
    pub id: String,
    pub label: String,
    pub operator: Option<String>,
    pub province: Option<String>,
    pub city: Option<String>,
    pub adapter_id: String,
    pub endpoints: Endpoints,
    pub endpoint_facts: Option<EndpointFacts>,
    pub capacity: Capacity,
    pub health: Option<Health>,
}

#[derive(Clone)]
pub(crate) struct Snapshot {
    pub version: u8,
    pub snapshot_version: String,
    pub app_id: String,
    pub catalog_revision: String,
    pub catalog_expires_at_ms: u64,
    pub publication_expires_at_ms: u64,
    pub domains: Option<DomainEvidence>,
    // 读侧只筛选当前目录成员。优先顺序由上游在同一读视图中确定。
    pub ranked_nodes: Vec<Node>,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Unavailable;

impl Snapshot {
    #[allow(dead_code, reason = "标准投影在适配器白名单接入前只由测试装配调用")]
    pub(crate) fn project(
        &self,
        target_app_id: &str,
        hub_url: &str,
        now_ms: u64,
        download: &DownloadPlan,
    ) -> Result<CandidatePublication, Unavailable> {
        self.project_with(target_app_id, hub_url, now_ms, download, |_| false)
    }

    /// 受控夹具投影。适配器白名单由调用方显式给出：标准生产装配仍调 `project`，
    /// 因此真实数据库里的任何 `adapterId` 都不会被放行；只有测试装配或
    /// `candidate-adapter` 登记过的按键才可进入 200。
    pub(crate) fn project_supported(
        &self,
        target_app_id: &str,
        hub_url: &str,
        now_ms: u64,
        download: &DownloadPlan,
        supported: impl Fn(&str) -> bool,
    ) -> Result<CandidatePublication, Unavailable> {
        self.project_with(target_app_id, hub_url, now_ms, download, supported)
    }

    /// 测试夹具投影：放行 `FIXTURE_ADAPTER`，供既有夹具与受控集成测试复用。
    #[allow(dead_code, reason = "夹具投影只由测试装配调用")]
    pub(crate) fn project_fixture(
        &self,
        target_app_id: &str,
        hub_url: &str,
        now_ms: u64,
        download: &DownloadPlan,
    ) -> Result<CandidatePublication, Unavailable> {
        self.project_supported(target_app_id, hub_url, now_ms, download, |key| {
            key == FIXTURE_ADAPTER
        })
    }

    fn project_with(
        &self,
        target_app_id: &str,
        hub_url: &str,
        now_ms: u64,
        download: &DownloadPlan,
        supported: impl Fn(&str) -> bool,
    ) -> Result<CandidatePublication, Unavailable> {
        let evidence = self.domains.as_ref().ok_or(Unavailable)?;
        if self.version != VERSION
            || !token(&self.snapshot_version)
            || self.catalog_revision.is_empty()
            || target_app_id.is_empty()
            || self.app_id != target_app_id
            || evidence.app_id != target_app_id
            || evidence.revision.is_empty()
        {
            return Err(Unavailable);
        }
        let common_deadline = active_deadline(
            now_ms,
            [
                self.catalog_expires_at_ms,
                self.publication_expires_at_ms,
                evidence.expires_at_ms,
            ],
        )
        .ok_or(Unavailable)?;
        let domains = Domains::parse(evidence).ok_or(Unavailable)?;
        let hub = Endpoint::parse(hub_url, "https").ok_or(Unavailable)?;
        if !domains.allows_request(&hub) {
            return Err(Unavailable);
        }
        let mut ids = HashSet::new();
        if self.ranked_nodes.iter().any(|node| !ids.insert(&node.id)) {
            return Err(Unavailable);
        }
        let mut destinations = HashSet::new();
        // 节点模式下响应级下行取自唯一入选节点的 `/download`；镜像模式下不用它。
        let mut node_download_url = None;
        let candidates: Vec<_> = self
            .ranked_nodes
            .iter()
            .filter_map(|node| {
                if !supported(&node.adapter_id) {
                    return None;
                }
                let (socket, https) = node.endpoints.validated()?;
                if !domains.sockets.contains(&socket.host)
                    || https
                        .iter()
                        .any(|endpoint| !domains.allows_request(endpoint))
                {
                    return None;
                }
                let candidate = self.qualify(node, evidence, &socket, now_ms, common_deadline)?;
                if !destinations.insert(socket.url) {
                    return None;
                }
                node_download_url.get_or_insert_with(|| node.endpoints.download_url.clone());
                Some(candidate)
            })
            .take(download.candidate_limit())
            .collect();
        let expires_at_ms = candidates
            .iter()
            .map(|c| c.expires_at_ms)
            .min()
            .ok_or(Unavailable)?;
        let url = match download {
            DownloadPlan::Mirror { url, .. } => url.clone(),
            DownloadPlan::Node => node_download_url.ok_or(Unavailable)?,
        };
        let download = DownloadSource::permitted(url, download.channel(), &domains)?;
        let publication = CandidatePublication {
            version: VERSION,
            snapshot_version: self.snapshot_version.clone(),
            as_of_ms: now_ms,
            expires_at_ms,
            download,
            candidates,
        };
        if serde_json::to_vec(&publication)
            .map_err(|_| Unavailable)?
            .len()
            > MAX_RESPONSE_BYTES
        {
            return Err(Unavailable);
        }
        Ok(publication)
    }

    fn qualify(
        &self,
        node: &Node,
        domains: &DomainEvidence,
        socket: &Endpoint,
        now_ms: u64,
        common_deadline: u64,
    ) -> Option<Candidate> {
        let endpoint_facts = node.endpoint_facts.as_ref()?;
        let health = node.health.as_ref()?;
        let fingerprint = node.endpoints.fingerprint();
        if node.capacity != Capacity::Available
            || !token(&node.id)
            || !token(&node.adapter_id)
            || !display_text(&node.label)
            || [&node.operator, &node.province, &node.city]
                .into_iter()
                .flatten()
                .any(|s| !display_text(s))
            || endpoint_facts.app_id != self.app_id
            || endpoint_facts.node_id != node.id
            || endpoint_facts.adapter_id != node.adapter_id
            || endpoint_facts.endpoint_revision.is_empty()
            || endpoint_facts.endpoint_fingerprint != fingerprint
            || endpoint_facts.socket_port != socket.effective_port()
        {
            return None;
        }
        let expires_at_ms = active_deadline(
            now_ms,
            [
                common_deadline,
                endpoint_facts.expires_at_ms,
                health.expires_at_ms,
            ],
        )?;
        let budget = endpoint_facts.payload_limits;
        let binding = MeasurementBinding {
            app_id: self.app_id.clone(),
            node_id: node.id.clone(),
            snapshot_version: self.snapshot_version.clone(),
            catalog_revision: self.catalog_revision.clone(),
            endpoint_revision: endpoint_facts.endpoint_revision.clone(),
            domain_revision: domains.revision.clone(),
            endpoint_fingerprint: fingerprint,
            adapter_id: node.adapter_id.clone(),
        };
        health
            .completion
            .is_valid(
                &binding,
                &health.current_round,
                budget,
                now_ms,
                expires_at_ms,
            )
            .then(|| Candidate {
                id: node.id.clone(),
                label: node.label.clone(),
                operator: node.operator.clone(),
                province: node.province.clone(),
                city: node.city.clone(),
                adapter_id: node.adapter_id.clone(),
                expires_at_ms,
                socket_url: node.endpoints.socket_url.clone(),
                upload_url: node.endpoints.upload_url.clone(),
                control: node.endpoints.control.clone(),
                budget,
            })
    }
}

fn active_deadline(now_ms: u64, deadlines: impl IntoIterator<Item = u64>) -> Option<u64> {
    let mut first = None;
    for deadline in deadlines {
        if deadline <= now_ms || deadline > MAX_SAFE_INTEGER {
            return None;
        }
        first = Some(first.map_or(deadline, |previous: u64| previous.min(deadline)));
    }
    first
}

fn token(text: &str) -> bool {
    (1..=128).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn display_text(text: &str) -> bool {
    (1..=80).contains(&text.chars().count()) && !text.chars().any(char::is_control)
}

/// 测试夹具适配器键：只在测试二进制装配中出现，生产投影不认可它。
#[allow(dead_code, reason = "夹具适配器只由测试装配引用")]
pub(crate) const FIXTURE_ADAPTER: &str = "fixture-completion-v1";

#[allow(dead_code, reason = "写口尚无注册的权威来源，仅由专属集成测试调用")]
#[path = "publication_facts.rs"]
pub(crate) mod publication_facts;

#[allow(dead_code, reason = "只读组装待端点事实、健康与计量权威接线后方可注册")]
#[path = "publication_snapshot.rs"]
pub(crate) mod publication_snapshot;

#[cfg(test)]
#[path = "publication_gate_tests.rs"]
pub(crate) mod tests;
