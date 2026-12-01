use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as BASE64};
use hmac::{Hmac, KeyInit, Mac};
use sea_orm::prelude::Uuid;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use super::super::policy::{Error, Result, Viewer};
use super::submission::Category;
use crate::dtos::precision_speed_community::Page;

const TTL_MS: i64 = 30 * 60 * 1000;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum PageScope {
    Feed(Option<Category>),
    Replies(Uuid),
    Mine,
    Reports(Option<crate::dtos::precision_speed_community::moderation::ReportState>),
    #[allow(dead_code, reason = "等待 B2 只读入口组合")]
    Topic(Uuid),
}

#[derive(Clone)]
pub(crate) struct CursorKey([u8; 32]);

#[derive(Clone, Copy, Deserialize, Serialize)]
pub(crate) struct Position(pub(crate) i64, pub(crate) Uuid);

#[derive(Deserialize, Serialize)]
struct Cursor {
    scope: String,
    as_of_ms: i64,
    after: Position,
}

pub(crate) struct Scan<'a> {
    key: &'a CursorKey,
    scope: String,
    pub(crate) as_of_ms: i64,
    pub(crate) after: Option<Position>,
    limit: usize,
}

impl CursorKey {
    pub(crate) const fn new(key: [u8; 32]) -> Self {
        Self(key)
    }

    pub(crate) fn scan(
        &self,
        scope: PageScope,
        viewer: Viewer,
        now: i64,
        limit: usize,
        cursor: Option<&str>,
    ) -> Result<Scan<'_>> {
        let mut scope_mac = self.mac(b"community.viewer.v1")?;
        scope_mac.update(viewer.app.as_uuid().as_bytes());
        scope_mac.update(&serde_json::to_vec(&scope).map_err(|_| Error::Storage)?);
        if let Some(user) = viewer.user {
            scope_mac.update(user.as_bytes());
        }
        let scope = BASE64.encode(scope_mac.finalize().into_bytes());
        let previous = cursor
            .map(|token| self.decode(token, &scope, now))
            .transpose()?;
        Ok(Scan {
            key: self,
            scope,
            as_of_ms: previous.as_ref().map_or(now, |cursor| cursor.as_of_ms),
            after: previous.map(|cursor| cursor.after),
            limit,
        })
    }

    fn mac(&self, domain: &[u8]) -> Result<Hmac<Sha256>> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.0).map_err(|_| Error::Storage)?;
        mac.update(domain);
        mac.update(&[0]);
        Ok(mac)
    }

    fn decode(&self, token: &str, scope: &str, now: i64) -> Result<Cursor> {
        if token.len() > 512 {
            return Err(Error::CursorInvalid);
        }
        let (payload, signature) = token.split_once('.').ok_or(Error::CursorInvalid)?;
        let signature = BASE64.decode(signature).map_err(|_| Error::CursorInvalid)?;
        let mut mac = self.mac(b"community.cursor.v1")?;
        mac.update(payload.as_bytes());
        mac.verify_slice(&signature)
            .map_err(|_| Error::CursorInvalid)?;
        let payload = BASE64.decode(payload).map_err(|_| Error::CursorInvalid)?;
        let cursor: Cursor = serde_json::from_slice(&payload).map_err(|_| Error::CursorInvalid)?;
        if cursor.scope != scope
            || !(0..=now).contains(&cursor.as_of_ms)
            || now - cursor.as_of_ms >= TTL_MS
            || !(0..=cursor.as_of_ms).contains(&cursor.after.0)
        {
            return Err(Error::CursorInvalid);
        }
        Ok(cursor)
    }

    fn encode(&self, cursor: Cursor) -> Result<String> {
        let payload = BASE64.encode(serde_json::to_vec(&cursor).map_err(|_| Error::Storage)?);
        let mut mac = self.mac(b"community.cursor.v1")?;
        mac.update(payload.as_bytes());
        Ok(format!(
            "{payload}.{}",
            BASE64.encode(mac.finalize().into_bytes())
        ))
    }
}

impl Scan<'_> {
    pub(super) const fn limit(&self) -> usize {
        self.limit
    }

    pub(crate) fn fetch_limit(&self) -> u64 {
        (self.limit() * 5 + 1) as u64
    }

    pub(super) fn finish<T>(self, items: Vec<T>, next: Option<Position>) -> Result<Page<T>> {
        let next_cursor = next
            .map(|after| {
                self.key.encode(Cursor {
                    scope: self.scope,
                    as_of_ms: self.as_of_ms,
                    after,
                })
            })
            .transpose()?;
        Ok(Page {
            items,
            next_cursor,
            as_of_ms: self.as_of_ms,
        })
    }

    pub(crate) fn page<T, R>(
        self,
        candidates: Vec<R>,
        project: impl Fn(R) -> Result<(Position, Option<T>)>,
    ) -> Result<Page<T>> {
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
    use crate::platform::applications::AppId;

    #[test]
    fn empty_page_resumes_at_last_scan_and_binds_scope() {
        let key = CursorKey::new([7; 32]);
        let viewer = Viewer {
            app: AppId::new(Uuid::from_u128(1)).unwrap(),
            user: None,
        };
        let scope = PageScope::Feed(Some(Category::NetworkExperience));
        let scan = key.scan(scope, viewer, 100, 1, None).unwrap();
        let tuples = (1..=6)
            .map(|id| Position(100, Uuid::from_u128(id)))
            .collect();
        let page = scan.page(tuples, |pos| Ok((pos, None::<()>))).unwrap();
        assert!(page.items.is_empty());
        let cursor = page.next_cursor.as_deref();
        let scan = key.scan(scope, viewer, 101, 1, cursor).unwrap();
        assert_eq!(scan.as_of_ms, 100);
        assert_eq!(scan.after.unwrap().1, Uuid::from_u128(5));
        assert!(key.scan(scope, viewer, 100 + TTL_MS, 1, cursor).is_err());
        assert!(
            key.scan(
                PageScope::Feed(Some(Category::BroadbandPlan)),
                viewer,
                101,
                1,
                cursor
            )
            .is_err()
        );
        assert!(
            key.scan(
                PageScope::Replies(Uuid::from_u128(1)),
                viewer,
                101,
                1,
                cursor
            )
            .is_err()
        );
        assert!(
            key.scan(
                scope,
                Viewer {
                    user: Some(Uuid::from_u128(2)),
                    ..viewer
                },
                101,
                1,
                cursor
            )
            .is_err()
        );
        let tampered = format!("{}a", cursor.unwrap());
        assert!(key.scan(scope, viewer, 101, 1, Some(&tampered)).is_err());
    }
}
