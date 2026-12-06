use std::collections::HashSet;

use sea_orm::{
    AccessMode, ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr,
    IsolationLevel, QueryResult, Statement, TransactionTrait, Value,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{DomainEvidence, Domains, MAX_SAFE_INTEGER, active_deadline, display_text, token};
use crate::platform::applications::Binding;

const CATALOG: &str = "catalog";
pub(crate) const DOMAINS: &str = "domains";
const HEAD: &str = "SELECT b.*, h.payload FROM precision_speed_fact_heads h
    JOIN precision_speed_fact_batches b USING (app_id, stream, generation)
    WHERE h.app_id = $1";

pub(crate) struct Authority<'a> {
    // 只由组合层传入已信任的绑定和来源标识，不能从采集报文推导。
    pub binding: &'a Binding,
    pub catalog_source: &'a str,
    pub domain_source: &'a str,
}

impl Authority<'_> {
    fn source(&self, stream: &str) -> &str {
        if stream == CATALOG {
            self.catalog_source
        } else {
            self.domain_source
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Member {
    pub id: String,
    pub label: String,
    pub operator: Option<String>,
    pub province: Option<String>,
    pub city: Option<String>,
    /// 节点自报坐标，只用于读侧距离打分。缺坐标不阻止准入：距离只是加分项，
    /// 把缺失当 0 km 会让最远的节点凭空拿到满分。
    #[serde(default)]
    pub lat: Option<f64>,
    #[serde(default)]
    pub lon: Option<f64>,
    pub adapter_id: String,
    pub socket_url: String,
    pub download_url: String,
    pub upload_url: String,
    pub control: ControlFact,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum ControlFact {
    HttpsRequest { url: String },
    Socket,
}

impl ControlFact {
    pub(crate) fn into_control(self) -> super::Control {
        match self {
            Self::HttpsRequest { url } => super::Control::HttpsRequest { url },
            Self::Socket => super::Control::Socket,
        }
    }
}

impl Member {
    pub(crate) fn endpoints(&self) -> super::Endpoints {
        super::Endpoints {
            socket_url: self.socket_url.clone(),
            download_url: self.download_url.clone(),
            upload_url: self.upload_url.clone(),
            control: match &self.control {
                ControlFact::HttpsRequest { url } => {
                    super::Control::HttpsRequest { url: url.clone() }
                }
                ControlFact::Socket => super::Control::Socket,
            },
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DomainColumns {
    pub requestdomain: Vec<String>,
    pub wsrequestdomain: Vec<String>,
}

impl DomainColumns {
    fn evidence(&self, app_id: &str, revision: String, expires_at_ms: u64) -> DomainEvidence {
        DomainEvidence {
            app_id: app_id.to_owned(),
            revision,
            expires_at_ms,
            requestdomain: self.requestdomain.clone(),
            wsrequestdomain: self.wsrequestdomain.clone(),
        }
    }
}

// 只有适配层确认批次完整且来自权威来源后才可构造；结构校验不能证明授权。
pub(crate) enum ConfirmedInput<'a> {
    Catalog(&'a [Member]),
    Domains(&'a DomainColumns),
    RevokeCatalog,
    RevokeDomains,
}

impl ConfirmedInput<'_> {
    /// 这份内容对应的发布修订号，口径与 `RecordedBatch::revision` 相同。
    ///
    /// 调用方据此判断「本轮读到的内容与已发布的是否同一身份」，而不必自己编码：
    /// 编码与修订号必须只在一个地方定义，否则两处字段顺序或字段集一漂就不一致。
    /// 输入不合法时返回错误，与发布路径的拒绝一致。
    pub(crate) fn revision(&self) -> Result<String, StoreError> {
        let (_, payload) = self.encode()?;
        Ok(revision_hex(fingerprint(&payload)?))
    }

    fn encode(&self) -> Result<(&'static str, Option<serde_json::Value>), StoreError> {
        let (stream, payload) = match self {
            Self::Catalog(members) => {
                let mut ids = HashSet::new();
                for member in *members {
                    if !ids.insert(&member.id)
                        || !token(&member.id)
                        || !token(&member.adapter_id)
                        || !display_text(&member.label)
                        || [&member.operator, &member.province, &member.city]
                            .into_iter()
                            .flatten()
                            .any(|text| !display_text(text))
                        || member.endpoints().validated().is_none()
                    {
                        return Err(StoreError::InvalidInput);
                    }
                }
                (CATALOG, serde_json::to_value(members)?)
            }
            Self::Domains(columns) => {
                if Domains::parse(&columns.evidence("", String::new(), 0)).is_none() {
                    return Err(StoreError::InvalidInput);
                }
                (DOMAINS, serde_json::to_value(columns)?)
            }
            Self::RevokeCatalog => return Ok((CATALOG, None)),
            Self::RevokeDomains => return Ok((DOMAINS, None)),
        };
        Ok((stream, Some(payload)))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Batch {
    pub generation: i64,
    pub batch_id: String,
    pub observed_at_ms: u64,
    pub expires_at_ms: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RecordedBatch {
    pub batch: Batch,
    pub recorded_at_ms: u64,
    pub fingerprint: [u8; 32],
}

impl RecordedBatch {
    /// 发布修订号。它只由内容指纹决定，**不包含批次代次**。
    ///
    /// 修订号是健康证据来源的追溯标识（`MeasurementBinding` 的 `catalog_revision` /
    /// `domain_revision`）：同一份内容换一个批次代次重发时必须仍算同一身份，否则
    /// 每轮续期都会把刚测完的健康证据整体作废，候选在每个周期固定空窗一段。
    /// 准入不比较修订号，只看测量目标（见 `MeasurementBinding::same_target`）：
    /// 内容真的变化时也只有端点变了的节点要重测。
    /// 批次代次继续管推进顺序与回退判定（见 `stage()`），两条职责分开。
    pub(crate) fn revision(&self) -> String {
        revision_hex(self.fingerprint)
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Publication {
    Applied,
    Replay,
    Superseded,
    Conflict,
}

/// 目录事实读写的失败。
///
/// 只有「存储内容与代码不一致」这一类携带上下文（`Inconsistent`）：它意味着库里有一行
/// 无法按当前结构解释，必须有人去看是哪一步、哪张表，因此标签是该类错误唯一的定位线索。
/// 其余变体的起因在错误本身或调用方入参里，加标签只会把同一件事说两遍。
///
/// `Inconsistent` 的标签是稳定键：英文 snake_case、不带变量插值，写进日志后可按它
/// 聚合告警；要定位到具体行时看同一轮的行级 `precision_speed_evidence_row_unreadable`
/// （那里才有 `member_key`）或直接按键名查表。
#[derive(Debug, thiserror::Error)]
pub(crate) enum StoreError {
    #[error("目录事实输入无效")]
    InvalidInput,
    #[error("目录事实存储不一致：{0}")]
    Inconsistent(&'static str),
    #[error("目录事实写入时钟不可确认")]
    ClockUnavailable,
    #[error("目录事实提交未确认")]
    CommitUnknown(#[source] DbErr),
    #[error("目录事实数据库操作失败")]
    Database(#[from] DbErr),
    #[error("目录事实编码失败")]
    Encoding(#[from] serde_json::Error),
}

impl StoreError {
    /// 稳定分类，供日志与告警聚合。
    ///
    /// 分类不随文案或字段名漂移，也不含变量：`reason()` 才是排查用的那一串。
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::InvalidInput => "invalid_input",
            Self::Inconsistent(_) => "inconsistent",
            Self::ClockUnavailable => "clock_unavailable",
            Self::CommitUnknown(_) => "commit_unknown",
            Self::Database(_) => "database",
            Self::Encoding(_) => "encoding",
        }
    }

    /// 排查用的原因：分类之外还要带上变体自带的定位信息与底层错误。
    ///
    /// 底层错误必须进来：`Inconsistent` 的标签回答「哪一步」，而 `Database` /
    /// `CommitUnknown` / `Encoding` 的起因只存在于源错误里——只记 `database` 就等于
    /// 把「连接池耗尽」「cached plan 失效」「语句超时」混成一条。
    ///
    /// `Inconsistent` 只拼标签，不再重复中文文案：标签本身就是排查要的那句。
    pub(crate) fn reason(&self) -> String {
        match self {
            Self::Inconsistent(site) => format!("{}: {site}", self.kind()),
            other => match std::error::Error::source(other) {
                Some(source) => format!("{}: {other}: {source}", other.kind()),
                None => format!("{}: {other}", other.kind()),
            },
        }
    }
}

struct Stored {
    meta: RecordedBatch,
    authority: String,
    wechat_app_id: String,
}

impl Stored {
    fn decode(row: &QueryResult) -> Result<Self, StoreError> {
        Ok(Self {
            meta: RecordedBatch {
                batch: Batch {
                    generation: row.try_get("", "generation")?,
                    batch_id: row.try_get("", "batch_id")?,
                    observed_at_ms: unsigned(row.try_get("", "observed_at_ms")?)?,
                    expires_at_ms: row
                        .try_get::<Option<i64>>("", "expires_at_ms")?
                        .map(unsigned)
                        .transpose()?,
                },
                recorded_at_ms: unsigned(row.try_get("", "recorded_at_ms")?)?,
                fingerprint: row
                    .try_get::<Vec<u8>>("", "fingerprint")?
                    .try_into()
                    .map_err(|_| StoreError::Inconsistent("fact_batch_fingerprint_length"))?,
            },
            authority: row.try_get("", "authority")?,
            wechat_app_id: row.try_get("", "wechat_app_id")?,
        })
    }

    fn matches(&self, authority: &Authority<'_>, stream: &str) -> bool {
        self.authority == authority.source(stream)
            && self.wechat_app_id == authority.binding.wechat_app_id()
    }
}

fn unsigned(value: i64) -> Result<u64, StoreError> {
    value
        .try_into()
        .map_err(|_| StoreError::Inconsistent("fact_row_negative_timestamp"))
}

fn signed(value: u64) -> Result<i64, StoreError> {
    value.try_into().map_err(|_| StoreError::InvalidInput)
}

fn sql(text: &str, values: impl IntoIterator<Item = Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, text, values)
}

fn fingerprint(payload: &Option<serde_json::Value>) -> Result<[u8; 32], StoreError> {
    Ok(Sha256::digest(serde_json::to_vec(payload)?).into())
}

/// 指纹转修订号的唯一实现：十六进制小写，与 `RecordedBatch::revision` 同构。
fn revision_hex(fingerprint: [u8; 32]) -> String {
    use std::fmt::Write as _;
    let mut revision = String::with_capacity(64);
    for byte in fingerprint {
        let _ = write!(revision, "{byte:02x}");
    }
    revision
}

#[derive(Clone, Copy)]
pub(crate) enum Stream {
    Catalog,
    Domains,
}

impl Stream {
    fn name(self) -> &'static str {
        match self {
            Self::Catalog => CATALOG,
            Self::Domains => DOMAINS,
        }
    }
}

// 采集前记录所见世代。未确认提交时只重放原批，不能改用读回的世代重试旧内容。
pub(crate) async fn observed_generation(
    db: &DatabaseConnection,
    authority: &Authority<'_>,
    stream: Stream,
) -> Result<Option<i64>, StoreError> {
    let stream = stream.name();
    let row = db
        .query_one_raw(sql(
            &format!("{HEAD} AND h.stream = $2"),
            [authority.binding.id().as_uuid().into(), stream.into()],
        ))
        .await?;
    row.map(|row| {
        let stored = Stored::decode(&row)?;
        if !stored.matches(authority, stream) {
            return Err(StoreError::Inconsistent("head_authority_mismatch"));
        }
        Ok(stored.meta.batch.generation)
    })
    .transpose()
}

/// 只读当前目录代次，要求目录流已有实际载荷且仍在有效期内。
///
/// 目录被撤销（`payload` 为空）或已过期时返回 `None`：没有可对账的成员，
/// 双栏写入没有缺失事件可重建。调用方据此在建立外部请求之前放弃本轮。
pub(crate) async fn current_catalog(
    db: &DatabaseConnection,
    authority: &Authority<'_>,
    now_ms: u64,
) -> Result<Option<i64>, StoreError> {
    let row = db
        .query_one_raw(sql(
            &format!("{HEAD} AND h.stream = $2"),
            [authority.binding.id().as_uuid().into(), CATALOG.into()],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let stored = Stored::decode(&row)?;
    if !stored.matches(authority, CATALOG)
        || stored.meta.recorded_at_ms > now_ms
        || stored
            .meta
            .batch
            .expires_at_ms
            .is_none_or(|deadline| active_deadline(now_ms, [deadline]).is_none())
    {
        return Ok(None);
    }
    let payload: Option<serde_json::Value> = row.try_get("", "payload")?;
    Ok(payload.map(|_| stored.meta.batch.generation))
}

/// 单条发布流的当前可用状态。只回答「有没有、新不新鲜」。
///
/// 它供作业层的兜底检查与候选的 503 诊断复用，不参与能否下发的判定：
/// 准入仍由读侧在同一读视图里按端点事实、健康与计量证据决定。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StreamState {
    /// 没有该流的当前批次，或该流已被撤销（载荷为空）。
    Missing,
    /// 有批次但已过有效期。
    Expired,
    /// 有批次且仍在有效期内。
    Fresh,
}

pub(crate) struct StreamSnapshot {
    pub(crate) state: StreamState,
    /// 该批次自己的截止时间；缺失或已撤销时为 `None`。
    pub(crate) deadline_ms: Option<u64>,
    /// 该批内容对应的修订号；没有当前批次时为 `None`。已过期但仍在的批次也给出，
    /// 写口据此把「同内容续期」与「内容变化」分开报。
    pub(crate) revision: Option<String>,
    /// 当前批次代次；没有当前批次时为 `None`。推进写入时作为期望代次。
    pub(crate) generation: Option<i64>,
}

/// 只读一条流的状态与截止，不展开载荷、不要求另一条流也新鲜。
pub(crate) async fn stream_snapshot(
    db: &DatabaseConnection,
    authority: &Authority<'_>,
    stream: Stream,
    now_ms: u64,
) -> Result<StreamSnapshot, StoreError> {
    let stream = stream.name();
    let row = db
        .query_one_raw(sql(
            &format!("{HEAD} AND h.stream = $2"),
            [authority.binding.id().as_uuid().into(), stream.into()],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(StreamSnapshot {
            state: StreamState::Missing,
            deadline_ms: None,
            revision: None,
            generation: None,
        });
    };
    let stored = Stored::decode(&row)?;
    if !stored.matches(authority, stream) {
        return Err(StoreError::Inconsistent("head_authority_mismatch"));
    }
    let payload: Option<serde_json::Value> = row.try_get("", "payload")?;
    let deadline = stored.meta.batch.expires_at_ms;
    // 未来时钟的批次同样视为不可用：与 `current_catalog` / `read_current` 同口径。
    let state = match (payload, deadline) {
        (Some(_), Some(end))
            if stored.meta.recorded_at_ms <= now_ms && active_deadline(now_ms, [end]).is_some() =>
        {
            StreamState::Fresh
        }
        (Some(_), Some(_)) => StreamState::Expired,
        _ => StreamState::Missing,
    };
    Ok(StreamSnapshot {
        state,
        deadline_ms: deadline,
        revision: Some(stored.meta.revision()),
        generation: Some(stored.meta.batch.generation),
    })
}

/// 只读当前目录批次的修订号，不要求双栏也已发布。
///
/// 端点技术事实属于目录成员，采集桥接要在微信双栏写入前就能登记它们；
/// 因此这里只校验目录流的权威来源与绑定，不把双栏缺失当作不一致。
pub(crate) async fn catalog_revision(
    db: &DatabaseConnection,
    authority: &Authority<'_>,
) -> Result<Option<String>, StoreError> {
    let row = db
        .query_one_raw(sql(
            &format!("{HEAD} AND h.stream = $2"),
            [authority.binding.id().as_uuid().into(), CATALOG.into()],
        ))
        .await?;
    row.map(|row| {
        let stored = Stored::decode(&row)?;
        if !stored.matches(authority, CATALOG) {
            return Err(StoreError::Inconsistent("head_authority_mismatch"));
        }
        Ok(stored.meta.revision())
    })
    .transpose()
}

/// 只读当前目录代的代次、修订号与成员，供幂等桥接补齐端点事实。
///
/// 代次、修订号与成员必须取自同一行：两次读之间目录可能推进，分开读取会把
/// 新成员绑定到旧代。目录被撤销（载荷为空）时返回 `None`，调用方没有可登记
/// 的成员。
pub(crate) async fn current_catalog_snapshot(
    db: &DatabaseConnection,
    authority: &Authority<'_>,
) -> Result<Option<(i64, String, Vec<Member>)>, StoreError> {
    let row = db
        .query_one_raw(sql(
            &format!("{HEAD} AND h.stream = $2"),
            [authority.binding.id().as_uuid().into(), CATALOG.into()],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let stored = Stored::decode(&row)?;
    if !stored.matches(authority, CATALOG) {
        return Err(StoreError::Inconsistent("head_authority_mismatch"));
    }
    let payload: Option<serde_json::Value> = row.try_get("", "payload")?;
    let Some(payload) = payload else {
        return Ok(None);
    };
    let digest: [u8; 32] = Sha256::digest(serde_json::to_vec(&payload)?).into();
    if digest != stored.meta.fingerprint {
        return Err(StoreError::Inconsistent(
            "head_payload_fingerprint_mismatch",
        ));
    }
    Ok(Some((
        stored.meta.batch.generation,
        stored.meta.revision(),
        serde_json::from_value(payload)?,
    )))
}

struct WriteClock<F> {
    source: F,
    last: u64,
}

impl<F: Fn() -> Result<u64, StoreError>> WriteClock<F> {
    fn new(source: F) -> Self {
        Self { source, last: 0 }
    }

    fn now(&mut self) -> Result<u64, StoreError> {
        let now = (self.source)()?;
        if now > MAX_SAFE_INTEGER || now < self.last {
            return Err(StoreError::ClockUnavailable);
        }
        self.last = now;
        Ok(now)
    }
}

fn require_fresh(now: u64, deadline: Option<u64>) -> Result<(), StoreError> {
    if deadline.is_some_and(|end| active_deadline(now, [end]).is_none()) {
        return Err(StoreError::InvalidInput);
    }
    Ok(())
}

// 采集时间和截止属于成功证据，重放不改写；确认未知时，Replay 不表示该批仍是当前代。
// 时钟须在每次调用时取可信毫秒，不能传入采集前的快照。
pub(crate) async fn publish(
    db: &DatabaseConnection,
    authority: &Authority<'_>,
    expected_generation: Option<i64>,
    batch: &Batch,
    input: ConfirmedInput<'_>,
    now: impl Fn() -> Result<u64, StoreError>,
) -> Result<Publication, StoreError> {
    let (stream, payload) = validated_input(authority, batch, input)?;
    let mut clock = WriteClock::new(now);
    let txn = db
        .begin_with_config(Some(IsolationLevel::ReadCommitted), None)
        .await?;
    let outcome = stage(
        &txn,
        authority,
        stream,
        expected_generation,
        batch,
        payload,
        &mut clock,
    )
    .await
    .and_then(|outcome| {
        if outcome == Publication::Applied {
            require_fresh(clock.now()?, batch.expires_at_ms)?;
        }
        Ok(outcome)
    });
    finish(txn, outcome).await
}

fn validated_input(
    authority: &Authority<'_>,
    batch: &Batch,
    input: ConfirmedInput<'_>,
) -> Result<(&'static str, Option<serde_json::Value>), StoreError> {
    let (stream, payload) = input.encode()?;
    if batch.generation <= 0
        || !token(&batch.batch_id)
        || authority.source(stream).is_empty()
        || batch.observed_at_ms > MAX_SAFE_INTEGER
        || payload.is_some() != batch.expires_at_ms.is_some()
        || batch
            .expires_at_ms
            .is_some_and(|t| t > MAX_SAFE_INTEGER || t <= batch.observed_at_ms)
    {
        return Err(StoreError::InvalidInput);
    }
    Ok((stream, payload))
}

async fn finish(
    txn: DatabaseTransaction,
    outcome: Result<Publication, StoreError>,
) -> Result<Publication, StoreError> {
    if matches!(outcome, Ok(Publication::Applied)) {
        txn.commit().await.map_err(StoreError::CommitUnknown)?;
    } else {
        txn.rollback().await?;
    }
    outcome
}

async fn stage(
    txn: &DatabaseTransaction,
    authority: &Authority<'_>,
    stream: &str,
    expected_generation: Option<i64>,
    batch: &Batch,
    payload: Option<serde_json::Value>,
    clock: &mut WriteClock<impl Fn() -> Result<u64, StoreError>>,
) -> Result<Publication, StoreError> {
    let digest = fingerprint(&payload)?;
    let app = authority.binding.id().as_uuid();
    let scope = [app.into(), stream.into()];
    txn.execute_raw(sql(
        "INSERT INTO precision_speed_fact_heads (app_id, stream) VALUES ($1, $2)
         ON CONFLICT (app_id, stream) DO NOTHING",
        scope.clone(),
    ))
    .await?;
    // 串行化同一应用同一栏的推进；读者不加锁，只看已提交版本。
    // 上一句刚给这对 `(app_id, stream)` 插入占位行，这里仍读不到就说明头表被外部
    // 改过（或者插入与锁行的语句对不上了）：只有人工能解决。
    let head = txn.query_one_raw(sql(
        "SELECT generation FROM precision_speed_fact_heads WHERE app_id = $1 AND stream = $2 FOR UPDATE",
        scope.clone(),
    )).await?.ok_or(StoreError::Inconsistent("head_row_missing"))?;
    let current: Option<i64> = head.try_get("", "generation")?;
    let identities = txn
        .query_all_raw(sql(
            "SELECT * FROM precision_speed_fact_batches WHERE app_id = $1 AND stream = $2
         AND (generation = $3 OR batch_id = $4)",
            [
                app.into(),
                stream.into(),
                batch.generation.into(),
                batch.batch_id.clone().into(),
            ],
        ))
        .await?;
    if let [row] = identities.as_slice() {
        let stored = Stored::decode(row)?;
        if stored.matches(authority, stream)
            && stored.meta.batch == *batch
            && stored.meta.fingerprint == digest
        {
            return Ok(Publication::Replay);
        }
    }
    if current.is_some_and(|g| g > batch.generation) {
        return Ok(Publication::Superseded);
    }
    if !identities.is_empty() || current == Some(batch.generation) {
        return Ok(Publication::Conflict);
    }
    if current != expected_generation {
        return Ok(Publication::Superseded);
    }
    let previous = if let Some(generation) = current {
        let row = txn.query_one_raw(sql(
            "SELECT * FROM precision_speed_fact_batches WHERE app_id = $1 AND stream = $2 AND generation = $3",
            [app.into(), stream.into(), generation.into()],
        // 头表指向的代次在批次表里没有对应行：两份存储已经对不上，需要人工重放或清理。
        )).await?.ok_or(StoreError::Inconsistent("previous_batch_row_missing"))?;
        Some(Stored::decode(&row)?)
    } else {
        None
    };
    let now_ms = clock.now()?;
    if batch.observed_at_ms > now_ms {
        return Err(StoreError::InvalidInput);
    }
    require_fresh(now_ms, batch.expires_at_ms)?;
    if let Some(stored) = previous
        && (!stored.matches(authority, stream)
            || now_ms < stored.meta.recorded_at_ms
            || batch.observed_at_ms < stored.meta.batch.observed_at_ms
            || (payload.is_some() && batch.observed_at_ms == stored.meta.batch.observed_at_ms))
    {
        return Ok(Publication::Conflict);
    }
    txn.execute_raw(sql(
        "INSERT INTO precision_speed_fact_batches
         (app_id, stream, authority, wechat_app_id, generation, batch_id, fingerprint,
          observed_at_ms, recorded_at_ms, expires_at_ms) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
        [
            app.into(),
            stream.into(),
            authority.source(stream).into(),
            authority.binding.wechat_app_id().into(),
            batch.generation.into(),
            batch.batch_id.clone().into(),
            digest.to_vec().into(),
            signed(batch.observed_at_ms)?.into(),
            signed(now_ms)?.into(),
            batch.expires_at_ms.map(signed).transpose()?.into(),
        ],
    ))
    .await?;
    txn.execute_raw(sql(
        "UPDATE precision_speed_fact_heads SET generation = $3, payload = $4 WHERE app_id = $1 AND stream = $2",
        [app.into(), stream.into(), batch.generation.into(), payload.into()],
    )).await?;
    Ok(Publication::Applied)
}

#[allow(dead_code, reason = "缺失事实端口在应用组合接线前仅由专属集成测试调用")]
#[path = "domain_missing.rs"]
pub(crate) mod domain_missing;

#[cfg(test)]
#[path = "publication_facts_tests.rs"]
pub(crate) mod tests;

pub(crate) struct CurrentFacts {
    pub catalog: RecordedBatch,
    pub members: Vec<Member>,
    pub domains: RecordedBatch,
    pub domain_evidence: DomainEvidence,
}

// 后续端点事实、撤销和健康读必须使用回调的同一事务；只能用当前代、指纹和端点代次组装。
// 回调不应外呼、另起事务或缓存结果；事实和撤销以该事务的读视图为准。
pub(crate) async fn with_current<T>(
    db: &DatabaseConnection,
    authority: &Authority<'_>,
    now_ms: u64,
    assemble: impl AsyncFnOnce(&DatabaseTransaction, CurrentFacts) -> Result<T, StoreError>,
) -> Result<Option<T>, StoreError> {
    let txn = db
        .begin_with_config(
            Some(IsolationLevel::RepeatableRead),
            Some(AccessMode::ReadOnly),
        )
        .await?;
    let result = match read_current(&txn, authority, now_ms).await? {
        Some(facts) => Some(assemble(&txn, facts).await?),
        None => None,
    };
    txn.commit().await?;
    Ok(result)
}

async fn read_current(
    txn: &DatabaseTransaction,
    authority: &Authority<'_>,
    now_ms: u64,
) -> Result<Option<CurrentFacts>, StoreError> {
    let mut catalog = None;
    let mut domains = None;
    for row in txn
        .query_all_raw(sql(HEAD, [authority.binding.id().as_uuid().into()]))
        .await?
    {
        let stream: String = row.try_get("", "stream")?;
        let stored = Stored::decode(&row)?;
        let Some(deadline) = stored.meta.batch.expires_at_ms else {
            return Ok(None);
        };
        if !stored.matches(authority, &stream)
            || stored.meta.recorded_at_ms > now_ms
            || active_deadline(now_ms, [deadline]).is_none()
        {
            return Ok(None);
        }
        let payload: Option<serde_json::Value> = row.try_get("", "payload")?;
        if fingerprint(&payload)? != stored.meta.fingerprint {
            return Err(StoreError::Inconsistent(
                "head_payload_fingerprint_mismatch",
            ));
        }
        let payload = payload.ok_or(StoreError::Inconsistent("head_payload_missing"))?;
        match stream.as_str() {
            CATALOG => catalog = Some((stored.meta, serde_json::from_value(payload)?)),
            DOMAINS => {
                let columns: DomainColumns = serde_json::from_value(payload)?;
                let evidence = columns.evidence(
                    authority.binding.wechat_app_id(),
                    stored.meta.revision(),
                    deadline,
                );
                domains = Some((stored.meta, evidence));
            }
            _ => return Err(StoreError::Inconsistent("unknown_fact_stream")),
        }
    }
    Ok(catalog.zip(domains).map(
        |((catalog, members), (domains, domain_evidence))| CurrentFacts {
            catalog,
            members,
            domains,
            domain_evidence,
        },
    ))
}
