use std::collections::HashMap;

use sea_orm::{ConnectionTrait, QueryOrder, QuerySelect, prelude::*, sea_query::Expr};

use crate::{
    dtos::precision_speed_community::{
        AuthorDetail, AuthorSummary, CursorPage, DraftStatus, Reply as PublicReply,
    },
    models::{
        precision_speed_community_text_posts as posts,
        precision_speed_community_text_profiles as profiles,
        precision_speed_community_text_replies as replies,
    },
    platform::applications::AppId,
};

use super::super::policy::{Author, Error, Result, Viewer};
use super::{
    Post, Reply, access,
    pagination::{Position, Scan},
    submission::Category,
};

impl Post {
    pub(crate) async fn find(db: &impl ConnectionTrait, app: AppId, id: Uuid) -> Result<Self> {
        Self::scoped(app)
            .filter(posts::Column::Id.eq(id))
            .one(db)
            .await?
            .ok_or(Error::NotFound)
    }

    pub(super) async fn public_detail_source(
        db: &impl ConnectionTrait,
        viewer: Viewer,
        id: Uuid,
    ) -> Result<(Self, String)> {
        let post = Self::find(db, viewer.app, id).await?;
        post.require_public()?;
        let name = super::nickname(
            db,
            Author {
                app: viewer.app,
                user: post.user_id,
            },
        )
        .await?
        .ok_or(Error::Storage)?;
        Ok((post, name))
    }

    pub(crate) async fn owner_post(
        db: &impl ConnectionTrait,
        author: Author,
        id: Uuid,
    ) -> Result<AuthorDetail> {
        let post = Self::find(db, author.app, id).await?;
        post.require_owner(author)?;
        post.author_detail(db).await
    }

    pub(crate) async fn draft_status(
        db: &impl ConnectionTrait,
        author: Author,
        id: &str,
    ) -> Result<DraftStatus> {
        let post = Self::for_draft(db, author, id)
            .await?
            .filter(|post| !post.deleted())
            .map(|post| post.confirmation())
            .transpose()?;
        Ok(DraftStatus { post })
    }

