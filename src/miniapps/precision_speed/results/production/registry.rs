//! 成绩用途登记的生产查询。
//!
//! 只读登记表和私存行；HTTP 语义留在控制器。登记缺失、用途未批准或政策不完整时
//! 返回 `None`，调用方按不可用处理；这里绝不为缺失的批准数据补默认值。

use sea_orm::{
    ConnectionTrait, DbBackend, FromQueryResult, QueryResult, Statement, Value, prelude::Uuid,
};

use super::super::{private_store::StoreError, scope::Revision, summary::MAX_SAFE};
use crate::platform::applications::AppId;

/// 三个独立用途；每个都必须单独获得批准，不能靠同一开关一起放行。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    Reporting,
    Leaderboard,
    Comparison,
}

impl Purpose {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Reporting => "reporting",
            Self::Leaderboard => "leaderboard",
            Self::Comparison => "comparison",
        }
    }
}

fn statement(text: &str, values: impl IntoIterator<Item = Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, text, values)
}

fn ms(value: i64) -> Result<u64, StoreError> {
    u64::try_from(value)
        .ok()
        .filter(|value| *value <= MAX_SAFE)
        .ok_or(StoreError::Invariant)
}

fn token(value: &str) -> Result<Revision, StoreError> {
    Revision::parse(value).ok_or(StoreError::Invariant)
}

fn decode<T: FromQueryResult>(row: QueryResult) -> Result<T, StoreError> {
    Ok(T::from_query_result(&row, "")?)
}

/// 已批准告知与独立用途政策。
pub(crate) struct ApprovedPolicy {
    pub(crate) notice: super::super::consent::ApprovedNotice,
    pub(crate) retention_ms: u64,
    pub(crate) max_future_skew_ms: u64,
    pub(crate) max_submit_age_ms: u64,
    pub(crate) ends_at_ms: u64,
    /// 公开版本签名键；按部署/应用/用途派生，避免跨域复用。
    pub(crate) revision_key: [u8; 32],
    #[allow(dead_code, reason = "认领票证时限随后接入")]
    pub(crate) guest_ttl_ms: u64,
    #[allow(dead_code, reason = "认领票证时限随后接入")]
    pub(crate) claim_ticket_ttl_ms: u64,
    pub(crate) receipt_ttl_ms: u64,
}

#[derive(FromQueryResult)]
struct PolicyRow {
    revision: String,
    retention_ms: i64,
    ends_at_ms: i64,
    withdrawn_at_ms: Option<i64>,
    max_future_skew_ms: i64,
    max_submit_age_ms: i64,
    guest_ttl_ms: i64,
    claim_ticket_ttl_ms: i64,
    receipt_ttl_ms: i64,
}

/// 读取该部署/应用/用途的当前批准政策；缺任一事实或告知已撤回都返回 `None`。
pub(crate) async fn approved_policy(
    db: &impl ConnectionTrait,
    deployment: Uuid,
    app: AppId,
    purpose: Purpose,
) -> Result<Option<ApprovedPolicy>, StoreError> {
    let row = db
        .query_one_raw(statement(
            "SELECT n.revision, n.retention_ms, n.ends_at_ms, n.withdrawn_at_ms,
                p.max_future_skew_ms, p.max_submit_age_ms, p.guest_ttl_ms,
                p.claim_ticket_ttl_ms, p.receipt_ttl_ms
             FROM precision_speed_result_purposes u
             JOIN precision_speed_result_notices n
               ON (n.deployment_id, n.app_id, n.revision) = (u.deployment_id, u.app_id, u.notice_revision)
             JOIN precision_speed_result_policies p
               ON (p.deployment_id, p.app_id, p.purpose) = (u.deployment_id, u.app_id, u.purpose)
             WHERE u.deployment_id=$1 AND u.app_id=$2 AND u.purpose=$3 AND u.state='approved'",
            [deployment.into(), app.as_uuid().into(), purpose.as_str().into()],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let row: PolicyRow = decode(row)?;
    if row.withdrawn_at_ms.is_some() {
        return Ok(None);
    }
    Ok(Some(ApprovedPolicy {
        notice: super::super::consent::ApprovedNotice {
            deployment,
            app,
            revision: token(&row.revision)?,
            ends_at_ms: ms(row.ends_at_ms)?,
        },
        retention_ms: ms(row.retention_ms)?,
        max_future_skew_ms: ms(row.max_future_skew_ms)?,
        max_submit_age_ms: ms(row.max_submit_age_ms)?,
        ends_at_ms: ms(row.ends_at_ms)?,
        revision_key: revision_key(deployment, app, purpose),
        guest_ttl_ms: ms(row.guest_ttl_ms)?,
        claim_ticket_ttl_ms: ms(row.claim_ticket_ttl_ms)?,
        receipt_ttl_ms: ms(row.receipt_ttl_ms)?,
    }))
}

/// 公开并发令牌的签名键：按部署/应用/用途派生，避免跨域复用。
fn revision_key(deployment: Uuid, app: AppId, purpose: Purpose) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"precision-speed/result-publication/v1\0");
    hash.update(deployment.as_bytes());
    hash.update(app.as_uuid().as_bytes());
    hash.update(purpose.as_str().as_bytes());
    hash.finalize().into()
}

