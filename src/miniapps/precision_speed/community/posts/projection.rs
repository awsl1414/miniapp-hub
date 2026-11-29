use crate::dtos::precision_speed_community::{
    AuthorContent, AuthorDetail, AuthorSummary, PostDetail, PostState, PostSummary,
    Reply as PublicReply, RevisionDraft, Submission,
};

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

    pub(super) fn public_summary(&self, viewer: Viewer, nickname: String) -> Result<PostSummary> {
        Ok(PostSummary {
            post_id: self.id.to_string(),
            title: self.title.clone(),
            excerpt: excerpt(&self.body),
            category: self.category()?,
            published_at_ms: self.public_time().ok_or(Error::NotFound)?,
            nickname,
            reply_count: self.reply_count,
            topics: vec![],
            more_topics: false,
            image_count: 0,
            mine: access::owned(viewer, self.app_id, self.user_id).then_some(true),
        })
    }

    pub(super) fn public_detail(self, viewer: Viewer, nickname: String) -> Result<PostDetail> {
        Ok(PostDetail {
            summary: self.public_summary(viewer, nickname)?,
            body: self.body,
            image_ids: vec![],
            revision: self.revision,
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
            image_count: (!matches!(state, PostState::TakenDown)).then_some(0),
        })
    }

    pub(super) fn author_detail(self) -> Result<AuthorDetail> {
        let summary = self.author_summary()?;
        let content = if matches!(summary.state, PostState::TakenDown) {
            None
        } else {
            let issues = self.failure()?.map(|failure| failure.issues());
            let revision_draft = issues.as_ref().map(|_| RevisionDraft {
                draft_id: self.draft_id.clone(),
            });
            Some(AuthorContent {
                category: self.category()?,
                published_at_ms: self.public_time(),
                body: self.body,
                image_ids: vec![],
                topics: vec![],
                issues,
                revision_draft,
            })
        };
        Ok(AuthorDetail { summary, content })
    }

    fn author_state(&self) -> Result<PostState> {
        match self.state.as_str() {
            "published" => Ok(PostState::Published),
            "pending" => Ok(PostState::Pending),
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
