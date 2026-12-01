use sea_orm::prelude::Uuid;

use super::{
    consent::{ApprovedNotice, Generation, Grant, ReportingConsent},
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
    pub consent_revision: &'a Revision,
    pub summary: &'a Summary,
}

pub(crate) struct ReportingRegistration<'a> {
    pub deployment: Uuid,
    pub app: crate::platform::applications::AppId,
    pub node: &'a str,
    pub method: &'a str,
    pub method_revision: &'a Revision,
    pub valid_from_ms: u64,
    pub ends_at_ms: u64,
    pub max_readings: [u64; 3],
}

pub(crate) struct ReportingPolicy {
    pub notice: ApprovedNotice,
    pub retention_ms: u64,
    pub max_future_skew_ms: u64,
    pub max_submit_age_ms: u64,
}

pub(crate) struct SaveContext<'a> {
    pub now: TransactionTime,
    pub actor: &'a CurrentActor<'a>,
    pub consent: &'a ReportingConsent,
    pub notice: Option<&'a ApprovedNotice>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ProposedSave<'a> {
    pub key: SaveKey,
    pub generation: &'a Generation,
    pub summary: &'a Summary,
    pub digest: SummaryDigest,
    pub method_revision: &'a Revision,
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
    pub generation: &'a Generation,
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
            && original.generation == &self.consent.generation
            && self.notice.is_some_and(|notice| {
                self.consent
                    .active_grant(self.actor, &original.generation.revision, notice, self.now)
                    .is_ok()
            })
            && original.applied_at_ms <= self.now.ms()
    }

    pub(crate) fn receipt(&self, key: SaveKey, slot: SaveSlot<'_>) -> ReceiptView {
        // 读原动作不要求新收政策或重放窗仍开放，但仍需原代次及回执读取窗。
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
        new_admission: Option<(&ReportingPolicy, &ReportingRegistration<'a>)>,
    ) -> Result<SaveDecision<'a>, Denial> {
        let key = SaveKey {
            origin: self.actor.scope(),
            round: input.round,
        };
        let notice = self.notice.ok_or(Denial::Unavailable)?;
        let grant =
            self.consent
                .active_grant(self.actor, input.consent_revision, notice, self.now)?;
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
        let (policy, registration) = new_admission.ok_or(Denial::Unavailable)?;
        if &policy.notice != notice {
            return Err(Denial::Unavailable);
        }
        self.propose(key, input.summary, grant, policy, registration)
            .map(SaveDecision::Propose)
    }

    fn propose<'a>(
        &'a self,
        key: SaveKey,
        summary: &'a Summary,
        grant: &Grant,
        policy: &ReportingPolicy,
        registration: &ReportingRegistration<'a>,
    ) -> Result<ProposedSave<'a>, Denial> {
        if policy.max_submit_age_ms == 0 || registration.ends_at_ms > MAX_SAFE {
            return Err(Denial::Unavailable);
        }
        let now = self.now.ms();
        let completed = summary.completed_at_ms();
        let (node, method) = summary.node_method();
        let submit_until = add_ms(completed, policy.max_submit_age_ms)?;
        let future_limit = add_ms(now, policy.max_future_skew_ms)?;
        let authorization_until = policy
            .notice
            .ends_at_ms
            .min(grant.expires_at_ms)
            .min(self.actor.expires_at_ms());
        let admission_until = submit_until
            .min(authorization_until)
            .min(registration.ends_at_ms);
        if registration.deployment != key.origin.deployment
            || registration.app != key.origin.app
            || (registration.node, registration.method) != (node, method)
            || !(registration.valid_from_ms..registration.ends_at_ms).contains(&completed)
            || !(registration.valid_from_ms..admission_until).contains(&now)
            || !(grant.granted_at_ms..authorization_until).contains(&completed)
            || completed > future_limit
            || summary
                .readings()
                .into_iter()
                .zip(registration.max_readings)
                .any(|(reading, max)| reading > max)
        {
            return Err(Denial::Ineligible);
        }
        let retained_until_ms = add_ms(now, policy.retention_ms)?;
        if retained_until_ms == now {
            return Err(Denial::Unavailable);
        }
        Ok(ProposedSave {
            key,
            generation: &self.consent.generation,
            summary,
            digest: summary.digest(),
            method_revision: registration.method_revision,
            saved_at_ms: now,
            replay_until_ms: admission_until,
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
