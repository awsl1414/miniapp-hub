//! 成绩域的生产配置与只读行查询。
//!
//! 用途登记已从数据库改为部署配置：上报默认开启，只受用户开关约束；
//! 上榜与匿名比较各由一条开关控制。数值政策（保留期、时钟偏差、提交时限、
//! 读数上限）同样来自配置。这里不为缺失配置补默认批准数据，也不读旧的登记表。

use sea_orm::{
    ConnectionTrait, DbBackend, FromQueryResult, QueryResult, Statement, Value, prelude::Uuid,
};

use super::super::{private_store::StoreError, scope::Revision, summary::MAX_SAFE};
use crate::platform::applications::AppId;

fn statement(text: &str, values: impl IntoIterator<Item = Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, text, values)
}

fn ms(value: i64) -> Result<u64, StoreError> {
    u64::try_from(value)
        .ok()
        .filter(|value| *value <= MAX_SAFE)
        .ok_or(StoreError::Invariant)
}

fn decode<T: FromQueryResult>(row: QueryResult) -> Result<T, StoreError> {
    Ok(T::from_query_result(&row, "")?)
}

/// 公开并发令牌的签名键：按部署/应用派生，避免跨域复用。
pub(crate) fn revision_key(deployment: Uuid, app: AppId) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"precision-speed/result-publication/v1\0");
    hash.update(deployment.as_bytes());
    hash.update(app.as_uuid().as_bytes());
    hash.finalize().into()
}

/// 公开登记事实的 revision：同一应用内稳定，避免逐条结果产生不同口径。
pub(crate) fn publication_revision(app: AppId) -> Revision {
    Revision::parse(&format!("user-share-{}", app.as_uuid())).expect("公开口径版本合法")
}

