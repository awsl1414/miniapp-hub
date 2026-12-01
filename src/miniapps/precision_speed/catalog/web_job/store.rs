//! 采集批次与探测证据的记账。
//!
//! 记账只追加，不回收历史：失败批次同样占序号，事件可按批次对账。
//! 当前有效目录由 `precision_speed_web_job_heads` 指向最近一次完整批次。

use sea_orm::{
    ConnectionTrait, DatabaseConnection, DbBackend, DbErr, Statement, TransactionTrait, Value,
};

use super::{
    BatchOutcome,
    node::{Member, hex},
};

fn sql(text: &str, values: impl IntoIterator<Item = Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, text, values)
}

pub(crate) struct Attempt {
    pub parameter_set: &'static str,
    /// 请求没拿到响应时没有原始响应散列，留空而不是伪造空散列。
    pub digest: Option<[u8; 32]>,
    pub outcome: &'static str,
}

pub(crate) struct BatchInput {
    pub source: &'static str,
    pub batch_id: String,
    pub outcome: BatchOutcome,
    pub attempts: Vec<Attempt>,
    pub raw_digest: [u8; 32],
    pub content_digest: [u8; 32],
    pub reported: usize,
    pub accepted: usize,
    pub observed_at_ms: i64,
    pub payload: Option<Vec<Member>>,
}

/// 记录一批采集。完整批次同时推进当前目录指针；其他分类不动指针。
///
/// 同一 `batch_id` 重放只回原序号，不重复推进，也不改写上一次完整批次。
pub(crate) async fn record(
    db: &DatabaseConnection,
    input: &BatchInput,
    recorded_at_ms: i64,
) -> Result<i64, DbErr> {
    let txn = db.begin().await?;
    // 单实例调度下仍需防同进程并发调用把序号撞在一起；按来源串行化本次写入。
    txn.execute_raw(sql(
        "SELECT pg_advisory_xact_lock(hashtext($1))",
        [input.source.into()],
    ))
    .await?;
    if let Some(row) = txn
        .query_one_raw(sql(
            "SELECT generation FROM precision_speed_web_job_batches
             WHERE source = $1 AND batch_id = $2",
            [input.source.into(), input.batch_id.clone().into()],
        ))
        .await?
    {
        txn.rollback().await?;
        return row.try_get("", "generation");
    }
    let generation: i64 = txn
        .query_one_raw(sql(
            "SELECT coalesce(max(generation), 0) + 1 AS next
             FROM precision_speed_web_job_batches WHERE source = $1",
            [input.source.into()],
        ))
        .await?
        .ok_or_else(|| DbErr::RecordNotFound("采集批次序号不可读".into()))?
        .try_get("", "next")?;
    let attempts = input
        .attempts
        .iter()
        .map(|attempt| {
            serde_json::json!({
                "parameterSet": attempt.parameter_set,
                "rawDigest": attempt.digest.as_ref().map(|digest| hex(digest)),
                "outcome": attempt.outcome,
            })
        })
        .collect::<Vec<_>>();
    let payload = input
        .payload
        .as_ref()
        .map(serde_json::to_value)
        .transpose()
        .map_err(|_| DbErr::RecordNotInserted)?;
    txn.execute_raw(sql(
        "INSERT INTO precision_speed_web_job_batches
         (source, generation, batch_id, classification, failure, attempts, raw_digest,
          content_digest, reported_nodes, accepted_nodes, observed_at_ms, recorded_at_ms, payload)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
        [
            input.source.into(),
            generation.into(),
            input.batch_id.clone().into(),
            input.outcome.classification().as_str().into(),
            input.outcome.failure().map(str::to_owned).into(),
            Value::Json(Some(Box::new(serde_json::Value::Array(attempts)))),
            Value::Bytes(Some(input.raw_digest.to_vec())),
            Value::Bytes(Some(input.content_digest.to_vec())),
            i32::try_from(input.reported).unwrap_or(i32::MAX).into(),
            i32::try_from(input.accepted).unwrap_or(i32::MAX).into(),
            input.observed_at_ms.into(),
            recorded_at_ms.into(),
            Value::Json(payload.map(Box::new)),
        ],
    ))
    .await?;
    if input.outcome.classification() == super::Classification::Complete {
        txn.execute_raw(sql(
            "INSERT INTO precision_speed_web_job_heads (source, generation, updated_at_ms)
             VALUES ($1,$2,$3)
             ON CONFLICT (source) DO UPDATE
             SET generation = excluded.generation, updated_at_ms = excluded.updated_at_ms
             WHERE precision_speed_web_job_heads.generation < excluded.generation",
            [
                input.source.into(),
                generation.into(),
                recorded_at_ms.into(),
            ],
        ))
        .await?;
    }
    txn.commit().await?;
    Ok(generation)
}

