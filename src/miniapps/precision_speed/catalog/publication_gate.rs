use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use crate::miniapps::precision_speed::ip_region::RegionHint;

pub(crate) const VERSION: u8 = 1;
/// 一次响应最多下发多少条候选：合格节点更多时按读侧打分顺序截断。
///
/// 它是下发条数的契约常量，改它要同步 schema `max_items`、控制器描述、OpenAPI、
/// 文档和客户端校验；它不是 `health.max_nodes`（可配置 1–16，控制健康作业每轮
/// 测几个），两者取值相同不意味着可以绑定。也不是目录规模或择优名额，更不是
/// `MAX_RESPONSE_BYTES` 的反推值：客户端拿到清单后对每条候选各做一次延迟交换
/// （`selectionMaxRequests` 固定为 1），清单越长，客户端选站阶段的探测次数和总等待
/// 越长，所以这个数由客户端探测预算的口径给定，与目录里有几个合格节点无关。
///
/// 两种下行方式都出满这个上限：`direct` 下候选不带下载地址，`node` 下每条候选
/// 自带自己节点的 `/download`，因此无论哪一种，客户端都能对多条候选探测选优。
/// 取舍顺序由读侧按运营商、地域、距离、新鲜度与健康档位打分后截断（见
/// `region_rank`），客户端再按实测延迟定稿。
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

/// 客户端下行测量的来源。部署级单一取值，整条响应只有 `source` 这一个标签。
///
/// `source` 是显式的下载方式标签，客户端按它分派各自的测量协议：直链走 `Range` 分段读，
/// 节点走自己的 `?size=`，两者不共用请求形状。客户端不靠比对主机名或 URL 形状猜下载方式。
///
/// 两种方式的地址位置不同，各自只有一条路径，没有「候选有就用候选」的回退：
///
/// - `direct`：地址在响应级 `url`，候选不带 `downloadUrl`。整轮都量同一个部署方配置的地址。
/// - `node`：地址在每条候选的 `downloadUrl`（该节点自己的 `/download`），响应级没有 `url`。
///   成绩按 `(nodeId, methodId)` 归档，下行必须与上行落在同一节点，所以地址跟着候选走。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DownloadSource {
    /// 只有直链模式有值；节点模式下整条响应没有响应级地址。
    #[schema(pattern = "^https://", max_length = 2048)]
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    source: DownloadChannel,
}

/// 下行来源的稳定标签，取值与成绩行保存的 `download_source` 令牌相同。
///
/// 两个取值描述的是**下载方式**而不是供应商：换 CDN 只改 `download_url`，
/// 不必改代码、令牌或成绩行的口径。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DownloadChannel {
    Direct,
    Node,
}

impl DownloadChannel {
    /// 落库与响应共用同一组字符串，避免两处各写一套映射后漂移。
    pub(crate) fn token(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Node => "node",
        }
    }
}

impl DownloadSource {
    /// 直链模式的响应级地址。客户端要能真正请求到它：下行与上行共用同一条
    /// requestdomain 证据，直链没在微信请求域名里登记时整条响应不可用（503），
    /// 而不是下发一个客户端一定会失败的地址。
    fn direct(url: String, domains: &Domains) -> Result<Self, Unavailable> {
        let endpoint = Endpoint::parse(&url, "https").ok_or(Unavailable)?;
        domains
            .allows_request(&endpoint)
            .then_some(Self {
                url: Some(url),
                source: DownloadChannel::Direct,
            })
            .ok_or(Unavailable)
    }

    /// 节点模式的响应级来源只有标签：每一条候选各自带自己的 `/download`，
    /// 逐条在候选准入时按 requestdomain 核对。
    fn node() -> Self {
        Self {
            url: None,
            source: DownloadChannel::Node,
        }
    }
}

/// 启动时由配置解析出的下行方式。读侧只按它取一个值，既不按候选回退，
/// 也不在同一响应里混用两种方式。
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum DownloadPlan {
    /// 直链：整条响应用部署方配置的同一个固定地址。地址指向哪个 CDN 由配置决定，
    /// 代码只认「直链」这种下载方式。
    Direct { url: String },
    /// 节点：每条候选取自己节点的 `/download`，候选与下载地址一一对应。
    Node,
}

impl DownloadPlan {
    /// 直链地址必须是 https 绝对地址、必须有路径，且不带查询与片段：客户端自己按
    /// `Range` 分段读取（不追加 `?size=`），地址里已有查询参数会让测量目标不可控。
    ///
    /// 路径这一条与前端 DTO 同口径（`candidate-dto-v1.ts` 的 `downloadSource` 要求
    /// `https://<host>/<至少一个字符>`）：裸 origin 或根路径不构成一次下载，前端会整批
    /// 拒掉这个响应，所以启动预检就不同意——不能 Hub 放行、客户端必拒。
    pub(crate) fn direct(raw: &str) -> Option<Self> {
        let endpoint = Endpoint::parse(raw, "https")?;
        (endpoint.has_path() && !raw.contains('?')).then(|| Self::Direct {
            url: raw.to_owned(),
        })
    }

