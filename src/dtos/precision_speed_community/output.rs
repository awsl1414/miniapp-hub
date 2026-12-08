use serde::Serialize;
use utoipa::ToSchema;

use crate::miniapps::precision_speed::community::{
    policy::LocatedIssue,
    posts::{attachment::Snapshot, submission::Category},
};

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CursorPage<T> {
    pub(crate) items: Vec<T>,
    pub(crate) next_cursor: Option<String>,
    pub(crate) as_of_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) enum PostState {
    /// 配图待审：零计数、无发布时间，对其他人等同不存在。纯文字帖永不出现。
    Pending,
    Published,
    Rejected,
    ReviewUnavailable,
    TakenDown,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PublicPost {
    pub(crate) post_id: String,
    pub(crate) category: Category,
    pub(crate) title: String,
    pub(crate) excerpt: String,
    pub(crate) nickname: String,
    pub(crate) published_at_ms: i64,
    pub(crate) reply_count: i64,
    /// 附件读数快照；没有附件时整个字段不出现。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) attachment: Option<PostAttachment>,
    /// 当前公开版配图数；纯文字帖为 0。
    #[schema(minimum = 0, maximum = 9)]
    pub(crate) image_count: usize,
    /// 有序清单的第一张；只在 `imageCount > 0` 时出现。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cover_image_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) mine: Option<bool>,
}

/// 帖子公开的附件快照：只给读数，不含成绩标识、节点、网络制式、IP 或原报告。
///
/// 快照在提交时固化，之后成绩撤榜、私存到期或删除都不回写。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PostAttachment {
    /// 与榜单统一为 `userShare`。
    pub(crate) source: AttachmentSource,
    #[schema(minimum = 1)]
    pub(crate) download_bps: u64,
    #[schema(minimum = 1)]
    pub(crate) upload_bps: u64,
    pub(crate) latency_ms: u64,
}

/// 附件来源只有一种：用户主动分享的本人成绩。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) enum AttachmentSource {
    UserShare,
}

impl From<Snapshot> for PostAttachment {
    fn from(snapshot: Snapshot) -> Self {
        Self {
            source: AttachmentSource::UserShare,
            download_bps: snapshot.download_bps,
            upload_bps: snapshot.upload_bps,
            latency_ms: snapshot.latency_ms,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PostDetail {
    #[serde(flatten)]
    pub(crate) post: PublicPost,
    pub(crate) body: String,
    pub(crate) revision: i64,
    /// 当前公开版的有序图片槽，最多 9 个；纯文字帖为空数组。
    #[schema(max_items = 9)]
    pub(crate) image_ids: Vec<String>,
    #[schema(max_items = 5)]
    pub(crate) topics: Vec<super::TopicTag>,
    #[schema(minimum = 0, maximum = 0)]
    pub(crate) remaining_topic_count: usize,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PostSummary {
    #[serde(flatten)]
    pub(crate) post: PublicPost,
    #[schema(max_items = 2)]
    pub(crate) topics: Vec<super::TopicTag>,
    #[schema(minimum = 0, maximum = 3)]
    pub(crate) remaining_topic_count: usize,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) published_at_ms: Option<i64>,
    /// 待审或失败版自己的有序配图；下架与已公开版不给（公开版由公开详情给）。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(max_items = 9)]
    pub(crate) image_ids: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) issues: Option<Vec<LocatedIssue>>,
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
    /// 当前应用维护角色表中有该用户时为真，与举报队列和处置的授权判定同源。
    pub(crate) can_moderate: bool,
}
