use std::{cmp::Reverse, collections::HashSet};

use sea_orm::prelude::Uuid;
use serde::Serialize;

use crate::platform::applications::AppId;

use super::{
    scope::TransactionTime,
    summary::{MAX_SAFE, Summary},
};

pub(crate) const PUBLIC_WINDOW_MS: u64 = 168 * 60 * 60 * 1_000;
const MIN_SAMPLE_COUNT: u64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadError {
    InvalidComparison,
    Unavailable,
}

pub(crate) enum PublicationState<'a> {
    Confirmed(ConfirmedPublication<'a>),
    Withdrawn,
    PrivateDeleted,
    QualificationEnded,
}

pub(crate) struct ConfirmedPublication<'a> {
    pub summary: &'a Summary,
    pub node_label: &'a str,
    pub published_at_ms: u64,
    pub retained_until_ms: u64,
}

// 只接收可信读事务中成绩榜单的事实；同意私存、候选登记和社区快照均不构成公开事实。
pub(crate) struct PublicationFact<'a> {
    pub app: AppId,
    pub publication_id: Uuid,
    pub state: PublicationState<'a>,
}

// 时钟及所需范围的完整读取必须来自同一事务快照；缺行只有在读取成功时才能解释为空。
pub(crate) struct PublicSnapshot<'a> {
    pub app: AppId,
    pub as_of: TransactionTime,
    pub publications: &'a [PublicationFact<'a>],
}

#[derive(Serialize)]
pub(crate) enum PublicSource {
    #[serde(rename = "userShare")]
    UserShare,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PublicItem<'a> {
    pub(crate) publication_id: Uuid,
    pub(crate) node_id: &'a str,
    pub(crate) node_label: &'a str,
    pub(crate) method_id: &'a str,
    pub(crate) completed_at_ms: u64,
    pub(crate) download_bps: u64,
    pub(crate) upload_bps: u64,
    pub(crate) latency_ms: u64,
    pub(crate) published_at_ms: u64,
    pub(crate) expires_at_ms: u64,
    pub(crate) source: PublicSource,
}

impl PublicItem<'_> {
    pub(crate) fn order_key(&self) -> (u64, u64, Uuid) {
        (
            self.completed_at_ms,
            self.published_at_ms,
            self.publication_id,
        )
    }
}

fn visible_publications<'a>(
    app: AppId,
    snapshot: PublicSnapshot<'a>,
) -> impl Iterator<Item = Result<(PublicItem<'a>, &'a Summary), ReadError>> {
    let now = snapshot.as_of.ms();
    let mut seen = HashSet::new();
    snapshot.publications.iter().filter_map(move |fact| {
        if fact.app != app {
            return None;
        }
        let id = fact.publication_id;
        if id.get_version_num() != 4 || id.as_bytes()[8] & 0xc0 != 0x80 || !seen.insert(id) {
            return Some(Err(ReadError::Unavailable));
        }
        let PublicationState::Confirmed(confirmed) = &fact.state else {
            return None;
        };
        let summary = confirmed.summary;
        let completed_at_ms = summary.completed_at_ms();
        let expires_at_ms = completed_at_ms + PUBLIC_WINDOW_MS;
        let published_at_ms = confirmed.published_at_ms;
        if expires_at_ms > MAX_SAFE
            || published_at_ms > now
            || published_at_ms >= expires_at_ms
            || confirmed.retained_until_ms > MAX_SAFE
            || confirmed.node_label.trim().is_empty()
        {
            return Some(Err(ReadError::Unavailable));
        }
        // 私有保留期可提前结束，但不会改变从完成时间计算的固定公开截止。
        if now >= expires_at_ms.min(confirmed.retained_until_ms) {
            return None;
        }
        let (node_id, method_id) = summary.node_method();
        let [download_bps, upload_bps, latency_ms] = summary.readings();
        Some(Ok((
            PublicItem {
                publication_id: id,
                node_id,
                node_label: confirmed.node_label,
                method_id,
                completed_at_ms,
                download_bps,
                upload_bps,
                latency_ms,
                published_at_ms,
                expires_at_ms,
                source: PublicSource::UserShare,
            },
            summary,
        )))
    })
}

