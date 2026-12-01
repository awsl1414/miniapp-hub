use sea_orm::prelude::Uuid;

use super::{
    consent::{ApprovedNotice, ExplicitConsent, ReportingConsent},
    scope::{CurrentActor, Denial, Revision, Scope, TransactionTime},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConsentAction {
    Grant,
    Withdraw,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ConsentKey {
    pub scope: Scope,
    pub action: ConsentAction,
    pub id: Uuid,
}

pub(crate) struct OriginalConsent<'a> {
    pub key: ConsentKey,
    pub intent: ExplicitConsent<'a>,
    pub expected: &'a Revision,
    pub after_generation: u64,
    pub applied_at_ms: u64,
    pub lookup_until_ms: u64,
    pub replay_until_ms: u64,
}

impl OriginalConsent<'_> {
    pub(crate) fn visible_to(
        &self,
        actor: &CurrentActor<'_>,
        key: ConsentKey,
        now: TransactionTime,
    ) -> bool {
        // 撤回自身改变授权代次；查证原撤回仍用当前有效身份，不要求已撤回的授权。
        actor.current_at(now)
            && key.scope == actor.scope()
            && key == self.key
            && (self.applied_at_ms..self.lookup_until_ms).contains(&now.ms())
    }
}

pub(crate) enum ConsentSlot<'a> {
    Vacant(ConsentKey),
    Applied(&'a OriginalConsent<'a>),
    UnknownOrTombstone,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ConsentDecision {
    Propose {
        key: ConsentKey,
        next_generation: u64,
    },
    ReturnOriginal,
    Unresolved,
}

pub(crate) struct ConsentInput<'a> {
    pub id: Uuid,
    pub expected: &'a Revision,
    pub intent: ExplicitConsent<'a>,
}

pub(crate) fn decide_consent_action(
    actor: &CurrentActor<'_>,
    consent: &ReportingConsent,
    input: ConsentInput<'_>,
    slot: ConsentSlot<'_>,
    approved: Option<&ApprovedNotice>,
    now: TransactionTime,
) -> Result<ConsentDecision, Denial> {
    if !actor.current_at(now) {
        return Err(Denial::Unauthenticated);
    }
    if actor.scope() != consent.scope {
        return Err(Denial::NotFound);
    }
    let action = match input.intent {
        ExplicitConsent::Grant(_) => ConsentAction::Grant,
        ExplicitConsent::Withdraw => ConsentAction::Withdraw,
    };
    let key = ConsentKey {
        scope: actor.scope(),
        action,
        id: input.id,
    };
    match slot {
        ConsentSlot::Vacant(vacant) if vacant == key => Ok(ConsentDecision::Propose {
            key,
            next_generation: consent.decide_change(
                actor,
                input.expected,
                input.intent,
                approved,
                now,
            )?,
        }),
        ConsentSlot::Applied(original) if original.visible_to(actor, key, now) => {
            // 同键只能复述紧邻的原效果，不能在随后再次同意或撤回后重放旧状态。
            if original.after_generation != consent.generation.sequence
                || now.ms() >= original.replay_until_ms
            {
                return Ok(ConsentDecision::Unresolved);
            }
            if original.intent != input.intent || original.expected != input.expected {
                return Err(Denial::Conflict);
            }
            if matches!(original.intent, ExplicitConsent::Grant(_)) {
                let notice = approved.ok_or(Denial::Unavailable)?;
                consent.active_grant(actor, &consent.generation.revision, notice, now)?;
            }
            Ok(ConsentDecision::ReturnOriginal)
        }
        _ => Ok(ConsentDecision::Unresolved),
    }
}