    /// 落库用的稳定令牌。成绩行只记这个令牌，不记完整直链地址：换 CDN 后同一类
    /// 下行仍可对得上，而具体 URL 已在部署配置里逐份保留。
    #[allow(dead_code, reason = "只由成绩保存路径取用；只读测试装配不需要")]
    pub(crate) fn token(&self) -> &'static str {
        self.channel().token()
    }

    /// 响应级 `download.source` 的取值，与 `token()` 同源。
    fn channel(&self) -> DownloadChannel {
        match self {
            Self::Direct { .. } => DownloadChannel::Direct,
            Self::Node => DownloadChannel::Node,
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
    /// 节点模式下本候选自己的下行地址（该节点的 `/download`）；直链模式不发这个字段。
    ///
    /// 两种方式各只有一条路径：直链的地址在响应级 `download.url`，节点看这里。
    /// 客户端拿到的下行与上行因此永远属于同一个节点，不会把甲节点的下行记到乙节点名下。
    #[schema(pattern = "^https://", max_length = 2048)]
    #[serde(skip_serializing_if = "Option::is_none")]
    download_url: Option<String>,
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
/// `download_url` 不再是候选字段，只是节点自身的 `/download` 事实：下行方式由部署
/// 配置决定（`DownloadPlan`），节点模式下才用它填响应级 `download.url`。它因此不进
/// 端点指纹、也不参与同主机同端口校验——否则换直链地址会让既有健康证据整体失效。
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
    /// 采集时的目录内容修订号。只作证据来源的追溯标识，不参与准入比较
    /// （见 `same_target`）。
    pub snapshot_version: String,
    pub catalog_revision: String,
    /// 端点/配置代次，与 `EndpointFacts::endpoint_revision` 对应。
    pub endpoint_revision: String,
    pub domain_revision: String,
    pub endpoint_fingerprint: [u8; 32],
    pub adapter_id: String,
}

impl MeasurementBinding {
    /// 两份证据是否指向同一个测量目标：应用、节点、端点代次、端点指纹与适配器。
    ///
    /// 这里刻意不比较三个代次戳（`snapshot_version`、`catalog_revision`、
    /// `domain_revision`）。准入时读视图已经按**当前**代次重算每个成员的端点指纹、
    /// 重读当前代的端点事实（`DatabaseEvidence::read`），并逐条拿当前双栏核对
    /// 候选的 socket 与上下行主机（`Snapshot::eligible_candidate`）。代次戳不一致
    /// 只说明「同代的别的成员或别的栏目变了」，不能据此否定一个端点与适配器都
    /// 没变、上一轮测量仍然成立的节点；除非比较这些字段，那种否定会在每次上游
    /// 内容变化时把整份健康证据一起作废，而健康测量要到下一个错峰相位才重写，
    /// 候选在这段窗口里恒为 503（实测 `catalog` 换版后约 90 秒）。
    ///
    /// 反过来，端点地址、端口、适配器真的变了就必然改变这里比较的字段，旧测量
    /// 照旧失效，等下一轮重测；截止、额度与档位由调用方另行判定。
    pub(crate) fn same_target(&self, current: &Self) -> bool {
        self.app_id == current.app_id
            && self.node_id == current.node_id
            && self.endpoint_revision == current.endpoint_revision
            && self.endpoint_fingerprint == current.endpoint_fingerprint
            && self.adapter_id == current.adapter_id
    }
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
///
/// 它只描述「这一轮的双向测量」：归属（目录代、端点代、双栏代、适配器）在
/// `Health::binding` 上，因为降档证据没有本轮测量，但仍需同一套归属校验。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Completion {
    pub round: String,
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
    /// 双向证据是否自洽：两端都在本轮完成、都在额度内，且本轮载荷与额度相符。
    /// 归属与截止不在这里判定，它们属于 `Health::valid_for`。
    pub(crate) fn is_valid(&self, current_round: &str, budget: Budget) -> bool {
        let (Some(download), Some(upload)) = (&self.download_end, &self.upload_end_receipt) else {
            return false;
        };
        // 双向均在边界内完成时允许恰好用完该轮载荷；当前共享额度另行判断。
        self.round == current_round
            && download.round == current_round
            && upload.ack_round == current_round
            && (1..=budget.download_max_ms).contains(&download.elapsed_ms)
            && (1..=budget.upload_max_ms).contains(&upload.elapsed_ms)
            && (1..=self.consumed_payload.download_bytes).contains(&download.effective_bytes)
            && (1..=self.consumed_payload.upload_bytes).contains(&upload.server_received_bytes)
            && self.consumed_payload.fits(budget)
    }
}

/// 健康档位。读侧只认这三档，且只有 `Healthy` 能声称双向可用。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum HealthTier {
    Healthy,
    Degraded,
    Dead,
}

