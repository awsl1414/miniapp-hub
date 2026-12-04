use sea_orm::prelude::Uuid;

use super::{
    scope::{CurrentActor, Denial, Revision, Scope, Subject, TransactionTime},
    summary::{MAX_SAFE, Summary, SummaryDigest},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SaveKey {
    pub origin: Scope,
    pub round: Uuid,
}

pub(crate) struct SaveInput<'a> {
    pub round: Uuid,
    pub summary: &'a Summary,
}

/// 上报数值政策；由部署配置提供，不再依赖数据库登记行。
pub(crate) struct ReportingPolicy {
    /// 私有保留期，同时也是提交窗：完成后超过它就不再接收。
    pub retention_ms: u64,
    pub max_future_skew_ms: u64,
    /// 下载、上传、时延的上限；超出即判本轮不合格。
    pub max_readings: [u64; 3],
    /// 本部署下发给客户端的下行方式令牌（`direct` 或 `node`）。
    ///
    /// 随每条被接受的成绩一起落库：`methodId` 描述测量方法，不随下载方式变化，
    /// 但“这个数字是从直链还是从节点量到的”必须事后可查——换方式前后同一节点的
    /// 下行样本不是同一个量。它不参与可否接收的判定。
    pub download_source: &'static str,
}

pub(crate) struct SaveContext<'a> {
    pub now: TransactionTime,
    pub actor: &'a CurrentActor<'a>,
    pub policy: &'a ReportingPolicy,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ProposedSave<'a> {
    pub key: SaveKey,
    pub summary: &'a Summary,
    pub digest: SummaryDigest,
    pub method_revision: Revision,
    pub download_source: &'static str,
    pub saved_at_ms: u64,
    pub replay_until_ms: u64,
    pub retained_until_ms: u64,
}

pub(crate) struct PrivateRecord {
    pub owner: Scope,
    pub result_id: Uuid,
    pub revision: Revision,
    pub summary: Summary,
    pub method_revision: Revision,
    pub retained_until_ms: u64,
    pub deleted: bool,
}

impl PrivateRecord {
    fn readable_by(&self, actor: &CurrentActor<'_>, now: TransactionTime) -> bool {
        self.owner == actor.scope() && !self.deleted && now.ms() < self.retained_until_ms
    }
}

pub(crate) struct OriginalSave<'a> {
    pub key: SaveKey,
    pub digest: SummaryDigest,
    pub result_id: Uuid,
    pub applied_at_ms: u64,
    pub receipt_until_ms: u64,
    pub replay_until_ms: u64,
    pub current_record: Option<&'a PrivateRecord>,
}

