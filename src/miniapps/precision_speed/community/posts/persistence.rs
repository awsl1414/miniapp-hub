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

use super::super::policy::{Author, Error, MAX_IMAGES, Result};
#[cfg(test)]
use super::super::policy::{Field, ReviewFailure};
use super::attachment::{Snapshot, Write};
#[cfg(test)]
use super::submission::{PostText, RevisionMode};
use super::{
    access,
    submission::{Category, Draft, VersionReview, next_revision},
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
    /// 当前版附件的读数快照；没有附件时为 `None`。
    pub(crate) fn attachment(&self) -> Result<Option<Snapshot>> {
        Snapshot::of(
            self.attachment_download_bps,
            self.attachment_upload_bps,
            self.attachment_latency_ms,
        )
    }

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

    pub(crate) fn category(&self) -> Result<Category> {
        Category::try_from(self.category.as_str()).map_err(|_| Error::Storage)
    }

    pub(crate) fn post_review(
        &self,
    ) -> Result<
        Option<crate::miniapps::precision_speed::community::moderation::text::PostReviewFailure>,
    > {
        use crate::miniapps::precision_speed::community::moderation::text::{
            PostLocation, PostReviewFailure,
        };
        let rejected = match self.state.as_str() {
            "rejected" => true,
            "reviewUnavailable" => false,
            _ => return Ok(None),
        };
        let fields: Vec<PostLocation> =
            serde_json::from_value(self.review_fields.clone()).map_err(|_| Error::Storage)?;
        if fields.is_empty()
            || fields.windows(2).any(|pair| pair[0] >= pair[1])
            || fields.iter().any(|field| match field {
                PostLocation::Topic(index) => *index >= 5,
                PostLocation::Image(index) => *index >= MAX_IMAGES,
                PostLocation::Title | PostLocation::Body => false,
            })
        {
            return Err(Error::Storage);
        }
        Ok(Some(if rejected {
            PostReviewFailure::Rejected(fields)
        } else {
            PostReviewFailure::Unavailable(fields)
        }))
    }

    #[cfg(test)]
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

    #[cfg(test)]
    pub(crate) fn prepare_revision(&self, expected: i64, mode: &RevisionMode) -> Result<Draft> {
        if self.deleted() || self.state == "takenDown" {
            return Err(Error::NotFound);
        }
        if self.revision != expected {
            return Err(Error::Conflict);
        }
        next_revision(self.revision)?;
        let failure = self.failure()?.ok_or(Error::Conflict)?;
        let text = mode.apply(
            PostText {
                category: self.category()?,
                title: self.title.clone(),
                body: self.body.clone(),
            },
            &failure,
        )?;
        Ok(Draft {
            id: self.draft_id.clone(),
            text,
        })
    }

    #[cfg(test)]
    pub(crate) async fn submit_in(
        tx: &DatabaseTransaction,
        author: Author,
        draft: &Draft,
        submitted: i64,
        decided: i64,
        failure: Option<&ReviewFailure>,
    ) -> Result<Self> {
        Self::insert_version_in(
            tx,
            author,
            draft,
            Uuid::new_v4(),
            (submitted, decided),
            VersionReview::text(failure)?,
            Write::Keep,
        )
        .await
    }

    pub(crate) async fn insert_version_in(
        tx: &DatabaseTransaction,
        author: Author,
        draft: &Draft,
        id: Uuid,
        (submitted, decided): (i64, i64),
        review: VersionReview,
        attachment: Write,
    ) -> Result<Self> {
        ensure_nickname(tx, author).await?;
        let mut row = posts::ActiveModel {
            id: Set(id),
            app_id: Set(author.app.as_uuid()),
            user_id: Set(author.user),
            draft_id: Set(draft.id.clone()),
            draft_digest: Set(Sha256::digest(draft.id.as_bytes()).to_vec()),
            removed_at_ms: Set(None),
            ..Default::default()
        };
        row.apply_version(draft, 1, submitted, decided, review, attachment)?;
        Ok(row.insert(tx).await?)
    }

    #[cfg(test)]
    pub(crate) async fn revise_in(
        self,
        tx: &DatabaseTransaction,
        draft: &Draft,
        submitted: i64,
        decided: i64,
        failure: Option<&ReviewFailure>,
    ) -> Result<Self> {
        self.revise_version_in(
            tx,
            draft,
            (submitted, decided),
            VersionReview::text(failure)?,
            Write::Keep,
        )
        .await
    }

    pub(crate) async fn revise_version_in(
        self,
        tx: &DatabaseTransaction,
        draft: &Draft,
        (submitted, decided): (i64, i64),
        review: VersionReview,
        attachment: Write,
    ) -> Result<Self> {
        let revision = next_revision(self.revision)?;
        let mut row: posts::ActiveModel = self.into();
        row.apply_version(draft, revision, submitted, decided, review, attachment)?;
        Ok(row.update(tx).await?)
    }
}

impl posts::ActiveModel {
    fn apply_version(
        &mut self,
        draft: &Draft,
        revision: i64,
        submitted: i64,
        decided: i64,
        review: VersionReview,
        attachment: Write,
    ) -> Result<()> {
        self.category = Set(draft.text.category.as_str().into());
        self.title = Set(draft.text.title.clone());
        self.body = Set(draft.text.body.clone());
        self.revision = Set(revision);
        self.submitted_at_ms = Set(submitted);
        self.reply_count = Set(0);
        self.state = Set(review.state.into());
        self.published_at_ms = Set((review.state == "published").then_some(decided));
        self.review_fields = Set(review.fields);
        // 附件随版本走：三列同生同灭，清空必须整组写成 NULL，不能落成 0 这类「有值」读数。
        match attachment {
            Write::Keep => (),
            Write::Clear => {
                self.attachment_download_bps = Set(None);
                self.attachment_upload_bps = Set(None);
                self.attachment_latency_ms = Set(None);
            }
            Write::Set(snapshot) => {
                self.attachment_download_bps = Set(Some(
                    i64::try_from(snapshot.download_bps).map_err(|_| Error::Storage)?,
                ));
                self.attachment_upload_bps = Set(Some(
                    i64::try_from(snapshot.upload_bps).map_err(|_| Error::Storage)?,
                ));
                self.attachment_latency_ms = Set(Some(
                    i64::try_from(snapshot.latency_ms).map_err(|_| Error::Storage)?,
                ));
            }
        }
        Ok(())
    }

    pub(super) async fn change_reply_count(
        tx: &DatabaseTransaction,
        parent: Post,
        delta: i64,
    ) -> Result<i64> {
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
}
