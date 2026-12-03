use std::{future::Future, time::Duration};

use sea_orm::AccessMode;
use serde::Serialize;

use super::{publication::decode_current, *};
use crate::{
    miniapps::precision_speed::results::public_projection::{
        Comparison, ComparisonRegistration, ComparisonSnapshot, PUBLIC_WINDOW_MS, PublicSnapshot,
        ReadError, SameRoundExclusion, compare, ordered_items,
    },
    platform::applications::AppId,
};

pub(crate) const MAX_PAGE_SIZE: usize = 50;
const CANDIDATE_LIMIT: usize = 1024;
const READ_BUDGET: Duration = Duration::from_secs(2);
type ReadResult<T> = std::result::Result<T, ReadError>;
/// 榜单键：下行速率是主键，其余只在相同时才参与比较，末位保证键唯一。
/// 必须与 `PublicItem::order_key` 逐位一致，否则分页会重复或漏行。
pub(crate) type OrderKey = (u64, u64, u64, Uuid);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Domain {
    pub(crate) deployment: Uuid,
    pub(crate) app: AppId,
}

#[derive(Clone, Copy)]
pub(crate) struct Boundary {
    pub(crate) domain: Domain,
    pub(crate) key: OrderKey,
}

pub(crate) struct Page {
    pub(crate) as_of_ms: u64,
    pub(crate) items: Vec<serde_json::Value>,
    pub(crate) next: Option<Boundary>,
}

pub(crate) struct Qualification<'a> {
    pub(crate) node: &'a str,
    pub(crate) method: &'a str,
    pub(crate) revision: &'a str,
}

#[derive(Clone, Copy)]
pub(crate) enum Eligibility {
    Current,
    Ended,
    Unknown,
}

// 权威实现只可查所给事务的本库事实，不可从缓存、另一连接或外部服务取值。
pub(crate) trait ReadAuthority {
    // 用首条读取取权威时点并建立快照；之后不得另取时点。
    async fn anchor(&self, tx: &DatabaseTransaction) -> ReadResult<TransactionTime>;

    // 返回位置与请求对齐；没有完整权威的条目须返回 Unknown，而不是 Ended。
    async fn qualification(
        &self,
        tx: &DatabaseTransaction,
        domain: Domain,
        as_of: TransactionTime,
        registrations: &[Qualification<'_>],
    ) -> ReadResult<Vec<Eligibility>>;

    async fn comparison(
        &self,
        tx: &DatabaseTransaction,
        domain: Domain,
        as_of: TransactionTime,
        cohort: (&str, &str),
    ) -> ReadResult<Option<[u64; 3]>>;
}

// 调用方须另有本轮仅在本机的依据，不能从缺少用途键推出此事实。
pub(crate) enum Round<'a> {
    KnownLocal,
    Unresolved,
    Key(&'a str),
}

struct Snapshot<'a, A> {
    tx: DatabaseTransaction,
    domain: Domain,
    at: TransactionTime,
    authority: &'a A,
}

fn unavailable<T>(_: T) -> ReadError {
    ReadError::Unavailable
}

impl<'a, A: ReadAuthority> Snapshot<'a, A> {
    async fn begin(db: &DatabaseConnection, domain: Domain, authority: &'a A) -> ReadResult<Self> {
        let tx = db
            .begin_with_config(
                Some(IsolationLevel::RepeatableRead),
                Some(AccessMode::ReadOnly),
            )
            .await
            .map_err(unavailable)?;
        tx.execute_unprepared("SET LOCAL statement_timeout = '2s'")
            .await
            .map_err(unavailable)?;
        let at = match authority.anchor(&tx).await {
            Ok(at) => at,
            Err(error) => {
                tx.rollback().await.map_err(unavailable)?;
                return Err(error);
            }
        };
        Ok(Self {
            tx,
            domain,
            at,
            authority,
        })
    }

    async fn finish<T>(self, result: ReadResult<T>) -> ReadResult<T> {
        if result.is_ok() {
            self.tx.commit().await.map_err(unavailable)?;
        } else {
            self.tx.rollback().await.map_err(unavailable)?;
        }
        result
    }