impl HealthTier {
    #[allow(
        dead_code,
        reason = "档位令牌只被健康作业的日志取用；集成测试单独包含本文件时用不到它"
    )]
    pub(crate) fn token(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Degraded => "degraded",
            Self::Dead => "dead",
        }
    }
}

/// 一轮健康测量的结论。`Healthy` 带本轮双向完成证据；`Degraded` / `Dead` 不带。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "tier", rename_all = "lowercase")]
pub(crate) enum HealthEvidence {
    /// 延迟、下行、上行三段全部通过：唯一能声称双向可用的证据。
    Healthy { completion: Completion },
    /// TLS 可达但业务段未通过。Hub 单一出口测不到不等于用户用不了，所以保留候选
    /// 并降权，而不是按失败关闭删证据。
    Degraded,
    /// 硬剔除：DNS/TCP/TLS 不通，或连续多轮只到降档。它只作为「已退场」标记落库，
    /// 读侧永远不会下发，同时保留连续失败轮数，避免节点在轮换里反弹回候选。
    Dead,
}

/// 健康证据。归属、完成时刻与有效期对所有档位都必须成立：降档与退场标记
/// 同样绑定当前目录代与端点代，旧代证据一律不得继承。
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Health {
    pub binding: MeasurementBinding,
    /// 本轮测量的完成时刻；新鲜度打分与「不得晚于当前」都读它。
    pub completed_at_ms: u64,
    pub expires_at_ms: u64,
    pub current_round: String,
    /// 连续未达 `healthy` 的轮数；healthy 归零。
    pub failure_streak: u32,
    pub evidence: HealthEvidence,
}

impl Health {
    pub(crate) fn tier(&self) -> HealthTier {
        match self.evidence {
            HealthEvidence::Healthy { .. } => HealthTier::Healthy,
            HealthEvidence::Degraded => HealthTier::Degraded,
            HealthEvidence::Dead => HealthTier::Dead,
        }
    }

