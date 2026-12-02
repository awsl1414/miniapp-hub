use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as BASE64};
use sea_orm::prelude::Uuid;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::super::policy::{Error, Result};
use super::submission::Category;
use crate::dtos::precision_speed_community::CursorPage;

/// 快照有效期；超过后沿用旧快照翻页会漏掉太多内容，改为从头读。
const TTL_MS: i64 = 30 * 60 * 1000;

/// 令牌长度上限；正常令牌约百字节，先按长度拒绝超长输入再解码。
const MAX_TOKEN_LEN: usize = 512;

/// 列表作用域：游标只续翻签发它的那个列表。
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum PageScope {
    Feed(Option<Category>),
    Replies(Uuid),
    Mine,
    Reports(Option<crate::dtos::precision_speed_community::moderation::ReportState>),
    #[allow(dead_code, reason = "等待 B2 只读入口组合")]
    Topic(Uuid),
}

#[derive(Clone, Copy, Deserialize, Serialize)]
pub(crate) struct Position(pub(crate) i64, pub(crate) Uuid);

/// 社区列表位置：页快照时间，以及上一页最后一行的位置。
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    as_of_ms: i64,
    position: Position,
}

/// 游标编解码：把作用域和上一页最后位置放进不透明令牌，不签名。
///
/// 权限不由游标保证——本人数据按 `owner_id` 过滤，举报列表靠 `Maintainer::require_in`，
/// 其余列表本来就只按 `app_id` 公开；伪造游标最多让调用方在自己的可见范围内换个起点。
/// 保留 `scope` 只为正确翻页：拿 A 列表的游标翻 B 列表会错页且难以排查。
#[derive(Deserialize, Serialize)]
pub(crate) struct Cursor<S, P> {
    pub(crate) scope: S,
    pub(crate) after: P,
}

/// 游标编解码失败；社区与成绩各自映射到自己的 422 类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CursorError {
    /// 令牌超长、Base64 或 JSON 损坏，或作用域与当前列表不符。
    Invalid,
    /// 负载无法序列化：游标类型定义有误，与调用方输入无关。
    Unencodable,
}

impl From<CursorError> for Error {
    fn from(value: CursorError) -> Self {
        match value {
            CursorError::Invalid => Self::CursorInvalid,
            CursorError::Unencodable => Self::Storage,
        }
    }
}

impl<S, P> Cursor<S, P>
where
    S: Serialize,
    P: Serialize,
{
    pub(crate) fn encode(&self) -> std::result::Result<String, CursorError> {
        let payload = serde_json::to_vec(self).map_err(|_| CursorError::Unencodable)?;
        Ok(BASE64.encode(payload))
    }
}

impl<S, P> Cursor<S, P>
where
    S: Serialize + DeserializeOwned,
    P: DeserializeOwned,
{
    pub(crate) fn decode(token: &str, scope: &S) -> std::result::Result<Self, CursorError> {
        if token.len() > MAX_TOKEN_LEN {
            return Err(CursorError::Invalid);
        }
        let payload = BASE64.decode(token).map_err(|_| CursorError::Invalid)?;
        let cursor: Self = serde_json::from_slice(&payload).map_err(|_| CursorError::Invalid)?;
        // 作用域按序列化形态比较，payload 结构可以随列表演进而不必同步维护比较逻辑。
        let expected = serde_json::to_value(scope).map_err(|_| CursorError::Unencodable)?;
        let actual = serde_json::to_value(&cursor.scope).map_err(|_| CursorError::Unencodable)?;
        if actual != expected {
            return Err(CursorError::Invalid);
        }
        Ok(cursor)
    }
}

pub(crate) struct Scan {
    scope: PageScope,
    pub(crate) as_of_ms: i64,
    pub(crate) after: Option<Position>,
    limit: usize,
}

impl PageScope {
    /// 开始一页扫描：无游标时以 `now` 为新快照，有游标时沿用它的快照时间与位置。
    pub(crate) fn scan(self, now: i64, limit: usize, cursor: Option<&str>) -> Result<Scan> {
        let previous = cursor.map(|token| self.decode(token, now)).transpose()?;
        Ok(Scan {
            scope: self,
            as_of_ms: previous.map_or(now, |snapshot| snapshot.as_of_ms),
            after: previous.map(|snapshot| snapshot.position),
            limit,
        })
    }