    async fn page_rows(
        &self,
        before: Option<OrderKey>,
        limit: usize,
    ) -> ReadResult<Vec<QueryResult>> {
        let cutoff = signed(self.at.ms())? - signed(PUBLIC_WINDOW_MS)?;
        let (mut values, mut filters) = (
            vec![
                self.domain.deployment.into(),
                self.domain.app.as_uuid().into(),
                cutoff.into(),
            ],
            String::new(),
        );
        if let Some((download, completed, published, id)) = before {
            filters.push_str(
                " AND (p.download_bps, p.completed_at_ms, p.published_at_ms, p.publication_id)\n                    < ($4,$5,$6,$7)",
            );
            values.extend([
                signed(download)?.into(),
                signed(completed)?.into(),
                signed(published)?.into(),
                id.into(),
            ]);
        }

        // `p.download_bps` 是 material 上的生成列，排序因此走 download_order 索引，不必每批重排全表。
        let sql = format!(
            "SELECT p.generation, p.publication_id, p.source_revision, p.material,
                p.completed_at_ms, p.published_at_ms, p.download_bps, r.private_revision,
                r.summary_digest, r.deleted_at_ms, r.retained_until_ms, p.result_id
            FROM precision_speed_public_results p
            LEFT JOIN precision_speed_private_rounds r USING (deployment_id, app_id, result_id)
            WHERE p.deployment_id=$1 AND p.app_id=$2 AND p.publication_id IS NOT NULL
                AND p.completed_at_ms > $3{filters}
            ORDER BY p.download_bps DESC, p.completed_at_ms DESC, p.published_at_ms DESC,
                p.publication_id DESC LIMIT {limit}"
        );
        self.tx
            .query_all_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                sql,
                values,
            ))
            .await
            .map_err(unavailable)
    }

    fn decode(&self, rows: Vec<QueryResult>) -> ReadResult<Vec<CurrentSample>> {
        let mut samples = Vec::with_capacity(rows.len());
        for row in rows {
            let result_id = row.try_get("", "result_id").map_err(unavailable)?;
            if let Some(fact) =
                decode_current(row, self.domain.deployment, self.domain.app, self.at)
                    .map_err(unavailable)?
            {
                samples.push(CurrentSample { result_id, fact });
            }
        }
        Ok(samples)
    }

    async fn eligibility(&self, samples: &[CurrentSample]) -> ReadResult<Vec<Eligibility>> {
        let keys: Vec<_> = samples
            .iter()
            .map(|sample| {
                let (_, _, node, method, revision) = sample.fact.registration_scope();
                Qualification {
                    node,
                    method,
                    revision,
                }
            })
            .collect();
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let eligibility = self
            .authority
            .qualification(&self.tx, self.domain, self.at, &keys)
            .await?;
        if eligibility.len() != samples.len() {
            return Err(ReadError::Unavailable);
        }
        Ok(eligibility)
    }

    async fn page(&self, before: Option<OrderKey>, limit: usize) -> ReadResult<Page> {
        const BATCH_SIZE: usize = 64;
        let mut scan = before;
        let mut items = Vec::with_capacity(limit);
        let mut last = None;
        for _ in 0..CANDIDATE_LIMIT / BATCH_SIZE {
            let rows = self.page_rows(scan, BATCH_SIZE).await?;
            let exhausted = rows.len() < BATCH_SIZE;
            scan = rows.last().map(row_key).transpose()?;
            let samples = self.decode(rows)?;
            let eligibility = self.eligibility(&samples).await?;
            let facts = samples
                .iter()
                .zip(eligibility)
                .map(|(sample, state)| sample.public(state))
                .collect::<ReadResult<Vec<_>>>()?;
            for item in ordered_items(
                self.domain.app,
                Ok(PublicSnapshot {
                    app: self.domain.app,
                    as_of: self.at,
                    publications: &facts,
                }),
            )? {
                if items.len() == limit {
                    return Ok(Page {
                        as_of_ms: self.at.ms(),
                        items,
                        next: last,
                    });
                }
                last = Some(Boundary {
                    domain: self.domain,
                    key: item.order_key(),
                });
                items.push(serialize(item)?);
            }
            if exhausted {
                return Ok(Page {
                    as_of_ms: self.at.ms(),
                    items,
                    next: None,
                });
            }
        }
        Err(ReadError::Unavailable)
    }

    async fn compare(&self, target: &Summary, round: Round<'_>) -> ReadResult<Comparison> {
        let (node, method) = target.node_method();
        let [max_download_bps, max_upload_bps, max_latency_ms] = self
            .authority
            .comparison(&self.tx, self.domain, self.at, (node, method))
            .await?
            .ok_or(ReadError::InvalidComparison)?;
        let registration = ComparisonRegistration {
            app: self.domain.app,
            node_id: node,
            method_id: method,
            max_download_bps,
            max_upload_bps,
            max_latency_ms,
        };
        let result_id = match round {
            Round::KnownLocal => None,
            Round::Unresolved => return Err(ReadError::Unavailable),
            Round::Key(key) => Some(self.bound_result(key, target.digest()).await?),
        };
        // 两表的口径形状和复合外键防止公开材料单方改标；其余事实仍逐条严格核验。
        let rows = self
            .tx
            .query_all_raw(cohort_query(self.domain, (node, method), self.at)?)
            .await
            .map_err(unavailable)?;
        if rows.len() > CANDIDATE_LIMIT {
            return Err(ReadError::Unavailable);
        }
        let samples = self.decode(rows)?;
        if samples.iter().any(|sample| {
            let (_, _, sample_node, sample_method, _) = sample.fact.registration_scope();
            (sample_node, sample_method) != (node, method)
        }) {
            return Err(ReadError::Unavailable);
        }
        self.aggregate(target, registration, result_id, &samples)
            .await
    }

    async fn aggregate(
        &self,
        target: &Summary,
        registration: ComparisonRegistration<'_>,
        result_id: Option<Uuid>,
        samples: &[CurrentSample],
    ) -> ReadResult<Comparison> {
        let eligibility = self.eligibility(samples).await?;
        let mut exclude = None;
        let mut facts = Vec::with_capacity(samples.len());
        for (sample, state) in samples.iter().zip(eligibility) {
            let public = sample.public(state)?;
            if matches!(state, Eligibility::Current) && Some(sample.result_id) == result_id {
                exclude = Some(public.publication_id);
            }
            facts.push(public);
        }
        let exclusion = exclude.map_or(
            SameRoundExclusion::ConfirmedNoCurrentSample,
            SameRoundExclusion::CurrentSample,
        );
        compare(
            self.domain.app,
            target,
            Ok(ComparisonSnapshot {
                public: PublicSnapshot {
                    app: self.domain.app,
                    as_of: self.at,
                    publications: &facts,
                },
                registration: Some(registration),
                exclusion,
            }),
        )
    }

    async fn bound_result(&self, key: &str, digest: SummaryDigest) -> ReadResult<Uuid> {
        let key = super::super::scope::canonical_v4(key).ok_or(ReadError::InvalidComparison)?;
        let row = self
            .tx
            .query_one_raw(sql!(
                "SELECT result_id, summary_digest FROM precision_speed_private_rounds
            WHERE deployment_id=$1 AND app_id=$2 AND comparison_key=$3
                AND deleted_at_ms IS NULL AND retained_until_ms > $4",
                self.domain.deployment,
                self.domain.app.as_uuid(),
                key,
                signed(self.at.ms())?
            ))
            .await
            .map_err(unavailable)?
            .ok_or(ReadError::InvalidComparison)?;
        let bound: Vec<u8> = row.try_get("", "summary_digest").map_err(unavailable)?;
        if bound.as_slice() != digest.bytes() {
            return Err(ReadError::InvalidComparison);
        }
        row.try_get("", "result_id").map_err(unavailable)
    }
}