    /// 归属、轮次、截止与双向证据是否都站在当前这一轮上。
    /// 归属按测量目标判定（`MeasurementBinding::same_target`），不要求整代修订号
    /// 相同：上游换版不会否定端点未变的测量。降档证据只需归属与截止成立；
    /// `dead` 永不返回 true —— 它本身就是退场标记。
    pub(crate) fn valid_for(
        &self,
        current: &MeasurementBinding,
        budget: Budget,
        now_ms: u64,
        deadline_ms: u64,
    ) -> bool {
        if !self.binding.same_target(current)
            || now_ms >= deadline_ms
            || deadline_ms > MAX_SAFE_INTEGER
            || self.current_round.is_empty()
            || self.completed_at_ms > now_ms
        {
            return false;
        }
        match &self.evidence {
            HealthEvidence::Healthy { completion } => {
                completion.is_valid(&self.current_round, budget)
            }
            HealthEvidence::Degraded => true,
            HealthEvidence::Dead => false,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Node {
    pub id: String,
    pub label: String,
    pub operator: Option<String>,
    pub province: Option<String>,
    pub city: Option<String>,
    /// 节点自报坐标，只用于读侧距离打分。缺坐标只是少一项加分，不影响准入。
    pub lat: Option<f64>,
    pub lon: Option<f64>,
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
    /// 请求侧的地域与运营商提示（XDB 双栈查出来的）。没有提示时只按新鲜度、
    /// 健康档位与节点 ID 排序，不把「查不到」当成同城。
    pub region: Option<RegionHint>,
    // 读侧只筛选当前目录成员；先后顺序由本投影按分数重新决定。
    pub ranked_nodes: Vec<Node>,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Unavailable;

/// 一条通过准入的候选及其排序键。
struct Eligible {
    rank: region_rank::Rank,
    /// 规范化后的 WSS 地址，用来按目的地去重：大小写或默认端口写法不同的两条
    /// 地址打到同一个地方，两条候选等于重复探测。
    destination: Url,
    candidate: Candidate,
}

/// 一次投影的只读输入。候选准入与排序都只读这几项，合成一个借用结构避免
/// 把同一组参数在多个函数间逐个传下去。
struct Projection<'a> {
    download: &'a DownloadPlan,
    evidence: &'a DomainEvidence,
    domains: &'a Domains,
    now_ms: u64,
    common_deadline: u64,
}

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
        let projection = Projection {
            download,
            evidence,
            domains: &domains,
            now_ms,
            common_deadline,
        };
        let mut destinations = HashSet::new();
        let mut eligible: Vec<Eligible> = Vec::new();
        for node in &self.ranked_nodes {
            let Some(candidate) = self.eligible_candidate(node, &projection, &supported) else {
                continue;
            };
            // 同一 WSS 目的地只留一条：两条候选打到同一个目的地等于重复探测。
            if !destinations.insert(candidate.destination.clone()) {
                continue;
            }
            eligible.push(candidate);
        }
        // 排序必须稳定：同分按候选 ID 字典序，同一 RegionHint 下响应可复现。
        eligible.sort_by(|left, right| {
            left.rank
                .order(&right.rank, &left.candidate.id, &right.candidate.id)
        });
        let candidates: Vec<_> = eligible
            .into_iter()
            .map(|eligible| eligible.candidate)
            .take(MAX_PUBLISHED_CANDIDATES)
            .collect();
        let expires_at_ms = candidates
            .iter()
            .map(|c| c.expires_at_ms)
            .min()
            .ok_or(Unavailable)?;
        let download = match download {
            DownloadPlan::Direct { url } => DownloadSource::direct(url.clone(), &domains)?,
            DownloadPlan::Node => DownloadSource::node(),
        };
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

    /// 判断一个目录成员能否成为候选，并算出它的排序键。
    ///
    /// 这里集中全部按节点的准入条件：适配器白名单、端点形状、微信双栏、节点模式下的
    /// 候选级下载地址、端点事实与健康证据。返回 `None` 只表示该节点这一轮不可下发，
    /// 不影响其它节点。
    fn eligible_candidate(
        &self,
        node: &Node,
        projection: &Projection<'_>,
        supported: &impl Fn(&str) -> bool,
    ) -> Option<Eligible> {
        if !supported(&node.adapter_id) {
            return None;
        }
        let (socket, https) = node.endpoints.validated()?;
        if !projection.domains.sockets.contains(&socket.host)
            || https
                .iter()
                .any(|endpoint| !projection.domains.allows_request(endpoint))
        {
            return None;
        }
        // 节点模式的下载地址跟着候选走，因此也要逐条按 requestdomain 核对：
        // 下发一个客户端取不到的地址等于让这一轮白跑。
        let download_url = match projection.download {
            DownloadPlan::Direct { .. } => None,
            DownloadPlan::Node => {
                let endpoint = Endpoint::parse(&node.endpoints.download_url, "https")?;
                if !projection.domains.allows_request(&endpoint) {
                    return None;
                }
                Some(node.endpoints.download_url.clone())
            }
        };
        let (candidate, tier, completed_at_ms, health_deadline) = self.qualify(
            node,
            projection.evidence,
            &socket,
            projection.now_ms,
            projection.common_deadline,
        )?;
        let rank = region_rank::rank(
            self.region.as_ref(),
            &region_rank::Ranked {
                province: candidate.province.as_deref(),
                city: candidate.city.as_deref(),
                operator: candidate.operator.as_deref(),
                position: region_rank::Position::new(node.lat, node.lon),
                tier,
                age_ms: projection.now_ms.saturating_sub(completed_at_ms),
                window_ms: health_deadline.saturating_sub(completed_at_ms),
            },
        );
        Some(Eligible {
            rank,
            destination: socket.url,
            candidate: Candidate {
                download_url,
                ..candidate
            },
        })
    }

    /// 返回候选本身，以及排序需要的健康档位、完成时刻与证据截止。
    #[allow(
        clippy::type_complexity,
        reason = "四元组就是排序需要的全部信息，拆成结构体会多一层无意义映射"
    )]
    fn qualify(
        &self,
        node: &Node,
        domains: &DomainEvidence,
        socket: &Endpoint,
        now_ms: u64,
        common_deadline: u64,
    ) -> Option<(Candidate, HealthTier, u64, u64)> {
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
            .valid_for(&binding, budget, now_ms, expires_at_ms)
            .then(|| {
                (
                    Candidate {
                        id: node.id.clone(),
                        label: node.label.clone(),
                        operator: node.operator.clone(),
                        province: node.province.clone(),
                        city: node.city.clone(),
                        adapter_id: node.adapter_id.clone(),
                        expires_at_ms,
                        socket_url: node.endpoints.socket_url.clone(),
                        download_url: None,
                        upload_url: node.endpoints.upload_url.clone(),
                        control: node.endpoints.control.clone(),
                        budget,
                    },
                    health.tier(),
                    health.completed_at_ms,
                    expires_at_ms,
                )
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

// 同目录模块也在这里声明：集成测试把本文件作为顶层模块包含，`super::` 指向它自己的
// 模块根，只有声明在文件内的子模块在两种装配下都能解析到。
#[path = "region_rank.rs"]
pub(crate) mod region_rank;

#[cfg(test)]
#[path = "publication_gate_tests.rs"]
pub(crate) mod tests;