pub(crate) enum SaveSlot<'a> {
    // 只有事务能证明没有落地且没有防重墓碑时，才能使用 Vacant；查不到回执不等于空槽。
    Vacant(SaveKey),
    Applied(&'a OriginalSave<'a>),
    Tombstone,
    Unresolved,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReceiptView {
    // 完整回执的字段由持久层从原效果读取，不能用请求或当前摘要重新合成。
    OriginalEffect,
    Redacted,
    Unresolved,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SaveDecision<'a> {
    Propose(ProposedSave<'a>),
    ReturnOriginal(ReceiptView),
    Unresolved,
}

impl SaveContext<'_> {
    fn original_is_current(&self, key: SaveKey, original: &OriginalSave<'_>) -> bool {
        key.origin == self.actor.scope()
            && original.key == key
            && original.applied_at_ms <= self.now.ms()
    }

    pub(crate) fn receipt(&self, key: SaveKey, slot: SaveSlot<'_>) -> ReceiptView {
        // 读原动作不要求新政策或重放窗仍开放，但仍需原回执读取窗；部署关停上报也不影响历史回执。
        let SaveSlot::Applied(original) = slot else {
            return ReceiptView::Unresolved;
        };
        if !self.original_is_current(key, original) || self.now.ms() >= original.receipt_until_ms {
            return ReceiptView::Unresolved;
        }
        if original.current_record.is_some_and(|record| {
            record.result_id == original.result_id && record.readable_by(self.actor, self.now)
        }) {
            ReceiptView::OriginalEffect
        } else {
            ReceiptView::Redacted
        }
    }

    pub(crate) fn decide_save<'a>(
        &'a self,
        input: &SaveInput<'a>,
        slot: SaveSlot<'_>,
    ) -> Result<SaveDecision<'a>, Denial> {
        let key = SaveKey {
            origin: self.actor.scope(),
            round: input.round,
        };
        match slot {
            SaveSlot::Applied(original) => {
                if !self.original_is_current(key, original)
                    || self.now.ms() >= original.replay_until_ms
                {
                    return Ok(SaveDecision::Unresolved);
                }
                let receipt = self.receipt(key, SaveSlot::Applied(original));
                if receipt == ReceiptView::Unresolved {
                    return Ok(SaveDecision::Unresolved);
                }
                if original.digest != input.summary.digest() {
                    return Err(Denial::Conflict);
                }
                return Ok(SaveDecision::ReturnOriginal(receipt));
            }
            SaveSlot::Vacant(vacant) if vacant == key => (),
            SaveSlot::Vacant(_) | SaveSlot::Tombstone | SaveSlot::Unresolved => {
                return Ok(SaveDecision::Unresolved);
            }
        }
        self.propose(key, input.summary).map(SaveDecision::Propose)
    }

    fn propose<'a>(
        &'a self,
        key: SaveKey,
        summary: &'a Summary,
    ) -> Result<ProposedSave<'a>, Denial> {
        let now = self.now.ms();
        let completed = summary.completed_at_ms();
        // 提交窗就是保留期：不再单设提交时限，完成后超过保留期即不再接收。
        let submit_until = add_ms(completed, self.policy.retention_ms)?;
        let future_limit = add_ms(now, self.policy.max_future_skew_ms)?;
        if now >= submit_until
            || completed > future_limit
            || summary
                .readings()
                .into_iter()
                .zip(self.policy.max_readings)
                .any(|(reading, max)| reading > max)
        {
            return Err(Denial::Ineligible);
        }
        let retained_until_ms = add_ms(now, self.policy.retention_ms)?;
        if retained_until_ms == now {
            return Err(Denial::Unavailable);
        }
        let method_revision = Revision::parse(summary.node_method().1).ok_or(Denial::Ineligible)?;
        Ok(ProposedSave {
            key,
            summary,
            digest: summary.digest(),
            method_revision,
            download_source: self.policy.download_source,
            saved_at_ms: now,
            replay_until_ms: submit_until,
            retained_until_ms,
        })
    }
}

fn add_ms(start: u64, duration: u64) -> Result<u64, Denial> {
    start
        .checked_add(duration)
        .filter(|end| *end <= MAX_SAFE)
        .ok_or(Denial::Unavailable)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct AttachmentFact<'a> {
    pub result_id: Uuid,
    pub revision: &'a Revision,
    pub summary: &'a Summary,
    pub digest: SummaryDigest,
    pub method_revision: &'a Revision,
}

pub(crate) fn attachment<'a>(
    actor: &CurrentActor<'_>,
    now: TransactionTime,
    result_id: Uuid,
    expected_private_revision: &Revision,
    confirmed: Option<&'a PrivateRecord>,
) -> Result<AttachmentFact<'a>, Denial> {
    if !actor.current_at(now) || !matches!(actor.scope().subject, Subject::Account(_)) {
        return Err(Denial::Unauthenticated);
    }
    let record = confirmed
        .filter(|record| record.result_id == result_id && record.readable_by(actor, now))
        .ok_or(Denial::NotFound)?;
    if &record.revision != expected_private_revision {
        return Err(Denial::RevisionConflict);
    }
    Ok(AttachmentFact {
        result_id: record.result_id,
        revision: &record.revision,
        summary: &record.summary,
        digest: record.summary.digest(),
        method_revision: &record.method_revision,
    })
}
