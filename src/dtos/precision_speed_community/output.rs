use serde::Serialize;
use utoipa::ToSchema;

use crate::miniapps::precision_speed::community::{policy::Issue, posts::submission::Category};

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page<T> {
    pub(crate) items: Vec<T>,
    pub(crate) next_cursor: Option<String>,
    pub(crate) as_of_ms: i64,
}

#[derive(Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) enum PostState {
    Pending,
    Published,
    Rejected,
    ReviewUnavailable,
    TakenDown,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TopicReference {
    pub(crate) topic_id: String,
    pub(crate) name: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PostSummary {
    pub(crate) post_id: String,
    pub(crate) category: Category,
    pub(crate) title: String,
    pub(crate) excerpt: String,
    pub(crate) nickname: String,
    pub(crate) published_at_ms: i64,
    pub(crate) reply_count: i64,
    pub(crate) topics: Vec<TopicReference>,
    /// 文字阶段固定为 false。
    pub(crate) more_topics: bool,
    pub(crate) image_count: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) mine: Option<bool>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PostDetail {
    #[serde(flatten)]
    pub(crate) summary: PostSummary,
    pub(crate) body: String,
    pub(crate) image_ids: Vec<String>,
    pub(crate) revision: i64,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Reply {
    pub(crate) reply_id: String,
    pub(crate) nickname: String,
    pub(crate) body: String,
    pub(crate) published_at_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) mine: Option<bool>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuthorSummary {
    pub(crate) post_id: String,
    pub(crate) title: String,
    pub(crate) revision: i64,
    pub(crate) submitted_at_ms: i64,
    pub(crate) state: PostState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) image_count: Option<u8>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuthorDetail {
    #[serde(flatten)]
    pub(crate) summary: AuthorSummary,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub(crate) content: Option<AuthorContent>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuthorContent {
    pub(crate) category: Category,
    pub(crate) body: String,
    pub(crate) image_ids: Vec<String>,
    pub(crate) topics: Vec<TopicReference>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) published_at_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) issues: Option<Vec<Issue>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) revision_draft: Option<RevisionDraft>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RevisionDraft {
    pub(crate) draft_id: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Submission {
    pub(crate) post_id: String,
    pub(crate) revision: i64,
    pub(crate) submitted_at_ms: i64,
    pub(crate) state: PostState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) published_at_ms: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct DraftStatus {
    pub(crate) post: Option<Submission>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreatedReply {
    pub(crate) reply: Reply,
    pub(crate) reply_count: i64,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct Removal {
    pub(crate) removed: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Context {
    pub(crate) nickname: Option<String>,
    pub(crate) can_moderate: bool,
}
