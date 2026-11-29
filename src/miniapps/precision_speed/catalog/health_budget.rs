use reqwest::Url;
use sea_orm::{ConnectionTrait, DbBackend, DbErr, Statement, prelude::DateTimeWithTimeZone};
use sha2::{Digest, Sha256};

pub(crate) async fn reserve(
    txn: &impl ConnectionTrait,
    endpoint: &Url,
    now: DateTimeWithTimeZone,
    hourly_limit: u32,
) -> Result<bool, DbErr> {
    let limit = hourly_limit.min(6);
    if limit == 0 {
        return Ok(false);
    }
    let key = Sha256::digest(endpoint.as_str().as_bytes()).to_vec();
    // 请求可能在保留后才发出；滚动窗口加入完整请求预算和两次时钟采样的容差。
    let reservation = txn
        .query_one_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO precision_speed_probe_budgets AS budget (endpoint_hash, reserved_at)
         VALUES ($1, ARRAY[$2::timestamptz])
         ON CONFLICT (endpoint_hash) DO UPDATE SET reserved_at = ARRAY(
             SELECT stamp FROM unnest(budget.reserved_at) stamp
             WHERE stamp > $2 - interval '3603 seconds' ORDER BY stamp
         ) || $2
         WHERE (SELECT max(stamp) FROM unnest(budget.reserved_at) stamp) <
                 date_bin(interval '10 minutes', $2, timestamptz '2000-01-01 00:00:00Z')
           AND (SELECT count(*) FROM unnest(budget.reserved_at) stamp
                WHERE stamp > $2 - interval '3603 seconds') < $3
         RETURNING 1",
            [key.into(), now.into(), i64::from(limit).into()],
        ))
        .await?;
    Ok(reservation.is_some())
}
