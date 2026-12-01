use serde::Serialize;
use utoipa::ToSchema;

use crate::miniapps::precision_speed::community::{
    posts::topic_reads,
    topics::reads::{PublicTopic, SearchResult},
};

use super::{Page, PostSummary};

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TopicTag {
    topic_id: String,
    pub(crate) name: String,
}

impl From<PublicTopic> for TopicTag {
    fn from(topic: PublicTopic) -> Self {
        Self {
            topic_id: topic.topic_id.to_string(),
            name: topic.name,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Topic {
    topic_id: String,
    name: String,
    #[schema(minimum = 0)]
    public_post_count: i64,
}

impl From<PublicTopic> for Topic {
    fn from(topic: PublicTopic) -> Self {
        Self {
            topic_id: topic.topic_id.to_string(),
            name: topic.name,
            public_post_count: topic.public_post_count,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TopicSearch {
    items: Vec<Topic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    exact_topic_id: Option<String>,
}

impl From<SearchResult> for TopicSearch {
    fn from(search: SearchResult) -> Self {
        Self {
            items: search.items.into_iter().map(Topic::from).collect(),
            exact_topic_id: search.exact_topic_id.map(|id| id.to_string()),
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TopicFeed {
    pub(crate) topic: Topic,
    #[serde(flatten)]
    pub(crate) page: Page<PostSummary>,
}

impl From<topic_reads::TopicFeed> for TopicFeed {
    fn from(feed: topic_reads::TopicFeed) -> Self {
        Self {
            topic: feed.topic.into(),
            page: feed.page,
        }
    }
}