fn cohort_query(
    domain: Domain,
    (node, method): (&str, &str),
    at: TransactionTime,
) -> ReadResult<Statement> {
    // 这里取的是「同口径最近的 N 条样本」，排序只决定 LIMIT 选哪几条，与榜单名次无关；
    // 百分位只统计低于目标的行数，样本顺序不参与计算，按下行重排反而会换掉样本集。
    Ok(sql!(
        "SELECT p.generation, p.publication_id, p.source_revision, p.material,
                p.completed_at_ms, p.published_at_ms, r.private_revision, r.summary_digest,
                r.deleted_at_ms, r.retained_until_ms, p.result_id
            FROM (
                SELECT deployment_id, app_id, result_id, generation, publication_id, source_revision,
                    material, completed_at_ms, published_at_ms
                FROM precision_speed_public_results
                WHERE deployment_id=$1 AND app_id=$2 AND sample_node=$3 AND sample_method=$4
                    AND publication_id IS NOT NULL AND completed_at_ms > $5
                ORDER BY completed_at_ms DESC, published_at_ms DESC, publication_id DESC LIMIT $6
            ) p LEFT JOIN LATERAL (
                SELECT private_revision, summary_digest, deleted_at_ms, retained_until_ms
                FROM precision_speed_private_rounds
                WHERE (deployment_id, app_id, result_id) = (p.deployment_id, p.app_id, p.result_id)
                LIMIT 1
            ) r ON TRUE",
        domain.deployment,
        domain.app.as_uuid(),
        node,
        method,
        signed(at.ms())? - signed(PUBLIC_WINDOW_MS)?,
        i64::try_from(CANDIDATE_LIMIT + 1).map_err(unavailable)?
    ))
}