/// 三项用途同时就绪才允许新增写入；缺任一登记返回 `Unavailable`。
pub(crate) struct Admission {
    pub(crate) reporting: ApprovedPolicy,
    pub(crate) leaderboard: ApprovedPolicy,
    #[allow(dead_code, reason = "匿名比较接口随后消费")]
    pub(crate) comparison: ApprovedPolicy,
}

pub(crate) async fn admission(
    db: &impl ConnectionTrait,
    deployment: Uuid,
    app: AppId,
) -> Result<Admission, super::Failure> {
    let load = async |purpose| {
        approved_policy(db, deployment, app, purpose)
            .await
            .map_err(super::Failure::from)?
            .ok_or(super::Failure::Unavailable)
    };
    Ok(Admission {
        reporting: load(Purpose::Reporting).await?,
        leaderboard: load(Purpose::Leaderboard).await?,
        comparison: load(Purpose::Comparison).await?,
    })
}

/// 同用途下某节点/方法当前有效的登记行；同一键可能有多版历史，只取未退役的最新一版。
pub(crate) struct RegistrationRow {
    pub(crate) deployment: Uuid,
    pub(crate) app: AppId,
    pub(crate) node: String,
    pub(crate) method: String,
    pub(crate) revision: Revision,
    pub(crate) node_label: String,
    pub(crate) valid_from_ms: u64,
    pub(crate) ends_at_ms: u64,
    pub(crate) maxima: [u64; 3],
}

#[derive(FromQueryResult)]
struct RegistrationRecord {
    revision: String,
    node: String,
    method: String,
    node_label: String,
    valid_from_ms: i64,
    ends_at_ms: i64,
    max_download_bps: i64,
    max_upload_bps: i64,
    max_latency_ms: i64,
}

async fn registration(
    db: &impl ConnectionTrait,
    deployment: Uuid,
    app: AppId,
    purpose: Purpose,
    node: Option<&str>,
    method: Option<&str>,
    now_ms: u64,
) -> Result<Option<RegistrationRow>, StoreError> {
    let row = db
        .query_one_raw(statement(
            "SELECT revision, node, method, node_label, valid_from_ms, ends_at_ms,
                max_download_bps, max_upload_bps, max_latency_ms
             FROM precision_speed_result_registrations
             WHERE deployment_id=$1 AND app_id=$2 AND purpose=$3
               AND ($4::text IS NULL OR node=$4) AND ($5::text IS NULL OR method=$5)
               AND retired_at_ms IS NULL AND valid_from_ms <= $6 AND ends_at_ms > $6
             ORDER BY ends_at_ms DESC, valid_from_ms DESC, node, method LIMIT 1",
            [
                deployment.into(),
                app.as_uuid().into(),
                purpose.as_str().into(),
                node.map(str::to_owned).into(),
                method.map(str::to_owned).into(),
                i64::try_from(now_ms)
                    .map_err(|_| StoreError::Invariant)?
                    .into(),
            ],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let row: RegistrationRecord = decode(row)?;
    Ok(Some(RegistrationRow {
        deployment,
        app,
        node: row.node,
        method: row.method,
        revision: token(&row.revision)?,
        node_label: row.node_label,
        valid_from_ms: ms(row.valid_from_ms)?,
        ends_at_ms: ms(row.ends_at_ms)?,
        maxima: [
            ms(row.max_download_bps)?,
            ms(row.max_upload_bps)?,
            ms(row.max_latency_ms)?,
        ],
    }))
}

/// 上报用途的节点/方法登记，直接转成保存事务需要的注册事实。
pub(crate) async fn reporting_registration<'a>(
    db: &impl ConnectionTrait,
    deployment: Uuid,
    app: AppId,
    node: &'a str,
    method: &'a str,
    now_ms: u64,
    storage: &'a mut Option<RegistrationRow>,
) -> Result<Option<super::super::records::ReportingRegistration<'a>>, StoreError> {
    let Some(row) = registration(
        db,
        deployment,
        app,
        Purpose::Reporting,
        Some(node),
        Some(method),
        now_ms,
    )
    .await?
    else {
        return Ok(None);
    };
    *storage = Some(row);
    let row = storage.as_ref().ok_or(StoreError::Invariant)?;
    Ok(Some(super::super::records::ReportingRegistration {
        deployment: row.deployment,
        app: row.app,
        node: &row.node,
        method: &row.method,
        method_revision: &row.revision,
        valid_from_ms: row.valid_from_ms,
        ends_at_ms: row.ends_at_ms,
        max_readings: row.maxima,
    }))
}

