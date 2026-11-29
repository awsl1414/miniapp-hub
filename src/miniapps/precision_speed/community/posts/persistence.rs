use sea_orm::{
    ActiveValue::Set, ConnectionTrait, DatabaseTransaction, QuerySelect, prelude::*,
    sea_query::OnConflict,
};
use sha2::{Digest, Sha256};

use crate::models::{
    precision_speed_community_text_posts as posts,
    precision_speed_community_text_profiles as profiles,
    precision_speed_community_text_replies as replies,
};
use crate::platform::applications::AppId;

use super::super::policy::{Author, Error, Field, Result, ReviewFailure};
use super::{
    access,
    submission::{Category, Draft, PostText, next_revision, validate_revision},
};

pub(crate) use posts::Model as Post;
pub(crate) use replies::Model as Reply;

pub(crate) async fn nickname(db: &impl ConnectionTrait, author: Author) -> Result<Option<String>> {
    Ok(
        profiles::Entity::find_by_id((author.app.as_uuid(), author.user))
            .one(db)
            .await?
            .map(|profile| profile.nickname),
    )
}

async fn ensure_nickname(tx: &DatabaseTransaction, author: Author) -> Result<String> {
    for _ in 0..4 {
        if let Some(name) = nickname(tx, author).await? {
            return Ok(name);
        }
        let code = Uuid::new_v4().simple().to_string();
        let name = format!("测速用户{}", &code[..10]);
        let inserted = profiles::Entity::insert(profiles::ActiveModel {
            app_id: Set(author.app.as_uuid()),
            user_id: Set(author.user),
            nickname: Set(name.clone()),
        })
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .try_insert()
        .exec(tx)
        .await?;
        if matches!(inserted, sea_orm::TryInsertResult::Inserted(_)) {
            return Ok(name);
        }
    }
    nickname(tx, author).await?.ok_or(Error::Storage)
}

impl Post {
    pub(super) fn scoped(app: AppId) -> sea_orm::Select<posts::Entity> {
        posts::Entity::find().filter(posts::Column::AppId.eq(app.as_uuid()))
    }

    pub(crate) async fn lock(tx: &DatabaseTransaction, app: AppId, id: Uuid) -> Result<Self> {
        Self::scoped(app)
            .filter(posts::Column::Id.eq(id))
            .lock_exclusive()
            .one(tx)
            .await?
            .ok_or(Error::NotFound)
    }

    pub(crate) async fn for_draft(
        db: &impl ConnectionTrait,
        author: Author,
        id: &str,
    ) -> Result<Option<Self>> {
        let row = Self::scoped(author.app)
            .filter(posts::Column::UserId.eq(author.user))
            .filter(posts::Column::DraftDigest.eq(Sha256::digest(id.as_bytes()).to_vec()))
            .one(db)
            .await?;
        if row.as_ref().is_some_and(|row| row.draft_id != id) {
            return Err(Error::Conflict);
        }
        Ok(row)
    }

    pub(crate) fn require_owner(&self, author: Author) -> Result<()> {
        access::require_owner(author, self.app_id, self.user_id)
    }

    pub(crate) fn require_public(&self) -> Result<()> {
        self.public_time().map(|_| ()).ok_or(Error::NotFound)
    }

    pub(crate) fn public_time(&self) -> Option<i64> {
        access::public_time(&self.state, self.published_at_ms)
    }

    pub(crate) fn deleted(&self) -> bool {
        self.state == "deleted"
    }

    pub(super) fn category(&self) -> Result<Category> {
        Category::try_from(self.category.as_str()).map_err(|_| Error::Storage)
    }

    pub(crate) fn failure(&self) -> Result<Option<ReviewFailure>> {
        let constructor = match self.state.as_str() {
            "rejected" => ReviewFailure::Rejected as fn(Vec<Field>) -> ReviewFailure,
            "reviewUnavailable" => ReviewFailure::Unavailable,
            _ => return Ok(None),
        };
        let issues = serde_json::from_value::<Vec<Field>>(self.review_fields.clone())
            .map_err(|_| Error::Storage)?;
        if issues.is_empty()
            || issues
                .iter()
                .any(|field| !matches!(field, Field::Title | Field::Body))
        {
            return Err(Error::Storage);
        }
        Ok(Some(constructor(issues)))
    }

    pub(crate) fn same_text(&self, text: &PostText) -> bool {
        self.category == text.category.as_str()
            && self.title == text.title
            && self.body == text.body
    }

    pub(crate) fn check_revision(&self, draft: &Draft, expected: i64, retry: bool) -> Result<()> {
        if self.deleted() || self.state == "takenDown" {
            return Err(Error::NotFound);
        }
        if self.revision != expected || self.draft_id != draft.id {
            return Err(Error::Conflict);
        }
        let failure = self.failure()?.ok_or(Error::Conflict)?;
        validate_revision(
            &PostText {
                category: self.category()?,
                title: self.title.clone(),
                body: self.body.clone(),
            },
            &draft.text,
            &failure,
            retry,
        )?;
        next_revision(self.revision).map(|_| ())
    }

