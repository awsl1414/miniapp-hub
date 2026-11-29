use std::{cmp::Reverse, collections::HashSet};

use reqwest::Url;
use serde::Serialize;

use super::{CatalogNode, EligibleNode, SOURCE, SnapshotVersion};
use crate::miniapps::precision_speed::ip_region::{
    Operator, RegionHint, normalize_city, normalize_province,
};

const MAX_CANDIDATES: usize = 3;
// 与三个受限 URL 一起计入 C1 的 16 KiB JSON 接收预算（含转义）。
const MAX_PUBLIC_ID_BYTES: usize = 256;
const MAX_CITY_BYTES: usize = 192;

#[derive(Debug, Eq, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CandidateSnapshot {
    pub snapshot_version: String,
    #[schema(min_items = 1, max_items = 3)]
    pub candidates: Vec<Candidate>,
}

#[derive(Debug, Eq, PartialEq, Serialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    pub id: String,
    #[schema(required = true)]
    pub operator: Option<String>,
    #[schema(required = true)]
    pub province: Option<String>,
    #[schema(required = true)]
    pub city: Option<String>,
    pub ping_url: String,
    pub download_url: String,
    pub upload_url: String,
}

#[derive(Default)]
struct Region<'a> {
    province: Option<&'a str>,
    city: Option<&'a str>,
    operator: Option<Operator>,
}

impl<'a> Region<'a> {
    fn from_node(node: &'a CatalogNode) -> Self {
        Self {
            province: node.province.as_deref().and_then(normalize_province),
            city: node.city.as_deref().and_then(normalize_city),
            operator: node.operator.as_deref().and_then(Operator::from_name),
        }
    }

    fn geography(&self, hint: &Self) -> u8 {
        let same_province = hint.province.is_some() && self.province == hint.province;
        let same_city = hint.city.is_some()
            && self.city == hint.city
            && (hint.province.is_none() || same_province);
        2 * u8::from(same_city) + u8::from(same_province)
    }

    fn is_generic(&self) -> bool {
        self.province.is_none() && self.city.is_none() && self.operator.is_none()
    }
}

struct Ranked<'a> {
    row: EligibleNode<'a>,
    region: Region<'a>,
    probe: Url,
}

impl<'a> Ranked<'a> {
    fn new(row: EligibleNode<'a>) -> Option<Self> {
        if row.node_id.len() > MAX_PUBLIC_ID_BYTES {
            return None;
        }
        let probe = Url::parse(&row.node.urls.ping_url).ok()?;
        // C1 校验原始 authority 的端口拼写，不能用 URL 解析器的规范化结果替代这项校验。
        let host = probe.domain()?;
        if !host
            .rsplit_once('.')?
            .1
            .starts_with(|c: char| c.is_ascii_alphabetic())
        {
            return None;
        }
        for (raw, path) in [
            (&row.node.urls.ping_url, "/hello"),
            (&row.node.urls.download_url, "/download"),
            (&row.node.urls.upload_url, "/upload"),
        ] {
            let authority = raw.strip_suffix(path)?.strip_prefix("https://")?;
            if authority
                .rsplit_once(':')
                .is_some_and(|(_, port)| port.starts_with('0'))
            {
                return None;
            }
        }
        Some(Self {
            region: Region::from_node(row.node),
            row,
            probe,
        })
    }

    fn project(self) -> Candidate {
        let node = self.row.node;
        Candidate {
            id: format!("{SOURCE}:{}", self.row.node_id),
            operator: self
                .region
                .operator
                .and(node.operator.as_deref())
                .map(str::trim)
                .map(str::to_owned),
            province: self.region.province.map(str::to_owned),
            city: self
                .region
                .city
                .filter(|city| city.len() <= MAX_CITY_BYTES)
                .map(str::to_owned),
            ping_url: node.urls.ping_url.clone(),
            download_url: node.urls.download_url.clone(),
            upload_url: node.urls.upload_url.clone(),
        }
    }
}

impl CandidateSnapshot {
    pub(crate) fn select<'a>(
        version: SnapshotVersion,
        eligible: impl IntoIterator<Item = EligibleNode<'a>>,
        hint: Option<&RegionHint>,
    ) -> Option<Self> {
        let hint = hint.map_or_else(Region::default, |hint| Region {
            province: hint.province.as_deref().and_then(normalize_province),
            city: hint.city.as_deref().and_then(normalize_city),
            operator: hint.operator,
        });
        let mut ranked: Vec<_> = eligible.into_iter().filter_map(Ranked::new).collect();
        ranked.sort_unstable_by(|a, b| {
            let matches = |x: &Ranked<'_>| {
                (
                    hint.operator.is_some() && hint.operator == x.region.operator,
                    x.region.geography(&hint),
                )
            };
            let rate_cmp = (a.row.successful_probes * b.row.total_probes)
                .cmp(&(b.row.successful_probes * a.row.total_probes));
            matches(b)
                .cmp(&matches(a))
                .then(rate_cmp.reverse())
                .then(a.row.latency_ms.cmp(&b.row.latency_ms))
                .then(a.row.node_id.cmp(&b.row.node_id))
        });
        let mut probes = HashSet::new();
        ranked.retain(|entry| probes.insert(entry.probe.clone()));
        if ranked.is_empty() {
            return None;
        }
        let mut selected = Vec::<Ranked<'_>>::new();
        while !ranked.is_empty() && selected.len() < MAX_CANDIDATES {
            let index = if hint.is_generic() {
                let novelty = |candidate: &Ranked<'_>| {
                    let r = &candidate.region;
                    let new_operator = r.operator.is_some()
                        && selected
                            .iter()
                            .all(|entry| entry.region.operator != r.operator);
                    let new_region = (r.province.is_some() || r.city.is_some())
                        && selected.iter().all(|entry| {
                            (entry.region.province, entry.region.city) != (r.province, r.city)
                        });
                    (new_operator, new_region)
                };
                if selected.is_empty() {
                    0
                } else {
                    ranked
                        .iter()
                        .enumerate()
                        .max_by_key(|(i, entry)| (novelty(entry), Reverse(*i)))
                        .map_or(0, |(i, _)| i)
                }
            } else if selected.len() == MAX_CANDIDATES - 1
                && hint.operator.is_some()
                && selected.iter().all(|entry| {
                    entry.region.operator.is_none() || entry.region.operator == hint.operator
                })
            {
                ranked
                    .iter()
                    .position(|entry| {
                        entry.region.operator.is_some() && entry.region.operator != hint.operator
                    })
                    .unwrap_or(0)
            } else {
                0
            };
            selected.push(ranked.remove(index));
        }
        Some(Self {
            snapshot_version: version.to_string(),
            candidates: selected.into_iter().map(Ranked::project).collect(),
        })
    }
}
