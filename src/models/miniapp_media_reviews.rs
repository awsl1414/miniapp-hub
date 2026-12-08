use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr, FromQueryResult,
    IsolationLevel, QueryResult, Statement, TransactionTrait, Value,
};

use crate::models::miniapp_private_files::CLOCK_MS;
use crate::{
    platform::{
        applications::AppId,
        content_safety::media::{
            ImageBinding, ReceiptOutcome, RecordedSubmission, ReviewImage, StateError,
        },
        storage::{Purpose, UNBOUND_FULL},
    },
    telemetry::LogDomain,
};

fn sql(text: &str, args: impl IntoIterator<Item = Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, text, args)
}

fn scope(b: ImageBinding) -> [Value; 8] {
    [
        b.app.as_uuid().into(),
        b.attempt.into(),
        b.subject.into(),
        b.version.into(),
        b.generation.into(),
        b.digest.to_vec().into(),
        b.slot.into(),
        (b.purpose as i16).into(),
    ]
}

const SCOPE: &str = "app_id = $1 AND attempt_id = $2 AND subject_id = $3
    AND business_version = $4 AND image_generation = $5 AND image_digest = $6
    AND slot_id = $7 AND purpose = $8";
// 社区尝试须先取得同版整组和原会话授权，不能借通用领取绕过。
const GENERIC_SEND: &str = "purpose = 2 AND scene = 1";
const EVIDENCE_JOIN: &str = "JOIN miniapp_private_files f ON f.id = a.slot_id
    JOIN miniapp_private_file_generations g ON g.slot_id = f.id AND g.id = a.image_generation
      AND (g.app_id,g.user_id,g.purpose) = (a.app_id,a.subject_id,a.purpose)";
const AVATAR_ACCESS: &str = "(NOT f.profile_avatar_managed OR EXISTS (
    SELECT 1 FROM miniapp_profile_avatar_live_uploads av
    WHERE (av.id,av.app_id,av.user_id,av.session_id) = (f.id,f.app_id,f.user_id,f.session_id)
    AND EXISTS (SELECT 1 FROM miniapp_sessions s WHERE (s.id,s.app_id,s.user_id)=(av.session_id,av.app_id,av.user_id)
      AND s.revoked_at IS NULL AND s.expires_at>clock_timestamp())
))";
const EVIDENCE_MATCH: &str = "g.object_a = a.image_digest AND g.length_a = a.image_bytes
    AND g.format_a = CASE a.image_format WHEN 'jpeg' THEN 1 WHEN 'png' THEN 2 END";

async fn begin(db: &DatabaseConnection) -> Result<DatabaseTransaction, StateError> {
    db.begin_with_config(Some(IsolationLevel::ReadCommitted), None)
        .await
        .map_err(|_| StateError::Storage)
}

async fn commit(txn: DatabaseTransaction) -> Result<(), StateError> {
    txn.commit().await.map_err(|_| StateError::Storage)
}

pub(crate) async fn stage(
    txn: &DatabaseTransaction,
    b: ImageBinding,
    format: &str,
    bytes: i32,
    scene: i16,
    session: i64,
) -> Result<bool, StateError> {
    let result = txn
        .execute_raw(sql(
            "INSERT INTO miniapp_media_review_attempts
            (app_id, attempt_id, subject_id, business_version, image_generation, image_digest,
             slot_id, purpose, image_format, image_bytes, scene, session_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) ON CONFLICT DO NOTHING",
            scope(b)
                .into_iter()
                .chain([format.into(), bytes.into(), scene.into(), session.into()]),
        ))
        .await
        .map_err(|_| StateError::Storage)?;
    Ok(result.rows_affected() == 1)
}

