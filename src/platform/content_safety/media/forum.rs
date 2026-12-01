use super::*;
use crate::platform::auth::OriginalSessionFence;
pub(crate) use store::forum::LockError;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Member {
    pub attempt: Uuid,
    pub slot: Uuid,
    pub generation: Uuid,
}

pub(crate) struct LockedGroup<'a> {
    fence: &'a OriginalSessionFence<'a>,
    attempts: Vec<store::forum::LockedAttempt>,
}

/// 末图收敛取得的整组公开资格：全组attempt已同时锁住且均已确定通过。
pub(crate) struct Publication<'a> {
    fence: &'a OriginalSessionFence<'a>,
    until: i64,
    images: Vec<ReviewImage>,
}

impl Publication<'_> {
    /// 按原序的已锁整组；调用方另按slot排序取F1锁。
    pub(crate) fn images(&self) -> &[ReviewImage] {
        &self.images
    }

    /// 本组所有M1权威上界的最小值；域与F1上界由调用方再取最小。
    pub(crate) fn until_ms(&self) -> i64 {
        self.until
    }

    /// 所有可等待锁（含 B2 目录）之后用库钟复核原会话与整组最早截止（域/M1/F1 取最小），
    /// 返回最终业务毫秒；等号即拒绝。
    pub(crate) async fn gate(&self, until: i64) -> Result<i64, StateError> {
        let (tx, app, user, session) = self.fence.parts();
        store::forum::publication_gate_in(tx, app, user, session, until.min(self.until))
            .await
            .map_err(|_| StateError::Storage)?
            .ok_or(StateError::InvalidBinding)
    }
}

impl<'a> LockedGroup<'a> {
    /// 末图收敛入口：全组按 attempt 顺序同时锁住，任一忙、非明确通过或不再可公开即整笔退。
    /// 调用方必须先持有原会话写栅栏与当版业务锁，并已复验域组封存。
    pub(crate) async fn lock_to_publish(
        fence: &'a OriginalSessionFence<'a>,
        work: Uuid,
        members: &[Member],
    ) -> Result<Publication<'a>, LockError> {
        let group = Self::lock(fence, work, members).await?;
        let mut until = i64::MAX;
        for attempt in &group.attempts {
            if !attempt.publishable {
                return Err(LockError::Invalid);
            }
            until = until.min(attempt.until.ok_or(LockError::Invalid)?);
        }
        Ok(Publication {
            fence: group.fence,
            until,
            images: group
                .attempts
                .into_iter()
                .map(|attempt| attempt.image)
                .collect(),
        })
    }

    pub(crate) async fn lock(
        fence: &'a OriginalSessionFence<'a>,
        work: Uuid,
        members: &[Member],
    ) -> Result<Self, LockError> {
        let (tx, app, user, session) = fence.parts();
        if !(1..=9).contains(&members.len()) || work.is_nil() {
            return Err(LockError::Invalid);
        }
        let mut order: Vec<_> = members.iter().enumerate().collect();
        order.sort_unstable_by_key(|(_, member)| member.attempt);
        if order.windows(2).any(|w| w[0].1.attempt == w[1].1.attempt)
            || !store::forum::exact_size(tx, app, user, work, members.len()).await?
        {
            return Err(LockError::Invalid);
        }
        let mut attempts = Vec::with_capacity(order.len());
        for (position, member) in order {
            let locked = store::forum::lock_in(tx, app, member.attempt, session).await?;
            let b = locked.image.binding;
            if (b.subject, b.version, b.slot, b.generation)
                != (user, work, member.slot, member.generation)
            {
                return Err(LockError::Invalid);
            }
            attempts.push((position, locked));
        }
        attempts.sort_unstable_by_key(|(position, _)| *position);
        Ok(Self {
            fence,
            attempts: attempts.into_iter().map(|(_, locked)| locked).collect(),
        })
    }

    pub(crate) fn images(&self) -> impl ExactSizeIterator<Item = &ReviewImage> {
        self.attempts.iter().map(|locked| &locked.image)
    }

    pub(crate) async fn record_intent(
        self,
        target: Uuid,
        verify_origin: impl FnOnce(&Self) -> Option<i64>,
    ) -> Result<RecordedIntent, StateError> {
        let domain_until = verify_origin(&self).ok_or(StateError::InvalidBinding)?;
        let (tx, app, _, session) = self.fence.parts();
        let binding = self
            .attempts
            .iter()
            .find(|a| a.staged && a.image.binding.attempt == target)
            .ok_or(StateError::InvalidBinding)?
            .image
            .binding;
        let mut until = self
            .attempts
            .iter()
            .filter_map(|a| a.until)
            .fold(domain_until, i64::min);
        let mut files: Vec<_> = self.images().collect();
        files.sort_unstable_by_key(|a| a.binding.slot);
        for image in files {
            let (digest, bytes, format, expiry) = PrivateFiles::lock_community_review_evidence_in(
                self.fence,
                image.binding.slot,
                image.binding.generation,
            )
            .await
            .map_err(|e| {
                if matches!(e, FileError::Missing) {
                    StateError::InvalidBinding
                } else {
                    StateError::Storage
                }
            })?;
            if (digest, i32::try_from(bytes).ok(), ImageFormat::from(format))
                != (image.binding.digest, Some(image.bytes), image.format)
            {
                return Err(StateError::InvalidBinding);
            }
            until = until.min(expiry);
        }
        let ticket = ReviewTicket::issue(app).map_err(|_| StateError::Entropy)?;
        let proof = ForumIntentWrite {
            binding,
            session,
            until,
            digest: ticket.digest_for_storage(),
        };
        let until = store::forum::mark_in(tx, proof)
            .await?
            .ok_or(StateError::InvalidBinding)?;
        Ok(RecordedIntent {
            binding,
            until,
            _ticket: ticket,
        })
    }
}

pub(crate) struct ForumIntentWrite {
    binding: ImageBinding,
    session: i64,
    until: i64,
    digest: [u8; 32],
}

impl ForumIntentWrite {
    pub(crate) fn parts(self) -> (ImageBinding, i64, i64, [u8; 32]) {
        (self.binding, self.session, self.until, self.digest)
    }
}

pub(crate) struct RecordedIntent {
    binding: ImageBinding,
    until: i64,
    _ticket: ReviewTicket,
}

impl RecordedIntent {
    pub(crate) fn binding(&self) -> &ImageBinding {
        &self.binding
    }

    pub(crate) fn until_ms(&self) -> i64 {
        self.until
    }
}