/// 上报开关读取；缺行按默认开启。
pub(crate) async fn reporting_preference(
    db: &impl ConnectionTrait,
    deployment: Uuid,
    app: AppId,
    scope: super::super::scope::Scope,
) -> Result<super::super::preference::ReportingPreference, StoreError> {
    let (kind, subject) = match scope.subject {
        super::super::scope::Subject::Guest(id) => (1_i16, id),
        super::super::scope::Subject::Account(id) => (2_i16, id),
    };
    let row = db
        .query_one_raw(statement(
            "SELECT enabled, last_action_key, last_action_enabled
             FROM precision_speed_result_reporting_prefs
             WHERE deployment_id=$1 AND app_id=$2 AND subject_kind=$3 AND subject_id=$4",
            [
                deployment.into(),
                app.as_uuid().into(),
                kind.into(),
                subject.into(),
            ],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(super::super::preference::default_preference(scope));
    };
    let enabled: bool = row.try_get("", "enabled")?;
    let key: Option<Uuid> = row.try_get("", "last_action_key")?;
    let last_enabled: Option<bool> = row.try_get("", "last_action_enabled")?;
    let last_action = match (key, last_enabled) {
        (Some(key), Some(enabled)) => {
            Some(super::super::preference::PreferenceAction { key, enabled })
        }
        (None, None) => None,
        _ => return Err(StoreError::Invariant),
    };
    Ok(super::super::preference::ReportingPreference {
        scope,
        enabled,
        last_action,
    })
}

/// 上报开关原动作查证；只有最近一次动作键与查询键一致时才返回原效果。
///
/// 只看 `last_action_key`，不为查询新开动作，也不把缺行或旧键解释成「未写入」。
pub(crate) async fn reporting_action(
    db: &impl ConnectionTrait,
    deployment: Uuid,
    app: AppId,
    scope: super::super::scope::Scope,
    action_key: Uuid,
) -> Result<Option<(bool, u64)>, StoreError> {
    let (kind, subject) = match scope.subject {
        super::super::scope::Subject::Guest(id) => (1_i16, id),
        super::super::scope::Subject::Account(id) => (2_i16, id),
    };
    let row = db
        .query_one_raw(statement(
            "SELECT last_action_key, last_action_enabled, updated_at_ms
             FROM precision_speed_result_reporting_prefs
             WHERE deployment_id=$1 AND app_id=$2 AND subject_kind=$3 AND subject_id=$4",
            [
                deployment.into(),
                app.as_uuid().into(),
                kind.into(),
                subject.into(),
            ],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let key: Option<Uuid> = row.try_get("", "last_action_key")?;
    let enabled: Option<bool> = row.try_get("", "last_action_enabled")?;
    let updated_at_ms: i64 = row.try_get("", "updated_at_ms")?;
    let (key, enabled) = match (key, enabled) {
        (Some(key), Some(enabled)) => (key, enabled),
        (None, None) => return Ok(None),
        _ => return Err(StoreError::Invariant),
    };
    if key != action_key {
        return Ok(None);
    }
    Ok(Some((enabled, ms(updated_at_ms)?)))
}

/// 本人行投影；`owner_id` 列由调用方回填，改列时与 `RoundRow` 两处同时改。
const OWN_COLUMNS: &str = "owner_id, result_id, private_revision, summary_digest, summary, \
     method_revision, comparison_key, saved_at_ms, retained_until_ms, replay_until_ms, receipt_until_ms";

/// 本人列表游标是 (completedAtMs, resultId) 严格小于。
pub(crate) struct ListBoundary {
    pub(crate) completed_at_ms: u64,
    pub(crate) result_id: Uuid,
}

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

/// 节点标签：公开投影必须展示可读名称，这里从当前目录事实读取，不引旧登记表。
/// 节点详情缺失或标签非法时返回 `None`，调用方按不可发布处理。
pub(crate) async fn node_label(
    db: &impl ConnectionTrait,
    app: AppId,
    node: &str,
) -> Result<Option<String>, StoreError> {
    let row = db
        .query_one_raw(statement(
            "SELECT payload FROM precision_speed_fact_heads
             WHERE app_id=$1 AND stream='catalog' AND payload IS NOT NULL",
            [app.as_uuid().into()],
        ))
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let payload: Option<serde_json::Value> = row.try_get("", "payload")?;
    let Some(serde_json::Value::Array(members)) = payload else {
        return Ok(None);
    };
    Ok(members.iter().find_map(|member| {
        (member.get("id")?.as_str()? == node)
            .then(|| member.get("label")?.as_str().map(str::to_owned))
            .flatten()
    }))
}

/// 匿名公开读的权威实现：在调用方的事务快照里读时点、节点资格与比较口径。
///
/// 上报与上榜改由配置开关控制后，资格不再来自数据库登记：榜单读取假定当前
/// 节点口径对本应用有效；比较口径同样作为部署配置提供。任何读取失败都返回
/// `Unavailable`，不能把缺行当成「已结束」。
pub(crate) struct ReadAuthority {
    db: sea_orm::DatabaseConnection,
    domain: super::super::private_store::public_read::Domain,
    /// 比较口径的读数上限；`None` 表示当前部署未开启比较。
    comparison: Option<[u64; 3]>,
}

impl ReadAuthority {
    pub(crate) fn new(
        db: sea_orm::DatabaseConnection,
        deployment: Uuid,
        app: AppId,
        comparison: Option<[u64; 3]>,
    ) -> Self {
        Self {
            db,
            domain: super::super::private_store::public_read::Domain { deployment, app },
            comparison,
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
        _tx: &sea_orm::DatabaseTransaction,
        _domain: super::super::private_store::public_read::Domain,
        _as_of: super::super::scope::TransactionTime,
        registrations: &[super::super::private_store::public_read::Qualification<'_>],
    ) -> Result<
        Vec<super::super::private_store::public_read::Eligibility>,
        super::super::public_projection::ReadError,
    > {
        // 上榜资格只由部署配置开关控制；开关开启时公开事实即当前口径。
        Ok(vec![
            super::super::private_store::public_read::Eligibility::Current;
            registrations.len()
        ])
    }

    async fn comparison(
        &self,
        _tx: &sea_orm::DatabaseTransaction,
        _domain: super::super::private_store::public_read::Domain,
        _as_of: super::super::scope::TransactionTime,
        _cohort: (&str, &str),
    ) -> Result<Option<[u64; 3]>, super::super::public_projection::ReadError> {
        // 未开启比较时返回不可用；开启时使用配置的读数上限。
        Ok(self.comparison)
    }
}

/// 只读登记的 revision 等字段在配置模型下不再需要；保留 token 校验供公开材料使用。
#[allow(dead_code, reason = "公开材料仍复用同一 token 语法")]
pub(crate) fn token(value: &str) -> Result<Revision, StoreError> {
    Revision::parse(value).ok_or(StoreError::Invariant)
}
