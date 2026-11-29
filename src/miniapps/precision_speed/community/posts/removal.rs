use sea_orm::{ActiveValue::Set, DatabaseTransaction, prelude::*};

use crate::{
    models::{
        precision_speed_community_text_posts as posts,
        precision_speed_community_text_replies as replies,
    },
    platform::applications::AppId,
};

use super::super::policy::{Author, Error, Result};
use super::{
    Post, Reply,
    submission::{Category, excerpt, next_revision},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Clone, Copy, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) enum TargetKind {
    Post,
    Reply,
}

#[derive(Clone, Copy, Serialize)]
pub(crate) enum Target {
    Post(Uuid),
    Reply(Uuid),
}

pub(crate) struct TargetEvidence {
    pub(crate) post: Option<(Uuid, Category, String)>,
    pub(crate) body: String,
    pub(crate) revision: i64,
}

pub(crate) enum LockedTarget {
    Post(Post),
    Reply { row: Reply, parent: Post },
}

#[derive(Clone, Copy)]
pub(crate) enum RemovalMode {
    Author { unpublished_only: bool },
    Maintainer,
}

impl Target {
    pub(crate) fn new(kind: TargetKind, id: Uuid) -> Self {
        match kind {
            TargetKind::Post => Self::Post(id),
            TargetKind::Reply => Self::Reply(id),
        }
    }

    pub(crate) fn id(self) -> Uuid {
        match self {
            Self::Post(id) | Self::Reply(id) => id,
        }
    }

    pub(crate) fn kind(self) -> TargetKind {
        match self {
            Self::Post(_) => TargetKind::Post,
            Self::Reply(_) => TargetKind::Reply,
        }
    }

    pub(crate) async fn lock_in(
        self,
        tx: &DatabaseTransaction,
        app: AppId,
    ) -> Result<LockedTarget> {
        match self {
            Self::Post(id) => Ok(LockedTarget::Post(Post::lock(tx, app, id).await?)),
            Self::Reply(id) => {
                let candidate = Reply::find(tx, app, id).await?;
                let parent = Post::lock(tx, app, candidate.post_id).await?;
                let row = Reply::find(tx, app, id).await?;
                Ok(LockedTarget::Reply { row, parent })
            }
        }
    }

    pub(crate) async fn evidence(
        self,
        db: &impl ConnectionTrait,
        app: AppId,
    ) -> Result<TargetEvidence> {
        match self {
            Self::Post(id) => {
                let row = Post::find(db, app, id).await?;
                Ok(TargetEvidence {
                    post: Some((row.id, row.category()?, row.title)),
                    body: row.body,
                    revision: row.revision,
                })
            }
            Self::Reply(id) => {
                let row = Reply::find(db, app, id).await?;
                Ok(TargetEvidence {
                    post: None,
                    body: row.body,
                    revision: 1,
                })
            }
        }
    }
}

impl LockedTarget {
    pub(crate) fn require_owner(&self, author: Author) -> Result<()> {
        match self {
            Self::Post(row) => row.require_owner(author),
            Self::Reply { row, .. } => row.require_owner(author),
        }
    }

    pub(crate) fn require_reportable(&self, reporter: Author) -> Result<()> {
        match self {
            Self::Post(row) => row.require_public()?,
            Self::Reply { row, parent } => {
                parent.require_public()?;
                row.public_time().ok_or(Error::NotFound)?;
            }
        }
        if self.require_owner(reporter).is_ok() {
            Err(Error::Forbidden)
        } else {
            Ok(())
        }
    }

    pub(crate) fn revision(&self) -> i64 {
        match self {
            Self::Post(row) => row.revision,
            Self::Reply { .. } => 1,
        }
    }

    pub(crate) fn preview(&self) -> String {
        match self {
            Self::Post(row) => row.title.clone(),
            Self::Reply { row, .. } => excerpt(&row.body),
        }
    }

    pub(crate) async fn remove_in(
        self,
        tx: &DatabaseTransaction,
        expected: i64,
        mode: RemovalMode,
        now: i64,
    ) -> Result<()> {
        let author_remove = matches!(mode, RemovalMode::Author { .. });
        let new_state = if author_remove {
            "deleted"
        } else {
            "takenDown"
        };
        match self {
            Self::Post(row) => {
                if row.deleted() {
                    return Err(Error::NotFound);
                }
                if row.state == "takenDown" {
                    return Err(Error::Conflict);
                }
                let precondition = match mode {
                    RemovalMode::Author { unpublished_only } => {
                        !unpublished_only
                            || matches!(
                                row.state.as_str(),
                                "pending" | "rejected" | "reviewUnavailable"
                            )
                    }
                    RemovalMode::Maintainer => row.public_time().is_some(),
                };
                if row.revision != expected || !precondition {
                    return Err(Error::Conflict);
                }
                let revision = next_revision(row.revision)?;
                let mut change: posts::ActiveModel = row.into();
                change.revision = Set(revision);
                change.state = Set(new_state.into());
                change.reply_count = Set(0);
                change.removed_at_ms = Set(Some(now));
                change.update(tx).await?;
            }
            Self::Reply { row, parent } => {
                if author_remove && matches!(row.state.as_str(), "deleted" | "takenDown") {
                    return Ok(());
                }
                if expected != 1 || (!author_remove && row.public_time().is_none()) {
                    return Err(Error::Conflict);
                }
                // 父帖移除时已归零；独立回复案件仍可下架同一回复，不再扣减。
                if row.public_time().is_some() && parent.public_time().is_some() {
                    posts::ActiveModel::change_reply_count(tx, parent, -1).await?;
                }
                let mut change: replies::ActiveModel = row.into();
                change.state = Set(new_state.into());
                change.removed_at_ms = Set(Some(now));
                change.update(tx).await?;
            }
        }
        Ok(())
    }
}