struct CurrentSample {
    result_id: Uuid,
    fact: publication::CurrentFact,
}

impl CurrentSample {
    fn public(
        &self,
        eligibility: Eligibility,
    ) -> ReadResult<super::super::public_projection::PublicationFact<'_>> {
        let qualified = match eligibility {
            Eligibility::Current => true,
            Eligibility::Ended => false,
            Eligibility::Unknown => return Err(ReadError::Unavailable),
        };
        self.fact.fact(Ok(qualified)).map_err(unavailable)
    }
}

fn row_key(row: &QueryResult) -> ReadResult<OrderKey> {
    let time = |column| ms(row.try_get("", column).map_err(unavailable)?).map_err(unavailable);
    Ok((
        time("download_bps")?,
        time("completed_at_ms")?,
        time("published_at_ms")?,
        row.try_get("", "publication_id").map_err(unavailable)?,
    ))
}

fn signed(value: u64) -> ReadResult<i64> {
    number(value).map_err(unavailable)
}

fn serialize(item: impl Serialize) -> ReadResult<serde_json::Value> {
    serde_json::to_value(item).map_err(unavailable)
}

pub(crate) async fn leaderboard(
    db: &DatabaseConnection,
    authority: &impl ReadAuthority,
    domain: Domain,
    boundary: Option<Boundary>,
    limit: usize,
) -> ReadResult<Page> {
    if !(1..=MAX_PAGE_SIZE).contains(&limit) || boundary.is_some_and(|b| b.domain != domain) {
        return Err(ReadError::Unavailable);
    }
    bounded(async {
        let snapshot = Snapshot::begin(db, domain, authority).await?;
        let result = snapshot.page(boundary.map(|b| b.key), limit).await;
        snapshot.finish(result).await
    })
    .await
}

pub(crate) async fn anonymous_comparison(
    db: &DatabaseConnection,
    authority: &impl ReadAuthority,
    domain: Domain,
    target: &Summary,
    round: Round<'_>,
) -> ReadResult<Comparison> {
    bounded(async {
        let snapshot = Snapshot::begin(db, domain, authority).await?;
        let result = snapshot.compare(target, round).await;
        snapshot.finish(result).await
    })
    .await
}

pub(crate) async fn bounded<T>(read: impl Future<Output = ReadResult<T>>) -> ReadResult<T> {
    tokio::time::timeout(READ_BUDGET, read)
        .await
        .map_err(unavailable)?
}

#[cfg(test)]
#[path = "public_read_tests.rs"]
mod tests;