/// 上榜用途的登记快照；没有有效登记时返回 `None`。
pub(crate) async fn leaderboard_registration(
    db: &impl ConnectionTrait,
    deployment: Uuid,
    app: AppId,
    now_ms: u64,
) -> Result<Option<RegistrationRow>, StoreError> {
    registration(
        db,
        deployment,
        app,
        Purpose::Leaderboard,
        None,
        None,
        now_ms,
    )
    .await
}

/// 本人列表游标是 (completedAtMs, resultId) 严格小于。
pub(crate) struct ListBoundary {
    pub(crate) completed_at_ms: u64,
    pub(crate) result_id: Uuid,
}

/// 本人行投影；`owner_id` 列由调用方回填，改列时与 `RoundRow` 两处同时改。
const OWN_COLUMNS: &str = "owner_id, result_id, private_revision, consent_generation, \
     consent_revision, summary_digest, summary, method_revision, comparison_key, saved_at_ms, \
     retained_until_ms, replay_until_ms, receipt_until_ms";

/// 读取本人页；按完成时间倒序，多取一条判断是否还有下一页。
pub(crate) async fn own_page(
    db: &impl ConnectionTrait,
    deployment: Uuid,
    app: AppId,
    owner: i64,
    boundary: Option<ListBoundary>,
    take: usize,
    now_ms: u64,
) -> Result<Vec<super::super::private_store::RoundRow>, StoreError> {
    let mut values: Vec<Value> = vec![deployment.into(), app.as_uuid().into(), owner.into()];
    // 参数序号不能留空：有游标时边界占 4、5，无游标时保留窗口占 4、5。
    let (filter, now_index, take_index) = match boundary {
        Some(boundary) => {
            values.push(
                i64::try_from(boundary.completed_at_ms)
                    .map_err(|_| StoreError::Invariant)?
                    .into(),
            );
            values.push(boundary.result_id.into());
            (
                " AND ((summary->>'completedAtMs')::bigint, result_id) < ($4, $5)".to_owned(),
                6,
                7,
            )
        }
        None => (String::new(), 4, 5),
    };
    let query = format!(
        "SELECT {OWN_COLUMNS} FROM precision_speed_private_rounds
         WHERE deployment_id=$1 AND app_id=$2 AND owner_id=$3 AND deleted_at_ms IS NULL
           AND summary IS NOT NULL AND retained_until_ms > ${now_index}{filter}
         ORDER BY (summary->>'completedAtMs')::bigint DESC, result_id DESC LIMIT ${take_index}"
    );
    values.push(
        i64::try_from(now_ms)
            .map_err(|_| StoreError::Invariant)?
            .into(),
    );
    values.push(
        i64::try_from(take)
            .map_err(|_| StoreError::Invariant)?
            .into(),
    );
    let rows = db.query_all_raw(statement(&query, values)).await?;
    rows.into_iter()
        .map(|row| {
            decode::<super::super::private_store::RoundRow>(row).map(|row| row.with_owner(owner))
        })
        .collect()
}

/// 读取单条本人行；不属于本人或已删除时返回 `None`。
pub(crate) async fn own_result(
    db: &impl ConnectionTrait,
    deployment: Uuid,
    app: AppId,
    owner: i64,
    result_id: Uuid,
) -> Result<Option<super::super::private_store::RoundRow>, StoreError> {
    let query = format!(
        "SELECT {OWN_COLUMNS} FROM precision_speed_private_rounds
         WHERE deployment_id=$1 AND app_id=$2 AND owner_id=$3 AND result_id=$4
           AND deleted_at_ms IS NULL"
    );
    let row = db
        .query_one_raw(statement(
            &query,
            [
                deployment.into(),
                app.as_uuid().into(),
                owner.into(),
                result_id.into(),
            ],
        ))
        .await?;
    row.map(|row| {
        decode::<super::super::private_store::RoundRow>(row).map(|row| row.with_owner(owner))
    })
    .transpose()
}