/// 当前有效目录：最近一次完整批次的序号、标识与成员。
#[allow(dead_code, reason = "目录读取在发布链接入前只由专属测试调用")]
pub(crate) struct Current {
    pub generation: i64,
    pub batch_id: String,
    pub observed_at_ms: i64,
    pub members: Vec<Member>,
}

#[allow(dead_code, reason = "目录读取在发布链接入前只由专属测试调用")]
pub(crate) async fn current(
    db: &DatabaseConnection,
    source: &str,
) -> Result<Option<Current>, DbErr> {
    let Some(row) = db
        .query_one_raw(sql(
            "SELECT b.generation, b.batch_id, b.observed_at_ms, b.payload
             FROM precision_speed_web_job_heads h
             JOIN precision_speed_web_job_batches b USING (source, generation)
             WHERE h.source = $1",
            [source.into()],
        ))
        .await?
    else {
        return Ok(None);
    };
    let payload: Option<serde_json::Value> = row.try_get("", "payload")?;
    let members = payload
        .map(serde_json::from_value)
        .transpose()
        .map_err(|_| DbErr::RecordNotFound("采集目录内容不可读".into()))?
        .ok_or_else(|| DbErr::RecordNotFound("采集目录内容缺失".into()))?;
    Ok(Some(Current {
        generation: row.try_get("", "generation")?,
        batch_id: row.try_get("", "batch_id")?,
        observed_at_ms: row.try_get("", "observed_at_ms")?,
        members,
    }))
}

pub(crate) struct ProbeRecord<'a> {
    pub source: &'static str,
    pub batch_id: &'a str,
    pub node_id: &'a str,
    pub endpoint_fingerprint: [u8; 32],
    pub state: &'a str,
    pub tls_protocol: Option<&'a str>,
    pub hello_ms: Option<i64>,
    pub marker_bytes: Option<i32>,
    pub probed_at_ms: i64,
}

/// 同一批次同一节点只保留最后一次探测结果；双向仍未测，写入时固定记录。
pub(crate) async fn record_probe(
    db: &DatabaseConnection,
    probe: &ProbeRecord<'_>,
) -> Result<(), DbErr> {
    db.execute_raw(sql(
        "INSERT INTO precision_speed_web_job_node_probes
         (source, batch_id, node_id, endpoint_fingerprint, state, tls_protocol, hello_ms,
          download_marker_bytes, bidirectional, probed_at_ms)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,'unmeasured',$9)
         ON CONFLICT (source, batch_id, node_id) DO UPDATE
         SET endpoint_fingerprint = excluded.endpoint_fingerprint,
             state = excluded.state,
             tls_protocol = excluded.tls_protocol,
             hello_ms = excluded.hello_ms,
             download_marker_bytes = excluded.download_marker_bytes,
             probed_at_ms = excluded.probed_at_ms",
        [
            probe.source.into(),
            probe.batch_id.to_owned().into(),
            probe.node_id.to_owned().into(),
            Value::Bytes(Some(probe.endpoint_fingerprint.to_vec())),
            probe.state.to_owned().into(),
            probe.tls_protocol.map(str::to_owned).into(),
            probe.hello_ms.into(),
            probe.marker_bytes.into(),
            probe.probed_at_ms.into(),
        ],
    ))
    .await?;
    Ok(())
}