pub(crate) async fn claim(
    db: &DatabaseConnection,
    b: ImageBinding,
    digest: [u8; 32],
) -> Result<Option<i16>, StateError> {
    let txn = begin(db).await?;
    let locked = txn
        .query_one_raw(sql(
            &format!(
                "SELECT 1 FROM miniapp_media_review_attempts WHERE {SCOPE}
         AND {GENERIC_SEND} AND phase = 'staged' AND revoked_at IS NULL FOR UPDATE SKIP LOCKED"
            ),
            scope(b),
        ))
        .await
        .map_err(|_| StateError::Storage)?;
    if locked.is_none() {
        txn.rollback().await.map_err(|_| StateError::Storage)?;
        return Ok(None);
    }
    let row = txn.query_one_raw(sql(&format!(
        "UPDATE miniapp_media_review_attempts SET
             phase = CASE WHEN EXISTS (
                SELECT 1 FROM miniapp_media_review_attempts a {EVIDENCE_JOIN}
                JOIN miniapp_sessions s ON (s.id,s.app_id,s.user_id) = (a.session_id,a.app_id,a.subject_id)
                WHERE a.app_id = $1 AND a.attempt_id = $2 AND {UNBOUND_FULL} AND {EVIDENCE_MATCH} AND {AVATAR_ACCESS}
                AND g.unbound_until > {CLOCK_MS} + 2000
                AND s.revoked_at IS NULL AND s.expires_at > clock_timestamp()
             ) THEN 'sending' ELSE 'not_sent' END,
             intent_at = statement_timestamp(), deadline_at = statement_timestamp() + interval '35 minutes',
             ticket_until = statement_timestamp() + interval '40 minutes', ticket_digest = $9
         WHERE {SCOPE} AND {GENERIC_SEND} AND phase = 'staged' AND revoked_at IS NULL
         RETURNING CASE WHEN phase = 'sending' THEN scene END AS scene"),
        scope(b).into_iter().chain([digest.to_vec().into()]),
    )).await.map_err(|_| StateError::Storage)?;
    let scene = row
        .map(|r| r.try_get("", "scene"))
        .transpose()
        .map_err(|_| StateError::Storage)?
        .flatten();
    commit(txn).await?;
    Ok(scene)
}

#[allow(dead_code, reason = "社区整组领取未接标准装配")]
pub(crate) mod forum {
    use super::*;
    #[derive(Debug)]
    pub(crate) enum LockError {
        Busy,
        Invalid,
        Storage,
    }

    impl From<DbErr> for LockError {
        fn from(error: DbErr) -> Self {
            match error {
                DbErr::Exec(sea_orm::RuntimeErr::SqlxError(e))
                | DbErr::Query(sea_orm::RuntimeErr::SqlxError(e))
                    if e.as_database_error().and_then(|e| e.code()).as_deref() == Some("55P03") =>
                {
                    Self::Busy
                }
                _ => Self::Storage,
            }
        }
    }

    pub(crate) async fn exact_size(
        tx: &DatabaseTransaction,
        app: AppId,
        user: sea_orm::prelude::Uuid,
        work: sea_orm::prelude::Uuid,
        size: usize,
    ) -> Result<bool, LockError> {
        let n: i64 = tx
            .query_one_raw(sql(
                "SELECT count(*) AS n FROM (SELECT 1 FROM miniapp_media_review_attempts
             WHERE (app_id,subject_id,business_version)=($1,$2,$3) LIMIT 10) bounded",
                [app.as_uuid().into(), user.into(), work.into()],
            ))
            .await?
            .ok_or(LockError::Storage)?
            .try_get("", "n")?;
        Ok(n == size as i64)
    }

    pub(crate) struct LockedAttempt {
        pub image: ReviewImage,
        pub staged: bool,
        /// 末图收敛专用：该尝试已有可公开的持久判定，且仍持有不可延长的领取上界。
        pub publishable: bool,
        pub until: Option<i64>,
    }

    pub(crate) async fn lock_in(
        tx: &DatabaseTransaction,
        app: AppId,
        attempt: sea_orm::prelude::Uuid,
        session: i64,
    ) -> Result<LockedAttempt, LockError> {
        let row = tx.query_one_raw(sql(
            "SELECT *, phase='staged' AS staged,
                COALESCE(phase='accepted' AND verdict='pass' AND forum_claim_until_ms IS NOT NULL, false) AS publishable,
                CASE WHEN phase='staged' THEN NULL ELSE LEAST(
                    floor(extract(epoch FROM LEAST(deadline_at,ticket_until))*1000)::bigint,
                    forum_claim_until_ms) END AS until_ms
             FROM miniapp_media_review_attempts
             WHERE (app_id,attempt_id,session_id)=($1,$2,$3) AND purpose=1 AND scene=3
               AND revoked_at IS NULL AND conflict_at IS NULL AND published_at IS NULL
               AND (phase='staged' OR (forum_claim_until_ms IS NOT NULL AND
                    (phase='sending' OR (phase='accepted' AND (verdict IS NULL OR verdict='pass')))))
             FOR UPDATE NOWAIT",
            [app.as_uuid().into(), attempt.into(), session.into()],
        )).await?.ok_or(LockError::Invalid)?;
        Ok(LockedAttempt {
            image: image(&row).map_err(|_| LockError::Storage)?,
            staged: row.try_get("", "staged")?,
            publishable: row.try_get("", "publishable")?,
            until: row.try_get("", "until_ms")?,
        })
    }

    /// 所有可等待锁都就位后由末图收敛调用：用库钟复核原会话仍有效且全组最早截止未到。
    /// 严格 `<` 上界，等号即拒绝；返回最终门的业务毫秒。
    pub(crate) async fn publication_gate_in(
        tx: &DatabaseTransaction,
        app: AppId,
        user: sea_orm::prelude::Uuid,
        session: i64,
        until: i64,
    ) -> Result<Option<i64>, LockError> {
        let row = tx
            .query_one_raw(sql(
                "WITH sample AS MATERIALIZED (SELECT clock_timestamp() AS at)
             SELECT floor(extract(epoch FROM sample.at)*1000)::bigint AS ms FROM sample
             JOIN miniapp_sessions s ON (s.app_id,s.user_id,s.id)=($1,$2,$3)
             WHERE s.revoked_at IS NULL AND s.expires_at > sample.at
               AND $4::bigint > floor(extract(epoch FROM sample.at)*1000)::bigint",
                [
                    app.as_uuid().into(),
                    user.into(),
                    session.into(),
                    until.into(),
                ],
            ))
            .await?;
        row.map(|row| row.try_get::<i64>("", "ms"))
            .transpose()
            .map_err(Into::into)
    }

    pub(crate) async fn mark_in(
        tx: &DatabaseTransaction,
        proof: crate::platform::content_safety::media::forum::ForumIntentWrite,
    ) -> Result<Option<i64>, StateError> {
        let (binding, session, until, ticket_digest) = proof.parts();
        // M1 回调期限仍为 35 分钟；图组领取和图票取各权威的最窄上界。
        let found = tx
            .query_one_raw(sql(
                &format!(
                    "WITH sample AS MATERIALIZED (SELECT clock_timestamp() AS at),
             bound AS MATERIALIZED (
                 SELECT at, LEAST($10::bigint, floor(extract(epoch FROM s.expires_at)*1000)::bigint,
                     floor(extract(epoch FROM at+interval '35 minutes')*1000)::bigint) AS until_ms
                 FROM sample, miniapp_sessions s WHERE (s.id,s.app_id,s.user_id)=($9,$1,$3)
                    AND s.revoked_at IS NULL
             )
             UPDATE miniapp_media_review_attempts SET phase='sending', intent_at=bound.at,
                deadline_at=bound.at+interval '35 minutes',
                ticket_until=to_timestamp(bound.until_ms/1000.0),
                ticket_digest=$11, forum_claim_until_ms=bound.until_ms
             FROM bound WHERE {SCOPE} AND purpose=1 AND scene=3 AND session_id=$9
               AND phase='staged' AND forum_claim_until_ms IS NULL AND revoked_at IS NULL
               AND conflict_at IS NULL AND published_at IS NULL
               AND to_timestamp(bound.until_ms/1000.0)>bound.at
             RETURNING forum_claim_until_ms"
                ),
                scope(binding).into_iter().chain([
                    session.into(),
                    until.into(),
                    ticket_digest.to_vec().into(),
                ]),
            ))
            .await
            .map_err(|_| StateError::Storage)?;
        found
            .map(|r| r.try_get("", "forum_claim_until_ms"))
            .transpose()
            .map_err(|_| StateError::Storage)
    }
}

