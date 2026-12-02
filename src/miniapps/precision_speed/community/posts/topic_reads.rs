#[cfg(test)]
mod tests;

use std::collections::HashMap;

use sea_orm::{DatabaseConnection, prelude::*};

use crate::{
    dtos::precision_speed_community::{Page, PostDetail, PostSummary},
    models::precision_speed_community_text_posts as posts,
};

use super::super::{
    policy::{Error, Field, Issue, Viewer},
    topics::reads::{self, PublicPostKey, PublicTopic, ReadError, ReadSnapshot, TopicPage},
};
use super::{CursorKey, PageScope, Position, Post, reads::PostNicknames, submission::Category};

#[derive(Debug)]
pub(crate) enum PublicReadError {
    Post(Error),
    Topics(ReadError),
}

impl From<Error> for PublicReadError {
    fn from(value: Error) -> Self {
        Self::Post(value)
    }
}

impl From<ReadError> for PublicReadError {
    fn from(value: ReadError) -> Self {
        Self::Topics(value)
    }
}

type Result<T> = std::result::Result<T, PublicReadError>;

pub(crate) struct TopicFeed {
    pub(crate) topic: PublicTopic,
    pub(crate) page: Page<PostSummary>,
}

pub(crate) async fn topic_feed(
    db: &DatabaseConnection,
    viewer: Viewer,
    cursors: &CursorKey,
    topic_id: Uuid,
    now: i64,
    limit: usize,
    cursor: Option<&str>,
) -> Result<TopicFeed> {
    let scan = cursors.scan(PageScope::Topic(topic_id), viewer, now, limit, cursor)?;
    let snapshot = ReadSnapshot::begin(db, viewer.app).await?;
    let page = snapshot
        .topic_page(
            topic_id,
            scan.as_of_ms,
            scan.after.map(|Position(ms, id)| reads::Position {
                published_at_ms: ms,
                post_id: id,
            }),
            scan.limit(),
        )
        .await?;
    let (topic, items, next) = project_topic_page(&snapshot, viewer, page).await?;
    snapshot.finish().await?;
    Ok(TopicFeed {
        topic,
        page: scan.finish(items, next)?,
    })
}

async fn project_topic_page(
    snapshot: &ReadSnapshot,
    viewer: Viewer,
    page: TopicPage,
) -> Result<(PublicTopic, Vec<PostSummary>, Option<Position>)> {
    let db = snapshot.connection();
    let app = snapshot.app();
    if viewer.app != app {
        return Err(Error::Storage.into());
    }
    let rows = if page.posts.is_empty() {
        HashMap::new()
    } else {
        Post::scoped(app)
            .filter(posts::Column::Id.is_in(page.posts.iter().map(|(key, _)| key.post_id)))
            .all(db)
            .await
            .map_err(Error::from)?
            .into_iter()
            .map(|post| Ok((public_key(&post)?, post)))
            .collect::<Result<HashMap<_, _>>>()?
    };
    let names = PostNicknames::load(db, viewer, rows.values()).await?;
    let images = super::media::versions_images(db, app, rows.values()).await?;
    let items = page
        .posts
        .into_iter()
        .map(|(key, labels)| {
            let post = rows.get(&key).ok_or(Error::Storage)?;
            summary(post, viewer, &names, labels, &images)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((
        page.topic,
        items,
        page.next
            .map(|pos| Position(pos.published_at_ms, pos.post_id)),
    ))
}

pub(crate) async fn feed_with_topics(
    db: &DatabaseConnection,
    viewer: Viewer,
    cursors: &CursorKey,
    category: Option<Category>,
    now: i64,
    limit: usize,
    cursor: Option<&str>,
) -> Result<Page<PostSummary>> {
    if !(1..=reads::MAX_PAGE).contains(&limit) {
        return Err(Issue::invalid(Field::Limit).into());
    }
    let scan = cursors.scan(PageScope::Feed(category), viewer, now, limit, cursor)?;
    let snapshot = ReadSnapshot::begin(db, viewer.app).await?;
    let page = Post::feed_rows(snapshot.connection(), viewer, category, scan).await?;
    let keys = page
        .items
        .iter()
        .map(public_key)
        .collect::<Result<Vec<_>>>()?;
    let mut labels = snapshot.public_topics(&keys).await?;
    let names = PostNicknames::load(snapshot.connection(), viewer, page.items.iter()).await?;
    let images =
        super::media::versions_images(snapshot.connection(), viewer.app, page.items.iter()).await?;
    let items = page
        .items
        .iter()
        .zip(keys)
        .map(|(post, key)| {
            summary(
                post,
                viewer,
                &names,
                labels.remove(&key).ok_or(Error::Storage)?,
                &images,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    snapshot.finish().await?;
    Ok(Page {
        items,
        next_cursor: page.next_cursor,
        as_of_ms: page.as_of_ms,
    })
}

pub(crate) async fn detail_with_topics(
    db: &DatabaseConnection,
    viewer: Viewer,
    id: Uuid,
) -> Result<PostDetail> {
    let snapshot = ReadSnapshot::begin(db, viewer.app).await?;
    let (post, name) = Post::public_detail_source(snapshot.connection(), viewer, id).await?;
    let key = public_key(&post)?;
    let topics = snapshot
        .public_topics(&[key])
        .await?
        .remove(&key)
        .ok_or(Error::Storage)?
        .into_detail();
    let images = super::media::version_images(snapshot.connection(), &post).await?;
    let post = post.public_detail(
        viewer,
        name,
        topics.into_iter().map(Into::into).collect(),
        &images,
    )?;
    snapshot.finish().await?;
    Ok(post)
}

fn public_key(post: &Post) -> Result<PublicPostKey> {
    Ok(PublicPostKey {
        post_id: post.id,
        revision: post.revision,
        published_at_ms: post.public_time().ok_or(Error::Storage)?,
    })
}

fn summary(
    post: &Post,
    viewer: Viewer,
    names: &PostNicknames,
    labels: reads::PostTopics,
    images: &HashMap<Uuid, Vec<Uuid>>,
) -> Result<PostSummary> {
    let (topics, remaining_topic_count) = labels.into_summary();
    Ok(PostSummary {
        post: post.public_summary(
            viewer,
            names.for_post(post)?,
            images.get(&post.id).map(Vec::as_slice).unwrap_or_default(),
        )?,
        topics: topics.into_iter().map(Into::into).collect(),
        remaining_topic_count,
    })
}
