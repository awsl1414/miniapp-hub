use crate::dtos::precision_speed_community::{
    AuthorContent, AuthorDetail, AuthorSummary, PostDetail, PostState, PublicPost,
    Reply as PublicReply, RevisionDraft, Submission,
};

use sea_orm::prelude::Uuid;

use super::super::policy::{Error, Result, Viewer};
use super::{Post, Reply, access, submission::excerpt};

impl Post {
    pub(crate) fn confirmation(&self) -> Result<Submission> {
        Ok(Submission {
            post_id: self.id.to_string(),
            revision: self.revision,
            submitted_at_ms: self.submitted_at_ms,
            state: self.author_state()?,
            published_at_ms: self.public_time(),
        })
    }

    /// `images` 是当前公开版的有序槽；计数与封面同源，避免两处各判一次。
    pub(super) fn public_summary(
        &self,
        viewer: Viewer,
        nickname: String,
        images: &[Uuid],
    ) -> Result<PublicPost> {
        Ok(PublicPost {
            post_id: self.id.to_string(),
            title: self.title.clone(),
            excerpt: excerpt(&self.body),
            category: self.category()?,
            published_at_ms: self.public_time().ok_or(Error::NotFound)?,
            nickname,
            reply_count: self.reply_count,
            attachment: self.attachment()?.map(Into::into),
            image_count: images.len(),
            cover_image_id: images.first().map(Uuid::to_string),
            mine: access::owned(viewer, self.app_id, self.user_id).then_some(true),
        })
    }

    pub(super) fn public_detail(
        self,
        viewer: Viewer,
        nickname: String,
        topics: Vec<crate::dtos::precision_speed_community::TopicTag>,
        images: &[Uuid],
    ) -> Result<PostDetail> {
        Ok(PostDetail {
            post: self.public_summary(viewer, nickname, images)?,
            body: self.body,
            revision: self.revision,
            image_ids: images.iter().map(Uuid::to_string).collect(),
            topics,
            remaining_topic_count: 0,
        })
    }

    pub(super) fn author_summary(&self) -> Result<AuthorSummary> {
        let state = self.author_state()?;
        Ok(AuthorSummary {
            post_id: self.id.to_string(),
            title: self.title.clone(),
            revision: self.revision,
            submitted_at_ms: self.submitted_at_ms,
            state,
        })
    }

    /// 作者视图：下架版仍只有五字段摘要；待审与失败版另给该版自己的有序配图，
    /// 公开版不给本字段（公开详情已经带同一份清单）。
    pub(super) async fn author_detail(
        self,
        db: &impl sea_orm::ConnectionTrait,
    ) -> Result<AuthorDetail> {
        let summary = self.author_summary()?;
        let content = if matches!(summary.state, PostState::TakenDown) {
            None
        } else {
            let issues = self.post_review()?.map(|failure| failure.issues());
            let revision_draft = issues.as_ref().map(|_| RevisionDraft {
                draft_id: self.draft_id.clone(),
            });
            let image_ids = if matches!(
                summary.state,
                PostState::Pending | PostState::Rejected | PostState::ReviewUnavailable
            ) {
                Some(
                    super::media::version_images(db, &self)
                        .await?
                        .iter()
                        .map(Uuid::to_string)
                        .collect(),
                )
            } else {
                None
            };
            Some(AuthorContent {
                category: self.category()?,
                published_at_ms: self.public_time(),
                body: self.body,
                image_ids,
                issues,
                revision_draft,
            })
        };
        Ok(AuthorDetail { summary, content })
    }

    fn author_state(&self) -> Result<PostState> {
        match self.state.as_str() {
            "media_pending_v1" => Ok(PostState::Pending),
            "published" => Ok(PostState::Published),
            "rejected" => Ok(PostState::Rejected),
            "reviewUnavailable" => Ok(PostState::ReviewUnavailable),
            "takenDown" => Ok(PostState::TakenDown),
            "deleted" => Err(Error::NotFound),
            _ => Err(Error::Storage),
        }
    }
}

impl Reply {
    pub(crate) fn project(self, viewer: Viewer, nickname: String) -> Result<PublicReply> {
        let published_at_ms = self.public_time().ok_or(Error::NotFound)?;
        Ok(PublicReply {
            reply_id: self.id.to_string(),
            nickname,
            body: self.body,
            published_at_ms,
            mine: access::owned(viewer, self.app_id, self.user_id).then_some(true),
        })
    }
}