    fn decode(self, token: &str, now: i64) -> Result<Snapshot> {
        let snapshot = Cursor::<Self, Snapshot>::decode(token, &self)?.after;
        if !(0..=now).contains(&snapshot.as_of_ms)
            || now - snapshot.as_of_ms >= TTL_MS
            || !(0..=snapshot.as_of_ms).contains(&snapshot.position.0)
        {
            return Err(Error::CursorInvalid);
        }
        Ok(snapshot)
    }
}

impl Scan {
    pub(super) const fn limit(&self) -> usize {
        self.limit
    }

    pub(crate) fn fetch_limit(&self) -> u64 {
        (self.limit() * 5 + 1) as u64
    }

    pub(super) fn finish<T>(self, items: Vec<T>, next: Option<Position>) -> Result<CursorPage<T>> {
        let next_cursor = next
            .map(|position| {
                Cursor {
                    scope: self.scope,
                    after: Snapshot {
                        as_of_ms: self.as_of_ms,
                        position,
                    },
                }
                .encode()
                .map_err(Error::from)
            })
            .transpose()?;
        Ok(CursorPage {
            items,
            next_cursor,
            as_of_ms: self.as_of_ms,
        })
    }

    pub(crate) fn page<T, R>(
        self,
        candidates: Vec<R>,
        project: impl Fn(R) -> Result<(Position, Option<T>)>,
    ) -> Result<CursorPage<T>> {
        let mut remaining = candidates.into_iter();
        let mut items = Vec::with_capacity(self.limit);
        let mut last_scanned = None;
        for candidate in remaining.by_ref().take(self.limit * 5) {
            let (position, visible) = project(candidate)?;
            last_scanned = Some(position);
            if let Some(item) = visible {
                items.push(item);
                if items.len() == self.limit {
                    break;
                }
            }
        }
        let next = remaining.next().and(last_scanned);
        self.finish(items, next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_page_resumes_at_last_scan_and_binds_scope() {
        let scope = PageScope::Feed(Some(Category::NetworkExperience));
        let scan = scope.scan(100, 1, None).unwrap();
        let tuples = (1..=6)
            .map(|id| Position(100, Uuid::from_u128(id)))
            .collect();
        let page = scan.page(tuples, |pos| Ok((pos, None::<()>))).unwrap();
        assert!(page.items.is_empty());
        let cursor = page.next_cursor.as_deref();
        let scan = scope.scan(101, 1, cursor).unwrap();
        assert_eq!(scan.as_of_ms, 100);
        assert_eq!(scan.after.unwrap().1, Uuid::from_u128(5));
        assert!(scope.scan(100 + TTL_MS, 1, cursor).is_err());
        assert!(
            PageScope::Feed(Some(Category::BroadbandPlan))
                .scan(101, 1, cursor)
                .is_err()
        );
        assert!(
            PageScope::Replies(Uuid::from_u128(1))
                .scan(101, 1, cursor)
                .is_err()
        );
        assert!(PageScope::Mine.scan(101, 1, cursor).is_err());
        let tampered = format!("{}a", cursor.unwrap());
        assert!(scope.scan(101, 1, Some(&tampered)).is_err());
    }

    /// 不签名：任何人都能读回原样令牌，改一个字段也不会被拒，只有作用域不符才拒。
    #[test]
    fn cursor_is_plain_json_not_signed() {
        let scope = PageScope::Mine;
        let token = Cursor {
            scope,
            after: Snapshot {
                as_of_ms: 1_000,
                position: Position(900, Uuid::from_u128(7)),
            },
        }
        .encode()
        .unwrap();
        let payload = BASE64.decode(token.as_bytes()).unwrap();
        let decoded: serde_json::Value = serde_json::from_slice(&payload).unwrap();
        assert_eq!(decoded["scope"], serde_json::json!("mine"));
        assert_eq!(decoded["after"]["asOfMs"], serde_json::json!(1_000));
        let scan = scope.scan(1_001, 1, Some(&token)).unwrap();
        assert_eq!(scan.as_of_ms, 1_000);
        assert_eq!(scan.after.unwrap().0, 900);
    }
}
