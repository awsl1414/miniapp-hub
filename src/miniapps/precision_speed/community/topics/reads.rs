pub(crate) mod sql;

use std::collections::{HashMap, HashSet};

use sea_orm::{
    AccessMode, ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbErr, FromQueryResult,
    IsolationLevel, TransactionTrait, prelude::Uuid,
};

use crate::platform::applications::AppId;

use super::{NameError, normalize_query};

const CONTAINS_BUDGET: usize = 400;
const MAX_SEARCH: usize = 20;
pub(crate) const MAX_PAGE: usize = 50;
const MAX_TIME: i64 = 9_007_199_254_740_991;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ReadError {
    #[error("话题搜索词无效")]
    Query(NameError),
    #[error("话题读取数量超出范围")]
    Limit,
    #[error("话题翻页位置无效")]
    Position,
    #[error("当前应用中没有该话题")]
    UnknownTopic,
    #[error("无法在候选预算内确认包含匹配结果")]
    SearchBudget,
    #[error("话题数据库读取失败")]
    Db(#[from] DbErr),
}

#[derive(Debug, FromQueryResult, PartialEq, Eq)]
pub(crate) struct PublicTopic {
    pub(crate) topic_id: Uuid,
    pub(crate) name: String,
    pub(crate) public_post_count: i64,
}

#[derive(Debug)]
pub(crate) struct SearchResult {
    pub(crate) items: Vec<PublicTopic>,
    pub(crate) exact_topic_id: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Position {
    pub(crate) published_at_ms: i64,
    pub(crate) post_id: Uuid,
}

#[derive(Clone, Copy, Debug, FromQueryResult, PartialEq, Eq, Hash)]
pub(crate) struct PublicPostKey {
    pub(crate) post_id: Uuid,
    pub(crate) revision: i64,
    pub(crate) published_at_ms: i64,
}

impl PublicPostKey {
    fn position(self) -> Position {
        Position {
            published_at_ms: self.published_at_ms,
            post_id: self.post_id,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct PostTopics(Vec<PublicTopic>);

impl PostTopics {
    pub(crate) fn summary(&self) -> (&[PublicTopic], usize) {
        let shown = self.0.len().min(2);
        (&self.0[..shown], self.0.len() - shown)
    }

    pub(crate) fn detail(&self) -> &[PublicTopic] {
        &self.0
    }

    pub(crate) fn into_summary(mut self) -> (Vec<PublicTopic>, usize) {
        let (shown, remaining) = self.summary();
        self.0.truncate(shown.len());
        (self.0, remaining)
    }

    pub(crate) fn into_detail(self) -> Vec<PublicTopic> {
        self.0
    }
}

#[derive(Debug)]
pub(crate) struct TopicPage {
    pub(crate) topic: PublicTopic,
    pub(crate) posts: Vec<(PublicPostKey, PostTopics)>,
    pub(crate) next: Option<Position>,
}

/// 同一页的父帖、标签及 posts 投影依赖必须用同一个快照；每次翻页重新建立快照。
/// 组合层传入可信应用与已验的翻页边界，并用既有受众规则和游标签名生成最终响应。
pub(crate) struct ReadSnapshot {
    tx: DatabaseTransaction,
    app: AppId,
}

impl ReadSnapshot {
    pub(crate) async fn begin(db: &DatabaseConnection, app: AppId) -> Result<Self, ReadError> {
        Ok(Self {
            tx: db
                .begin_with_config(
                    Some(IsolationLevel::RepeatableRead),
                    Some(AccessMode::ReadOnly),
                )
                .await?,
            app,
        })
    }

    pub(crate) const fn app(&self) -> AppId {
        self.app
    }

    pub(crate) fn connection(&self) -> &DatabaseTransaction {
        &self.tx
    }

    pub(crate) async fn finish(self) -> Result<(), ReadError> {
        Ok(self.tx.commit().await?)
    }

    pub(crate) async fn topic_page(
        &self,
        topic_id: Uuid,
        as_of_ms: i64,
        after: Option<Position>,
        limit: usize,
    ) -> Result<TopicPage, ReadError> {
        if !(1..=MAX_PAGE).contains(&limit) {
            return Err(ReadError::Limit);
        }
        if !(0..=MAX_TIME).contains(&as_of_ms)
            || after.is_some_and(|pos| !(0..=as_of_ms).contains(&pos.published_at_ms))
        {
            return Err(ReadError::Position);
        }
        let topic = self
            .tx
            .query_one_raw(sql::head(self.app, topic_id))
            .await?
            .map(|row| PublicTopic::from_query_result(&row, ""))
            .transpose()?
            .ok_or(ReadError::UnknownTopic)?;
        let mut page = TopicPage {
            topic,
            posts: Vec::new(),
            next: None,
        };
        // 计数是目录摘要；只有当前快照的关联及父帖能判定本页是否为空。
        let budget = limit * 5;
        let candidates = PublicPostKey::find_by_statement(sql::candidates(
            self.app,
            topic_id,
            as_of_ms,
            after,
            (budget + 1) as i64,
        ))
        .all(&self.tx)
        .await?;
        let verified = self
            .verify(&candidates[..candidates.len().min(budget)])
            .await?;
        let mut selected = Vec::with_capacity(limit);
        let mut scanned = 0;
        for key in candidates.iter().take(budget) {
            scanned += 1;
            if verified.contains(key) {
                selected.push(*key);
                if selected.len() == limit {
                    break;
                }
            }
        }
        // 锚点沿候选推进而不是沿可见项推进，否则一整页陈旧关联会卡住翻页。
        if scanned < candidates.len() {
            page.next = Some(candidates[scanned - 1].position());
        }
        let mut labels = self.labels(&selected).await?;
        page.posts = selected
            .into_iter()
            .map(|key| (key, labels.remove(&key).unwrap_or_default()))
            .collect();
        Ok(page)
    }

    /// 供普通公开列表/详情批量挂载：未确认当前公开的键不返回，已确认的旧帖可以没有标签。
    pub(crate) async fn public_topics(
        &self,
        keys: &[PublicPostKey],
    ) -> Result<HashMap<PublicPostKey, PostTopics>, ReadError> {
        if keys.len() > MAX_PAGE {
            return Err(ReadError::Limit);
        }
        let verified = self.verify(keys).await?.into_iter().collect::<Vec<_>>();
        let mut labels = self.labels(&verified).await?;
        for key in verified {
            labels.entry(key).or_default();
        }
        Ok(labels)
    }

    async fn verify(&self, keys: &[PublicPostKey]) -> Result<HashSet<PublicPostKey>, ReadError> {
        if keys.is_empty() {
            return Ok(Default::default());
        }
        Ok(
            PublicPostKey::find_by_statement(sql::verify(self.app, keys))
                .all(&self.tx)
                .await?
                .into_iter()
                .collect(),
        )
    }

    async fn labels(
        &self,
        keys: &[PublicPostKey],
    ) -> Result<HashMap<PublicPostKey, PostTopics>, ReadError> {
        let mut result = HashMap::<_, PostTopics>::new();
        if keys.is_empty() {
            return Ok(result);
        }
        for row in self.tx.query_all_raw(sql::labels(self.app, keys)).await? {
            let key = PublicPostKey::from_query_result(&row, "")?;
            result
                .entry(key)
                .or_default()
                .0
                .push(PublicTopic::from_query_result(&row, "")?);
        }
        Ok(result)
    }
}

#[derive(FromQueryResult)]
struct NamedTopic {
    normalized_name: String,
    #[sea_orm(nested)]
    topic: PublicTopic,
}

pub(crate) async fn search(
    db: &DatabaseConnection,
    app: AppId,
    query: &str,
    limit: usize,
) -> Result<SearchResult, ReadError> {
    if !(1..=MAX_SEARCH).contains(&limit) {
        return Err(ReadError::Limit);
    }
    let normalized = normalize_query(query).map_err(ReadError::Query)?;
    let Some(name) = normalized else {
        return Ok(SearchResult {
            items: PublicTopic::find_by_statement(sql::recent(app, limit as i64))
                .all(db)
                .await?,
            exact_topic_id: None,
        });
    };
    let key = name.key;
    let upper = prefix_end(&key).ok_or(ReadError::Query(NameError::Characters))?;
    let snapshot = ReadSnapshot::begin(db, app).await?;
    let mut result = SearchResult {
        items: Vec::with_capacity(limit),
        exact_topic_id: None,
    };
    for row in NamedTopic::find_by_statement(sql::prefix(app, &key, &upper, limit as i64))
        .all(snapshot.connection())
        .await?
    {
        if row.normalized_name == key {
            result.exact_topic_id = Some(row.topic.topic_id);
        }
        result.items.push(row.topic);
    }
    if result.items.len() < limit {
        let mut left = CONTAINS_BUDGET;
        // 分开读取前缀区间两侧，避免在 LIMIT 前过滤包含词而扫描整个目录。
        for (bound, before) in [(&key, true), (&upper, false)] {
            let rows =
                NamedTopic::find_by_statement(sql::probe(app, bound, before, (left + 1) as i64))
                    .all(snapshot.connection())
                    .await?;
            let fetched = rows.len();
            for (index, row) in rows.into_iter().enumerate() {
                if index == left {
                    return Err(ReadError::SearchBudget);
                }
                if row.normalized_name.contains(&key) {
                    result.items.push(row.topic);
                    if result.items.len() == limit {
                        break;
                    }
                }
            }
            if result.items.len() == limit {
                break;
            }
            left -= fetched;
        }
    }
    snapshot.finish().await?;
    Ok(result)
}

fn prefix_end(key: &str) -> Option<String> {
    // UTF-8 的标量顺序与 C 排序一致，规范键末尾不可能是 U+10FFFF。
    let mut end = key.to_owned();
    let last = end.pop()?;
    let next = if last == '\u{d7ff}' {
        '\u{e000}'
    } else {
        char::from_u32(u32::from(last) + 1)?
    };
    end.push(next);
    Some(end)
}