/// 当前公开槽；只用于本人详情与预览对照，不取代公开读快照。
#[derive(FromQueryResult)]
pub(crate) struct PublicationSlot {
    pub(crate) publication_id: Option<Uuid>,
    pub(crate) source_revision: Option<Uuid>,
    pub(crate) published_at_ms: Option<i64>,
}

impl PublicationSlot {
    /// 公开版本令牌的稳定表示；只在与当前公开槽同时可见时返回。
    pub(crate) fn revision(&self, publication_id: &Uuid) -> String {
        publication_id.to_string()
    }
}

pub(crate) async fn publication_slot(
    db: &impl ConnectionTrait,
    deployment: Uuid,
    app: AppId,
    result_id: Uuid,
) -> Result<Option<PublicationSlot>, StoreError> {
    let row = db
        .query_one_raw(statement(
            "SELECT publication_id, source_revision, published_at_ms
             FROM precision_speed_public_results
             WHERE deployment_id=$1 AND app_id=$2 AND result_id=$3",
            [deployment.into(), app.as_uuid().into(), result_id.into()],
        ))
        .await?;
    row.map(decode).transpose()
}

/// 私存行对应的原轮次 id；用于把保存回执键与列表项关联。
pub(crate) async fn round_id(
    db: &impl ConnectionTrait,
    deployment: Uuid,
    app: AppId,
    result_id: Uuid,
) -> Result<Option<Uuid>, StoreError> {
    let row = db
        .query_one_raw(statement(
            "SELECT round_id FROM precision_speed_private_rounds
             WHERE deployment_id=$1 AND app_id=$2 AND result_id=$3",
            [deployment.into(), app.as_uuid().into(), result_id.into()],
        ))
        .await?;
    row.map(|row| row.try_get("", "round_id").map_err(StoreError::from))
        .transpose()
}

/// 匿名公开读的权威实现：在调用方的事务快照里读时点、节点资格与比较口径。
///
/// 任何一项缺失都返回 `Unknown` 或 `Unavailable`，不能把缺行当成「已结束」。
pub(crate) struct ReadAuthority {
    db: sea_orm::DatabaseConnection,
    domain: super::super::private_store::public_read::Domain,
}

impl ReadAuthority {
    pub(crate) fn new(db: sea_orm::DatabaseConnection, deployment: Uuid, app: AppId) -> Self {
        Self {
            db,
            domain: super::super::private_store::public_read::Domain { deployment, app },
        }
    }

    pub(crate) fn domain(&self) -> super::super::private_store::public_read::Domain {
        self.domain
    }
}

impl super::super::private_store::public_read::ReadAuthority for ReadAuthority {
    async fn anchor(
        &self,
        tx: &sea_orm::DatabaseTransaction,
    ) -> Result<super::super::scope::TransactionTime, super::super::public_projection::ReadError>
    {
        let row = tx
            .query_one_raw(statement(
                "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS now",
                [],
            ))
            .await
            .map_err(|_| super::super::public_projection::ReadError::Unavailable)?
            .ok_or(super::super::public_projection::ReadError::Unavailable)?;
        let now: i64 = row
            .try_get("", "now")
            .map_err(|_| super::super::public_projection::ReadError::Unavailable)?;
        let now = u64::try_from(now)
            .map_err(|_| super::super::public_projection::ReadError::Unavailable)?;
        super::super::scope::TransactionTime::new(now, 0)
            .map_err(|_| super::super::public_projection::ReadError::Unavailable)
    }

