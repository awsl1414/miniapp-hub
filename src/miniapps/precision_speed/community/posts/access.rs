use sea_orm::prelude::Uuid;

use super::super::policy::{Author, Error, Result, Viewer};

pub(super) fn owned(viewer: Viewer, app: Uuid, owner: Uuid) -> bool {
    viewer.app.as_uuid() == app && viewer.user == Some(owner)
}

pub(super) fn require_owner(author: Author, app: Uuid, owner: Uuid) -> Result<()> {
    owned(author.into(), app, owner)
        .then_some(())
        .ok_or(Error::NotFound)
}

pub(super) const fn public_time(state: &str, published_at_ms: Option<i64>) -> Option<i64> {
    match state.as_bytes() {
        b"published" => published_at_ms,
        _ => None,
    }
}
