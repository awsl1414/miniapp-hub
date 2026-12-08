use sea_orm::{ActiveValue::Set, ConnectionTrait, DatabaseTransaction, prelude::*};

use super::super::{
    policy::{Author, Error, Result},
    posts::removal::Target,
};
use crate::{
    dtos::precision_speed_community::moderation::{Outcome, ReportState, Resolution},
    models::{
        precision_speed_community_moderation_actions as actions,
        precision_speed_community_moderation_cases as cases,
    },
    platform::applications::AppId,
};

const EVIDENCE_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;

impl cases::Model {
    pub(super) async fn find_for_target(
        db: &impl ConnectionTrait,
        app: AppId,
        target: Target,
    ) -> Result<Option<Self>> {
        let predicate = match target {
            Target::Post(id) => cases::Column::PostId.eq(id),
            Target::Reply(id) => cases::Column::ReplyId.eq(id),
        };
        Ok(cases::Entity::find()
            .filter(cases::Column::AppId.eq(app.as_uuid()))
            .filter(predicate)
            .one(db)
            .await?)
    }

    pub(super) async fn find(
        db: &impl ConnectionTrait,
        app: AppId,
        id: Uuid,
        now: i64,
    ) -> Result<Self> {
        cases::Entity::find_by_id(id)
            .filter(cases::Column::AppId.eq(app.as_uuid()))
            .one(db)
            .await?
            .filter(|row| row.retained(now))
            .ok_or(Error::NotFound)
    }

    pub(super) async fn create(
        tx: &DatabaseTransaction,
        app: AppId,
        target: Target,
        preview: String,
        revision: i64,
    ) -> Result<Self> {
        let (post_id, reply_id) = match target {
            Target::Post(id) => (Some(id), None),
            Target::Reply(id) => (None, Some(id)),
        };
        Ok(cases::ActiveModel {
            id: Set(Uuid::new_v4()),
            app_id: Set(app.as_uuid()),
            post_id: Set(post_id),
            reply_id: Set(reply_id),
            preview: Set(preview),
            target_revision: Set(revision),
            ..Default::default()
        }
        .insert(tx)
        .await?)
    }

    pub(super) fn retained(&self, now: i64) -> bool {
        self.purge_at_ms.is_none_or(|expires| expires > now)
    }

    pub(super) fn closed(&self) -> bool {
        self.outcome.is_some()
    }

    pub(super) fn target(&self) -> Result<Target> {
        match (self.post_id, self.reply_id) {
            (Some(id), None) => Ok(Target::Post(id)),
            (None, Some(id)) => Ok(Target::Reply(id)),
            _ => Err(Error::Storage),
        }
    }

    pub(super) async fn close(
        self,
        tx: &DatabaseTransaction,
        actor: Author,
        revision: i64,
        outcome: Outcome,
        now: i64,
    ) -> Result<Self> {
        actions::ActiveModel {
            id: Set(Uuid::new_v4()),
            app_id: Set(actor.app.as_uuid()),
            case_id: Set(self.id),
            actor_id: Set(actor.user),
            processed_at_ms: Set(now),
        }
        .insert(tx)
        .await?;
        let mut row: cases::ActiveModel = self.into();
        row.target_revision = Set(revision);
        row.outcome = Set(Some(outcome.as_str().into()));
        row.processed_at_ms = Set(Some(now));
        row.purge_at_ms = Set(Some(now + EVIDENCE_TTL_MS));
        Ok(row.update(tx).await?)
    }

    pub(super) fn state(&self) -> Result<(ReportState, Option<Outcome>)> {
        match self.outcome.as_deref() {
            None => Ok((ReportState::Pending, None)),
            Some("takenDown") => Ok((ReportState::Processed, Some(Outcome::TakenDown))),
            Some("targetRemoved") => Ok((ReportState::Processed, Some(Outcome::TargetRemoved))),
            _ => Err(Error::Storage),
        }
    }

    pub(super) fn resolution(&self, report: Uuid) -> Result<Resolution> {
        let (state, outcome) = self.state()?;
        Ok(Resolution {
            report_id: report.to_string(),
            state,
            outcome: outcome.ok_or(Error::Storage)?,
            processed_at_ms: self.processed_at_ms.ok_or(Error::Storage)?,
        })
    }
}