    pub(crate) async fn submit_in(
        tx: &DatabaseTransaction,
        author: Author,
        draft: &Draft,
        submitted: i64,
        decided: i64,
        failure: Option<&ReviewFailure>,
    ) -> Result<Self> {
        ensure_nickname(tx, author).await?;
        let mut row = posts::ActiveModel {
            id: Set(Uuid::new_v4()),
            app_id: Set(author.app.as_uuid()),
            user_id: Set(author.user),
            draft_id: Set(draft.id.clone()),
            draft_digest: Set(Sha256::digest(draft.id.as_bytes()).to_vec()),
            removed_at_ms: Set(None),
            ..Default::default()
        };
        row.apply_version(draft, 1, submitted, decided, failure)?;
        Ok(row.insert(tx).await?)
    }

    pub(crate) async fn revise_in(
        self,
        tx: &DatabaseTransaction,
        draft: &Draft,
        submitted: i64,
        decided: i64,
        failure: Option<&ReviewFailure>,
    ) -> Result<Self> {
        let revision = next_revision(self.revision)?;
        let mut row: posts::ActiveModel = self.into();
        row.apply_version(draft, revision, submitted, decided, failure)?;
        Ok(row.update(tx).await?)
    }

    pub(crate) async fn remove_in(
        self,
        tx: &DatabaseTransaction,
        expected: i64,
        unpublished_only: bool,
        now: i64,
    ) -> Result<()> {
        if self.deleted() {
            return Err(Error::NotFound);
        }
        if self.revision != expected
            || (unpublished_only
                && !matches!(
                    self.state.as_str(),
                    "pending" | "rejected" | "reviewUnavailable"
                ))
        {
            return Err(Error::Conflict);
        }
        let revision = next_revision(self.revision)?;
        let mut row: posts::ActiveModel = self.into();
        row.revision = Set(revision);
        row.state = Set("deleted".into());
        row.removed_at_ms = Set(Some(now));
        row.reply_count = Set(0);
        row.update(tx).await?;
        Ok(())
    }
}

impl posts::ActiveModel {
    fn apply_version(
        &mut self,
        draft: &Draft,
        revision: i64,
        submitted: i64,
        decided: i64,
        failure: Option<&ReviewFailure>,
    ) -> Result<()> {
        self.category = Set(draft.text.category.as_str().into());
        self.title = Set(draft.text.title.clone());
        self.body = Set(draft.text.body.clone());
        self.revision = Set(revision);
        self.submitted_at_ms = Set(submitted);
        self.reply_count = Set(0);
        let (state, published, fields) = match failure {
            None => ("published", Some(decided), &[][..]),
            Some(ReviewFailure::Rejected(fields)) => ("rejected", None, fields.as_slice()),
            Some(ReviewFailure::Unavailable(fields)) => {
                ("reviewUnavailable", None, fields.as_slice())
            }
        };
        self.state = Set(state.into());
        self.published_at_ms = Set(published);
        self.review_fields = Set(serde_json::to_value(fields).map_err(|_| Error::Storage)?);
        Ok(())
    }

    async fn change_reply_count(tx: &DatabaseTransaction, parent: Post, delta: i64) -> Result<i64> {
        let count = parent
            .reply_count
            .checked_add(delta)
            .filter(|count| (0..=super::super::policy::MAX_SAFE_INTEGER).contains(count))
            .ok_or(Error::Storage)?;
        let mut row: Self = parent.into();
        row.reply_count = Set(count);
        row.update(tx).await?;
        Ok(count)
    }
}

impl Reply {
    pub(super) fn scoped(app: AppId) -> sea_orm::Select<replies::Entity> {
        replies::Entity::find().filter(replies::Column::AppId.eq(app.as_uuid()))
    }

    pub(crate) async fn find(db: &impl ConnectionTrait, app: AppId, id: Uuid) -> Result<Self> {
        Self::scoped(app)
            .filter(replies::Column::Id.eq(id))
            .one(db)
            .await?
            .ok_or(Error::NotFound)
    }

    pub(crate) fn public_time(&self) -> Option<i64> {
        access::public_time(&self.state, Some(self.published_at_ms))
    }

    pub(crate) fn require_owner(&self, author: Author) -> Result<()> {
        access::require_owner(author, self.app_id, self.user_id)
    }

    pub(crate) async fn create_in(
        tx: &DatabaseTransaction,
        parent: Post,
        author: Author,
        body: &str,
        now: i64,
    ) -> Result<(Self, String, i64)> {
        parent.require_public()?;
        let nickname = ensure_nickname(tx, author).await?;
        let row = replies::ActiveModel {
            app_id: Set(author.app.as_uuid()),
            post_id: Set(parent.id),
            user_id: Set(author.user),
            id: Set(Uuid::new_v4()),
            body: Set(body.to_owned()),
            state: Set("published".into()),
            published_at_ms: Set(now),
            removed_at_ms: Set(None),
        }
        .insert(tx)
        .await?;
        let count = posts::ActiveModel::change_reply_count(tx, parent, 1).await?;
        Ok((row, nickname, count))
    }

    pub(crate) async fn remove_in(
        self,
        tx: &DatabaseTransaction,
        parent: Post,
        now: i64,
    ) -> Result<()> {
        if self.state == "deleted" {
            return Ok(());
        }
        if self.public_time().is_some() && parent.public_time().is_some() {
            posts::ActiveModel::change_reply_count(tx, parent, -1).await?;
        }
        let mut row: replies::ActiveModel = self.into();
        row.state = Set("deleted".into());
        row.removed_at_ms = Set(Some(now));
        row.update(tx).await?;
        Ok(())
    }
}