    async fn qualification(
        &self,
        tx: &sea_orm::DatabaseTransaction,
        domain: super::super::private_store::public_read::Domain,
        _as_of: super::super::scope::TransactionTime,
        registrations: &[super::super::private_store::public_read::Qualification<'_>],
    ) -> Result<
        Vec<super::super::private_store::public_read::Eligibility>,
        super::super::public_projection::ReadError,
    > {
        use super::super::private_store::public_read::Eligibility;
        use super::super::public_projection::ReadError;
        if registrations.is_empty() {
            return Ok(Vec::new());
        }
        let payload = serde_json::to_value(
            registrations
                .iter()
                .map(|key| serde_json::json!([key.node, key.method, key.revision]))
                .collect::<Vec<_>>(),
        )
        .map_err(|_| ReadError::Unavailable)?;
        let rows = tx
            .query_all_raw(statement(
                "SELECT k.ord,
                    CASE WHEN r.state='approved' AND r.ends_at_ms > $5 THEN 1
                         WHEN r.state IS NOT NULL THEN 2 ELSE 0 END AS state
                 FROM jsonb_array_elements($4::jsonb) WITH ORDINALITY AS k(value, ord)
                 LEFT JOIN LATERAL (
                    SELECT u.state, g.ends_at_ms
                    FROM precision_speed_result_registrations g
                    JOIN precision_speed_result_purposes u
                      ON (u.deployment_id, u.app_id, u.purpose) = (g.deployment_id, g.app_id, g.purpose)
                    WHERE g.deployment_id=$1 AND g.app_id=$2 AND g.purpose='leaderboard'
                      AND g.node=(k.value->>0) AND g.method=(k.value->>1) AND g.revision=(k.value->>2)
                    LIMIT 1
                 ) r ON TRUE
                 ORDER BY k.ord",
                [
                    domain.deployment.into(),
                    domain.app.as_uuid().into(),
                    Purpose::Leaderboard.as_str().into(),
                    payload.into(),
                    (MAX_SAFE / 2).into(),
                ],
            ))
            .await
            .map_err(|_| ReadError::Unavailable)?;
        if rows.len() != registrations.len() {
            return Err(ReadError::Unavailable);
        }
        rows.iter()
            .map(|row| {
                Ok(
                    match row
                        .try_get::<i16>("", "state")
                        .map_err(|_| ReadError::Unavailable)?
                    {
                        1 => Eligibility::Current,
                        2 => Eligibility::Ended,
                        _ => Eligibility::Unknown,
                    },
                )
            })
            .collect()
    }

    async fn comparison(
        &self,
        tx: &sea_orm::DatabaseTransaction,
        domain: super::super::private_store::public_read::Domain,
        _as_of: super::super::scope::TransactionTime,
        (node, method): (&str, &str),
    ) -> Result<Option<[u64; 3]>, super::super::public_projection::ReadError> {
        use super::super::public_projection::ReadError;
        let row = tx
            .query_one_raw(statement(
                "SELECT state, ends_at_ms, max_download_bps, max_upload_bps, max_latency_ms
                 FROM (
                    SELECT u.state, g.ends_at_ms, g.max_download_bps, g.max_upload_bps, g.max_latency_ms
                    FROM precision_speed_result_registrations g
                    JOIN precision_speed_result_purposes u
                      ON (u.deployment_id, u.app_id, u.purpose) = (g.deployment_id, g.app_id, g.purpose)
                    WHERE g.deployment_id=$1 AND g.app_id=$2 AND g.purpose='comparison'
                      AND g.node=$3 AND g.method=$4 AND g.retired_at_ms IS NULL
                    ORDER BY g.valid_from_ms DESC LIMIT 1
                 ) current",
                [
                    domain.deployment.into(),
                    domain.app.as_uuid().into(),
                    node.into(),
                    method.into(),
                ],
            ))
            .await
            .map_err(|_| ReadError::Unavailable)?;
        // 缺口径登记说明当前环境未开放比较，按不可用处理，不能误报成「样本无效」。
        let Some(row) = row else {
            return Err(ReadError::Unavailable);
        };
        let state: String = row
            .try_get("", "state")
            .map_err(|_| ReadError::Unavailable)?;
        if state != "approved" {
            return Err(ReadError::Unavailable);
        }
        let end: i64 = row
            .try_get("", "ends_at_ms")
            .map_err(|_| ReadError::Unavailable)?;
        let end = u64::try_from(end).map_err(|_| ReadError::Unavailable)?;
        let max_download = ms(row
            .try_get("", "max_download_bps")
            .map_err(|_| ReadError::Unavailable)?)
        .map_err(|_| ReadError::Unavailable)?;
        let max_upload = ms(row
            .try_get("", "max_upload_bps")
            .map_err(|_| ReadError::Unavailable)?)
        .map_err(|_| ReadError::Unavailable)?;
        let max_latency = ms(row
            .try_get("", "max_latency_ms")
            .map_err(|_| ReadError::Unavailable)?)
        .map_err(|_| ReadError::Unavailable)?;
        let now = u64::try_from(
            tx.query_one_raw(statement(
                "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS now",
                [],
            ))
            .await
            .map_err(|_| ReadError::Unavailable)?
            .ok_or(ReadError::Unavailable)?
            .try_get::<i64>("", "now")
            .map_err(|_| ReadError::Unavailable)?,
        )
        .map_err(|_| ReadError::Unavailable)?;
        if now >= end {
            return Err(ReadError::Unavailable);
        }
        Ok(Some([max_download, max_upload, max_latency]))
    }
}
