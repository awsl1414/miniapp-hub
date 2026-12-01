use super::{
    scope::{CurrentActor, Denial, Revision, Scope, TransactionTime},
    summary::MAX_SAFE,
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Generation {
    pub sequence: u64,
    pub revision: Revision,
}

pub(crate) struct Grant {
    pub notice: Revision,
    pub granted_at_ms: u64,
    pub expires_at_ms: u64,
}

pub(crate) enum ConsentState {
    NotGranted,
    Granted(Grant),
    Withdrawn,
}

pub(crate) struct ReportingConsent {
    pub scope: Scope,
    pub generation: Generation,
    pub state: ConsentState,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ApprovedNotice {
    pub deployment: sea_orm::prelude::Uuid,
    pub app: crate::platform::applications::AppId,
    pub revision: Revision,
    pub ends_at_ms: u64,
}

impl ApprovedNotice {
    fn applies_to(&self, scope: Scope) -> bool {
        self.deployment == scope.deployment && self.app == scope.app
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExplicitConsent<'a> {
    Grant(&'a Revision),
    Withdraw,
}

impl ReportingConsent {
    pub(crate) fn decide_change(
        &self,
        actor: &CurrentActor<'_>,
        expected: &Revision,
        explicit: ExplicitConsent<'_>,
        approved: Option<&ApprovedNotice>,
        now: TransactionTime,
    ) -> Result<u64, Denial> {
        if !actor.current_at(now) {
            return Err(Denial::Unauthenticated);
        }
        if self.scope != actor.scope() {
            return Err(Denial::NotFound);
        }
        if expected != &self.generation.revision {
            return Err(Denial::RevisionConflict);
        }
        if let ExplicitConsent::Grant(seen) = explicit {
            let approved = approved.ok_or(Denial::Unavailable)?;
            if &approved.revision != seen {
                return Err(Denial::NoticeChanged);
            }
            if !approved.applies_to(self.scope)
                || !(now.ms() < approved.ends_at_ms && approved.ends_at_ms <= MAX_SAFE)
            {
                return Err(Denial::Unavailable);
            }
        }
        self.generation
            .sequence
            .checked_add(1)
            .ok_or(Denial::Unavailable)
    }

    pub(crate) fn active_grant(
        &self,
        actor: &CurrentActor<'_>,
        revision: &Revision,
        notice: &ApprovedNotice,
        now: TransactionTime,
    ) -> Result<&Grant, Denial> {
        if !actor.current_at(now) {
            return Err(Denial::Unauthenticated);
        }
        let ConsentState::Granted(grant) = &self.state else {
            return Err(Denial::ConsentRequired);
        };
        if self.scope != actor.scope()
            || !notice.applies_to(self.scope)
            || notice.revision != grant.notice
            || notice.ends_at_ms > MAX_SAFE
            || grant.expires_at_ms > MAX_SAFE
            || !(grant.granted_at_ms..grant.expires_at_ms.min(notice.ends_at_ms))
                .contains(&now.ms())
        {
            return Err(Denial::ConsentRequired);
        }
        if &self.generation.revision != revision {
            return Err(Denial::StaleConsent);
        }
        Ok(grant)
    }
}