    #[cfg(test)]
    pub(crate) async fn feed(
        db: &impl ConnectionTrait,
        viewer: Viewer,
        category: Option<Category>,
        scan: Scan,
    ) -> Result<CursorPage<crate::dtos::precision_speed_community::PublicPost>> {
        let page = Self::feed_rows(db, viewer, category, scan).await?;
        let names = PostNicknames::load(db, viewer, page.items.iter()).await?;
        let images = super::media::versions_images(db, viewer.app, page.items.iter()).await?;
        let items = page
            .items
            .iter()
            .map(|post| {
                post.public_summary(
                    viewer,
                    names.for_post(post)?,
                    images.get(&post.id).map(Vec::as_slice).unwrap_or_default(),
                )
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(CursorPage {
            items,
            as_of_ms: page.as_of_ms,
            next_cursor: page.next_cursor,
        })
    }

    pub(super) async fn feed_rows(
        db: &impl ConnectionTrait,
        viewer: Viewer,
        category: Option<Category>,
        scan: Scan,
    ) -> Result<CursorPage<Self>> {
        let rows = Self::feed_candidates(db, viewer, category, &scan).await?;
        scan.page(rows, |row| {
            Ok((
                row.feed_position()?,
                row.public_time().is_some().then_some(row),
            ))
        })
    }

    async fn feed_candidates(
        db: &impl ConnectionTrait,
        viewer: Viewer,
        category: Option<Category>,
        scan: &Scan,
    ) -> Result<Vec<Self>> {
        use posts::Column as C;
        let mut query = Self::scoped(viewer.app).filter(C::PublishedAtMs.lte(scan.as_of_ms));
        if let Some(category) = category {
            query = query.filter(C::Category.eq(category.as_str()));
        }
        Ok(query
            .filter(keyset(C::PublishedAtMs, C::Id, scan.after, false))
            .order_by_desc(C::PublishedAtMs)
            .order_by_desc(C::Id)
            .limit(scan.fetch_limit())
            .all(db)
            .await?)
    }

    fn feed_position(&self) -> Result<Position> {
        Ok(Position(
            self.published_at_ms.ok_or(Error::Storage)?,
            self.id,
        ))
    }

    pub(crate) async fn mine(
        db: &impl ConnectionTrait,
        author: Author,
        scan: Scan,
    ) -> Result<CursorPage<AuthorSummary>> {
        use posts::Column as C;
        let rows = Self::scoped(author.app)
            .filter(C::UserId.eq(author.user))
            .filter(C::SubmittedAtMs.lte(scan.as_of_ms))
            .filter(keyset(C::SubmittedAtMs, C::Id, scan.after, false))
            .order_by_desc(C::SubmittedAtMs)
            .order_by_desc(C::Id)
            .limit(scan.fetch_limit())
            .all(db)
            .await?;
        scan.page(rows, |row| {
            let pos = Position(row.submitted_at_ms, row.id);
            let item = (!row.deleted() && access::owned(author.into(), row.app_id, row.user_id))
                .then(|| row.author_summary())
                .transpose()?;
            Ok((pos, item))
        })
    }
}

impl Reply {
    pub(crate) async fn public_replies(
        db: &impl ConnectionTrait,
        viewer: Viewer,
        post_id: Uuid,
        scan: Scan,
    ) -> Result<CursorPage<PublicReply>> {
        use replies::Column as C;
        Post::find(db, viewer.app, post_id)
            .await?
            .require_public()?;
        let rows = Self::scoped(viewer.app)
            .filter(C::PostId.eq(post_id))
            .filter(C::PublishedAtMs.lte(scan.as_of_ms))
            .filter(keyset(C::PublishedAtMs, C::Id, scan.after, true))
            .order_by_asc(C::PublishedAtMs)
            .order_by_asc(C::Id)
            .limit(scan.fetch_limit())
            .all(db)
            .await?;
        let names = nicknames(
            db,
            viewer.app,
            rows.iter()
                .filter(|row| row.public_time().is_some())
                .map(|row| row.user_id),
        )
        .await?;
        Post::find(db, viewer.app, post_id)
            .await?
            .require_public()?;
        scan.page(rows, |row| {
            let pos = Position(row.published_at_ms, row.id);
            let item = if row.public_time().is_some() {
                let name = names.get(&row.user_id).ok_or(Error::Storage)?.clone();
                Some(row.project(viewer, name)?)
            } else {
                None
            };
            Ok((pos, item))
        })
    }
}

fn keyset<C: ColumnTrait>(
    time: C,
    id: C,
    after: Option<Position>,
    ascending: bool,
) -> sea_orm::Condition {
    let Some(Position(ms, uuid)) = after else {
        return sea_orm::Condition::all();
    };
    use sea_orm::sea_query::ExprTrait;
    let columns = Expr::tuple([time.into_expr(), id.into_expr()]);
    let anchor = Expr::tuple([Expr::val(ms), Expr::val(uuid)]);
    sea_orm::Condition::all().add(if ascending {
        columns.gt(anchor)
    } else {
        columns.lt(anchor)
    })
}

pub(super) struct PostNicknames(HashMap<Uuid, String>);

impl PostNicknames {
    pub(super) async fn load<'a>(
        db: &impl ConnectionTrait,
        viewer: Viewer,
        posts: impl Iterator<Item = &'a Post>,
    ) -> Result<Self> {
        Ok(Self(
            nicknames(
                db,
                viewer.app,
                posts
                    .filter(|post| post.public_time().is_some())
                    .map(|post| post.user_id),
            )
            .await?,
        ))
    }

    pub(super) fn for_post(&self, post: &Post) -> Result<String> {
        self.0.get(&post.user_id).cloned().ok_or(Error::Storage)
    }
}

async fn nicknames(
    db: &impl ConnectionTrait,
    app: AppId,
    users: impl Iterator<Item = Uuid>,
) -> Result<HashMap<Uuid, String>> {
    let mut users = users.collect::<Vec<_>>();
    users.sort_unstable();
    users.dedup();
    if users.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = profiles::Entity::find()
        .filter(profiles::Column::AppId.eq(app.as_uuid()))
        .filter(profiles::Column::UserId.is_in(users))
        .all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.user_id, row.nickname))
        .collect())
}