pub(crate) async fn find_fetch(
    db: &DatabaseConnection,
    digest: [u8; 32],
) -> Result<Option<ReviewImage>, StateError> {
    let row = db.query_one_raw(sql(&format!(
        "SELECT a.* FROM miniapp_media_review_attempts a {EVIDENCE_JOIN}
         WHERE a.ticket_digest = $1 AND {UNBOUND_FULL} AND {EVIDENCE_MATCH} AND {AVATAR_ACCESS}
         AND a.purpose=2 AND a.scene=1 AND g.unbound_until > {CLOCK_MS}
         AND a.phase IN ('sending','accepted','unknown') AND a.revoked_at IS NULL AND a.conflict_at IS NULL
         AND a.verdict IS NULL AND LEAST(a.ticket_until,a.deadline_at) > clock_timestamp()"),
        [digest.to_vec().into()],
    )).await.map_err(|_| StateError::Storage)?;
    row.as_ref().map(image).transpose()
}

fn image(r: &QueryResult) -> Result<ReviewImage, StateError> {
    let app = AppId::new(r.try_get("", "app_id").map_err(|_| StateError::Storage)?)
        .map_err(|_| StateError::Storage)?;
    let image_digest: Vec<u8> = r
        .try_get("", "image_digest")
        .map_err(|_| StateError::Storage)?;
    let format: String = r
        .try_get("", "image_format")
        .map_err(|_| StateError::Storage)?;
    Ok(ReviewImage {
        binding: ImageBinding {
            app,
            subject: r
                .try_get("", "subject_id")
                .map_err(|_| StateError::Storage)?,
            attempt: r
                .try_get("", "attempt_id")
                .map_err(|_| StateError::Storage)?,
            version: r
                .try_get("", "business_version")
                .map_err(|_| StateError::Storage)?,
            slot: r.try_get("", "slot_id").map_err(|_| StateError::Storage)?,
            purpose: match r
                .try_get::<i16>("", "purpose")
                .map_err(|_| StateError::Storage)?
            {
                1 => Purpose::Community,
                2 => Purpose::Avatar,
                _ => return Err(StateError::Storage),
            },
            generation: r
                .try_get("", "image_generation")
                .map_err(|_| StateError::Storage)?,
            digest: image_digest.try_into().map_err(|_| StateError::Storage)?,
        },
        format: match format.as_str() {
            "jpeg" => crate::platform::content_safety::media::ImageFormat::Jpeg,
            "png" => crate::platform::content_safety::media::ImageFormat::Png,
            _ => return Err(StateError::Storage),
        },
        bytes: r
            .try_get("", "image_bytes")
            .map_err(|_| StateError::Storage)?,
    })
}

pub(crate) async fn pending(
    db: &DatabaseConnection,
    app: AppId,
) -> Result<Vec<ImageBinding>, StateError> {
    let rows = db
        .query_all_raw(sql(
            &format!(
                "SELECT * FROM miniapp_media_review_attempts WHERE app_id=$1 AND phase='staged'
         AND {GENERIC_SEND} AND revoked_at IS NULL ORDER BY staged_at,attempt_id LIMIT 4"
            ),
            [app.as_uuid().into()],
        ))
        .await
        .map_err(|_| StateError::Storage)?;
    rows.iter().map(|r| image(r).map(|i| i.binding)).collect()
}

pub(crate) async fn open_id(
    db: &DatabaseConnection,
    b: ImageBinding,
) -> Result<Option<String>, StateError> {
    let row = db
        .query_one_raw(sql(
            &format!(
                "SELECT i.open_id FROM miniapp_media_review_attempts a {EVIDENCE_JOIN}
         JOIN miniapp_sessions s ON (s.id,s.app_id,s.user_id)=(a.session_id,a.app_id,a.subject_id)
         JOIN miniapp_identities i ON (i.app_id,i.id)=(a.app_id,a.subject_id)
         WHERE a.app_id=$1 AND a.attempt_id=$2 AND a.phase='sending' AND a.revoked_at IS NULL
         AND a.purpose=2 AND a.scene=1
         AND a.deadline_at > clock_timestamp() AND a.ticket_until > clock_timestamp()
         AND {UNBOUND_FULL} AND {EVIDENCE_MATCH} AND {AVATAR_ACCESS} AND g.unbound_until > {CLOCK_MS}
         AND s.revoked_at IS NULL AND s.expires_at > clock_timestamp()"
            ),
            [b.app.as_uuid().into(), b.attempt.into()],
        ))
        .await
        .map_err(|_| StateError::Storage)?;
    row.map(|r| r.try_get("", "open_id"))
        .transpose()
        .map_err(|_| StateError::Storage)
}

pub(crate) async fn revoke(txn: &DatabaseTransaction, b: ImageBinding) -> Result<bool, StateError> {
    updated(
        txn,
        &format!(
            "UPDATE miniapp_media_review_attempts SET revoked_at = clock_timestamp()
         WHERE {SCOPE} AND revoked_at IS NULL"
        ),
        scope(b),
    )
    .await
}

pub(crate) enum AvatarDecision {
    Pass,
    Pending,
    Unknown,
    Rejected,
    Unavailable,
}

pub(crate) async fn avatar_decision(
    txn: &DatabaseTransaction,
    b: ImageBinding,
) -> Result<AvatarDecision, StateError> {
    let row = txn.query_one_raw(sql(&format!("SELECT phase, verdict, revoked_at IS NOT NULL OR conflict_at IS NOT NULL AS invalid,
        COALESCE(deadline_at <= clock_timestamp(),false) AS expired
        FROM miniapp_media_review_attempts WHERE {SCOPE} FOR UPDATE"), scope(b))).await.map_err(|_| StateError::Storage)?;
    let Some(row) = row else {
        return Ok(AvatarDecision::Unavailable);
    };
    let phase: String = row.try_get("", "phase").map_err(|_| StateError::Storage)?;
    let verdict: Option<String> = row
        .try_get("", "verdict")
        .map_err(|_| StateError::Storage)?;
    let invalid: bool = row
        .try_get("", "invalid")
        .map_err(|_| StateError::Storage)?;
    let expired: bool = row
        .try_get("", "expired")
        .map_err(|_| StateError::Storage)?;
    Ok(
        match (invalid, expired, phase.as_str(), verdict.as_deref()) {
            (true, _, _, _) => AvatarDecision::Unavailable,
            (_, _, "rejected", _) | (_, _, "accepted", Some("risky" | "review")) => {
                AvatarDecision::Rejected
            }
            (_, _, "unknown", _) | (_, true, "sending", _) => AvatarDecision::Unknown,
            (_, true, _, _) | (_, _, "not_sent", _) | (_, _, "accepted", Some("unclear")) => {
                AvatarDecision::Unavailable
            }
            (_, _, "accepted", Some("pass")) => AvatarDecision::Pass,
            _ => AvatarDecision::Pending,
        },
    )
}

pub(crate) async fn confirm_publish(
    txn: &DatabaseTransaction,
    b: ImageBinding,
) -> Result<bool, StateError> {
    // 在拿到行锁后才判断截止时间，避免锁等待把过期判定带进发布事务。
    let locked = txn
        .query_one_raw(sql(
            &format!("SELECT 1 FROM miniapp_media_review_attempts WHERE {SCOPE} FOR UPDATE"),
            scope(b),
        ))
        .await
        .map_err(|_| StateError::Storage)?;
    if locked.is_none() {
        return Ok(false);
    }
    updated(
        txn,
        &format!(
            "UPDATE miniapp_media_review_attempts SET published_at = clock_timestamp()
         WHERE {SCOPE} AND phase = 'accepted' AND verdict = 'pass' AND revoked_at IS NULL
         AND conflict_at IS NULL AND published_at IS NULL AND deadline_at > clock_timestamp()"
        ),
        scope(b),
    )
    .await
}

async fn updated(
    db: &impl ConnectionTrait,
    text: &str,
    args: impl IntoIterator<Item = Value>,
) -> Result<bool, StateError> {
    db.execute_raw(sql(text, args))
        .await
        .map(|r| r.rows_affected() == 1)
        .map_err(|_| StateError::Storage)
}

pub(crate) async fn close(
    db: &DatabaseConnection,
    b: ImageBinding,
    phase: &str,
) -> Result<RecordedSubmission, StateError> {
    let txn = begin(db).await?;
    let changed = close_in(&txn, b, phase).await?;
    commit(txn).await?;
    Ok(if !changed {
        RecordedSubmission::Stale
    } else if phase == "unknown" {
        RecordedSubmission::Unknown
    } else {
        RecordedSubmission::Closed
    })
}

async fn close_in(
    txn: &DatabaseTransaction,
    b: ImageBinding,
    phase: &str,
) -> Result<bool, StateError> {
    updated(
        txn,
        &format!(
            "UPDATE miniapp_media_review_attempts SET phase = $9
         WHERE {SCOPE} AND phase = 'sending'"
        ),
        scope(b).into_iter().chain([phase.into()]),
    )
    .await
}

// 先锁 app/trace 再查关联；未绑定 trace 时也要串行化收件和受理写回。
// 哈希碰撞只会额外等待，匹配始终由原字段和 C 排序规则决定。
async fn lock_trace(txn: &DatabaseTransaction, app: AppId, trace: &str) -> Result<(), StateError> {
    txn.query_one_raw(sql(
        "SELECT pg_advisory_xact_lock(hashtextextended($1::uuid::text || ':' || $2::text, 191204))",
        [app.as_uuid().into(), trace.into()],
    ))
    .await
    .map_err(|_| StateError::Storage)?;
    Ok(())
}

pub(crate) async fn accept(
    db: &DatabaseConnection,
    b: ImageBinding,
    trace: &str,
) -> Result<RecordedSubmission, StateError> {
    let txn = begin(db).await?;
    // 收件属 A2 的唯一职责，不是发送资格；Community 结果也须持久落账，供域在同版消费。
    lock_trace(&txn, b.app, trace).await?;
    txn.query_one_raw(sql(
        &format!("SELECT 1 FROM miniapp_media_review_attempts WHERE {SCOPE} FOR UPDATE"),
        scope(b),
    ))
    .await
    .map_err(|_| StateError::Storage)?;
    let owner = txn
        .query_one_raw(sql(
            "SELECT 1 FROM miniapp_media_review_attempts WHERE app_id = $1 AND trace_id = $2",
            [b.app.as_uuid().into(), trace.into()],
        ))
        .await
        .map_err(|_| StateError::Storage)?;
    let outcome = if owner.is_some() {
        // 同应用 trace 重用使两次尝试都不再可作为发布依据。
        let changed = updated(
            &txn,
            &format!(
                "UPDATE miniapp_media_review_attempts
            SET phase='unknown', conflict_at=clock_timestamp() WHERE {SCOPE} AND phase='sending'"
            ),
            scope(b),
        )
        .await?;
        if changed {
            txn.execute_raw(sql(
                "UPDATE miniapp_media_review_attempts SET conflict_at = COALESCE(conflict_at, clock_timestamp())
                 WHERE app_id = $1 AND trace_id = $2",
                [b.app.as_uuid().into(), trace.into()],
            )).await.map_err(|_| StateError::Storage)?;
            RecordedSubmission::Unknown
        } else {
            RecordedSubmission::Stale
        }
    } else {
        let bound = updated(&txn, &format!(
            "UPDATE miniapp_media_review_attempts SET phase = 'accepted', trace_id = $9
             WHERE {SCOPE} AND phase = 'sending' AND revoked_at IS NULL AND deadline_at > clock_timestamp()"),
            scope(b).into_iter().chain([trace.into()]),
        ).await?;
        if bound {
            txn.execute_raw(sql(
                "UPDATE miniapp_media_review_attempts a
                 SET verdict = r.verdict, conflict_at = r.conflict_at
                 FROM miniapp_media_review_receipts r
                 WHERE a.app_id = $1 AND a.trace_id = $2 AND r.app_id = a.app_id AND r.trace_id = a.trace_id
                 AND r.signed_seconds >= floor(extract(epoch FROM a.intent_at))
                 AND r.received_at >= a.intent_at AND r.received_at < a.deadline_at
                 AND r.expires_at > clock_timestamp()",
                [b.app.as_uuid().into(), trace.into()],
            )).await.map_err(|_| StateError::Storage)?;
            RecordedSubmission::Accepted
        } else if close_in(&txn, b, "unknown").await? {
            RecordedSubmission::Unknown
        } else {
            RecordedSubmission::Stale
        }
    };
    commit(txn).await?;
    Ok(outcome)
}

#[derive(FromQueryResult)]
struct ReceiptRow {
    equivalent: bool,
    expired: bool,
    conflicted: bool,
}

pub(crate) async fn receive(
    db: &DatabaseConnection,
    app: AppId,
    trace: &str,
    verdict: &str,
    signed: i64,
) -> Result<ReceiptOutcome, StateError> {
    let txn = begin(db).await?;
    lock_trace(&txn, app, trace).await?;
    let key = [Value::from(app.as_uuid()), trace.into()];
    let inserted = updated(
        &txn,
        "INSERT INTO miniapp_media_review_receipts
             (app_id, trace_id, verdict, signed_seconds, received_at, expires_at)
         SELECT $1, $2, $3, $4, transaction_timestamp(), transaction_timestamp() + interval '48 hours'
         WHERE $4::bigint > extract(epoch FROM statement_timestamp() - interval '48 hours')
         ON CONFLICT DO NOTHING",
        key.clone()
            .into_iter()
            .chain([verdict.into(), signed.into()]),
    )
    .await?;
    let seen = txn
        .query_one_raw(sql(
            "SELECT verdict = $3 AS equivalent, conflict_at IS NOT NULL AS conflicted,
            expires_at <= clock_timestamp() OR
                $4::bigint <= extract(epoch FROM clock_timestamp() - interval '48 hours') AS expired
         FROM miniapp_media_review_receipts WHERE app_id = $1 AND trace_id = $2 FOR UPDATE",
            key.clone()
                .into_iter()
                .chain([verdict.into(), signed.into()]),
        ))
        .await
        .map_err(|_| StateError::Storage)?;
    let Some(seen) = seen else {
        return Ok(ReceiptOutcome::Expired);
    };
    let seen = ReceiptRow::from_query_result(&seen, "").map_err(|_| StateError::Storage)?;
    if seen.expired {
        return Ok(ReceiptOutcome::Expired);
    }
    // 与发布串行，拿到行锁后才判断是否还能填判定。旧判定只追加冲突信号。
    let previous = txn
        .query_one_raw(sql(
            "SELECT verdict, published_at IS NOT NULL AND conflict_at IS NULL AS needs_alert
         FROM miniapp_media_review_attempts WHERE app_id = $1 AND trace_id = $2 FOR UPDATE",
            key.clone(),
        ))
        .await
        .map_err(|_| StateError::Storage)?;
    let needs_alert = previous
        .as_ref()
        .map(|row| row.try_get::<bool>("", "needs_alert"))
        .transpose()
        .map_err(|_| StateError::Storage)?
        .unwrap_or(false);
    let previous: Option<String> = previous
        .map(|row| row.try_get("", "verdict"))
        .transpose()
        .map_err(|_| StateError::Storage)?
        .flatten();
    let conflict = !seen.equivalent || seen.conflicted || previous.is_some_and(|v| v != verdict);
    if conflict {
        txn.execute_raw(sql(
            "UPDATE miniapp_media_review_receipts SET conflict_at = COALESCE(conflict_at, clock_timestamp())
             WHERE app_id = $1 AND trace_id = $2", key.clone(),
        )).await.map_err(|_| StateError::Storage)?;
    }
    let changed = txn.execute_raw(sql(
        "UPDATE miniapp_media_review_attempts a
         SET verdict = CASE WHEN a.verdict IS NULL AND a.revoked_at IS NULL
                                  AND a.deadline_at > clock_timestamp() AND NOT $4::bool
                                  AND r.signed_seconds >= floor(extract(epoch FROM a.intent_at))
                                  AND r.received_at >= a.intent_at
                            THEN r.verdict ELSE a.verdict END,
             conflict_at = CASE WHEN $4::bool
                                    AND (a.deadline_at > clock_timestamp() OR a.verdict IS NOT NULL)
                                THEN COALESCE(a.conflict_at, clock_timestamp()) ELSE a.conflict_at END
         FROM miniapp_media_review_receipts r
         WHERE a.app_id = $1 AND a.trace_id = $2 AND r.app_id = a.app_id AND r.trace_id = a.trace_id
             AND $3::bigint >= floor(extract(epoch FROM a.intent_at))",
        key.into_iter().chain([signed.into(), conflict.into()]),
    )).await.map_err(|_| StateError::Storage)?;
    commit(txn).await?;
    if conflict && needs_alert && changed.rows_affected() != 0 {
        crate::log_warn!(
            LogDomain::PLATFORM,
            "media_review_receipt_conflict_on_published"
        );
    }
    Ok(if conflict {
        ReceiptOutcome::Conflict
    } else if inserted {
        ReceiptOutcome::New
    } else {
        ReceiptOutcome::Equivalent
    })
}

pub(crate) async fn reap(db: &DatabaseConnection, limit: u32) -> Result<u64, StateError> {
    db.execute_raw(sql(
        "WITH batch AS (
             SELECT app_id, trace_id FROM miniapp_media_review_receipts
             WHERE expires_at <= statement_timestamp() ORDER BY expires_at, app_id, trace_id
             LIMIT $1 FOR UPDATE SKIP LOCKED
         ) DELETE FROM miniapp_media_review_receipts r USING batch b
         WHERE r.app_id = b.app_id AND r.trace_id = b.trace_id",
        [i64::from(limit).into()],
    ))
    .await
    .map(|r| r.rows_affected())
    .map_err(|_| StateError::Storage)
}