pub(crate) fn ordered_items(
    app: AppId,
    snapshot: Result<PublicSnapshot<'_>, ReadError>,
) -> Result<Vec<PublicItem<'_>>, ReadError> {
    let snapshot = snapshot?;
    if snapshot.app != app {
        return Err(ReadError::Unavailable);
    }
    let mut items = visible_publications(app, snapshot)
        .map(|row| row.map(|(item, _)| item))
        .collect::<Result<Vec<_>, _>>()?;
    items.sort_unstable_by_key(|item| Reverse(item.order_key()));
    Ok(items)
}

pub(crate) struct ComparisonRegistration<'a> {
    pub(crate) app: AppId,
    pub(crate) node_id: &'a str,
    pub(crate) method_id: &'a str,
    pub(crate) max_download_bps: u64,
    pub(crate) max_upload_bps: u64,
    pub(crate) max_latency_ms: u64,
}

impl ComparisonRegistration<'_> {
    fn validate(&self, app: AppId, target: &Summary, now: u64) -> Result<(), ReadError> {
        let (node_id, method_id) = target.node_method();
        if (self.app, self.node_id, self.method_id) != (app, node_id, method_id)
            || !(1..=MAX_SAFE).contains(&self.max_download_bps)
            || !(1..=MAX_SAFE).contains(&self.max_upload_bps)
            || self.max_latency_ms > MAX_SAFE
        {
            return Err(ReadError::Unavailable);
        }
        let [download, upload, latency] = target.readings();
        if target.completed_at_ms() > now
            || now >= target.completed_at_ms() + PUBLIC_WINDOW_MS
            || download > self.max_download_bps
            || upload > self.max_upload_bps
            || latency > self.max_latency_ms
        {
            return Err(ReadError::InvalidComparison);
        }
        Ok(())
    }
}

pub(crate) enum SameRoundExclusion {
    ConfirmedNoCurrentSample,
    CurrentSample(Uuid),
    InvalidKey,
    Unresolved,
}

pub(crate) struct ComparisonSnapshot<'a> {
    pub public: PublicSnapshot<'a>,
    pub registration: Option<ComparisonRegistration<'a>>,
    // 同一快照先验证用途键与应用及不可变摘要的绑定，再解析本轮是否有当前样本。
    // 未带键本身不证明没有样本；原动作未确认且无法排除已公开时应保留 Unresolved。
    pub exclusion: SameRoundExclusion,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Comparison {
    pub(crate) as_of_ms: u64,
    pub(crate) sample_count: u64,
    pub(crate) download_percentile: Option<u64>,
    pub(crate) upload_percentile: Option<u64>,
}

pub(crate) fn compare(
    app: AppId,
    target: &Summary,
    snapshot: Result<ComparisonSnapshot<'_>, ReadError>,
) -> Result<Comparison, ReadError> {
    let ComparisonSnapshot {
        public,
        registration,
        exclusion,
    } = snapshot?;
    if public.app != app {
        return Err(ReadError::Unavailable);
    }
    let now = public.as_of.ms();
    registration
        .ok_or(ReadError::InvalidComparison)?
        .validate(app, target, now)?;
    let (node_id, method_id) = target.node_method();
    let [download, upload, _] = target.readings();
    let mut exclude_id = match exclusion {
        SameRoundExclusion::ConfirmedNoCurrentSample => None,
        SameRoundExclusion::CurrentSample(id) => Some(id),
        SameRoundExclusion::InvalidKey => return Err(ReadError::InvalidComparison),
        SameRoundExclusion::Unresolved => return Err(ReadError::Unavailable),
    };

    let (mut count, mut lower_download, mut lower_upload) = (0, 0, 0);
    for row in visible_publications(app, public) {
        let (item, summary) = row?;
        if Some(item.publication_id) == exclude_id {
            if summary != target {
                return Err(ReadError::Unavailable);
            }
            exclude_id = None;
        } else if (item.node_id, item.method_id) == (node_id, method_id) {
            count += 1;
            lower_download += u64::from(item.download_bps < download);
            lower_upload += u64::from(item.upload_bps < upload);
        }
    }
    if exclude_id.is_some() || count > MAX_SAFE {
        return Err(ReadError::Unavailable);
    }
    let percentile = |lower| (count >= MIN_SAMPLE_COUNT).then(|| 100 * lower / count);
    Ok(Comparison {
        as_of_ms: now,
        sample_count: count,
        download_percentile: percentile(lower_download),
        upload_percentile: percentile(lower_upload),
    })
}

#[cfg(test)]
mod tests;
