use sea_orm::{
    ActiveValue::Set,
    ConnectionTrait, DatabaseTransaction, QueryOrder, QuerySelect,
    prelude::*,
    sea_query::{Expr, ExprTrait},
};

use crate::{
    dtos::precision_speed_community::{
        CursorPage,
        moderation::{Outcome, ReportDetail, ReportItem, ReportReason, ReportState, Resolution},
    },
    models::{
        precision_speed_community_moderation_cases as cases,
        precision_speed_community_moderation_reports as reports,
    },
    platform::applications::AppId,
};

use super::super::{
    policy::{Author, Error, Result},
    posts::{
        Position, Scan,
        removal::{LockedTarget, Target},
    },
};

pub(crate) struct Report {
    report: reports::Model,
    case: cases::Model,
}

impl Report {
    pub(crate) async fn find(
        db: &impl ConnectionTrait,
        app: AppId,
        id: Uuid,
        now: i64,
    ) -> Result<Self> {
        let report = reports::Entity::find_by_id(id)
            .filter(reports::Column::AppId.eq(app.as_uuid()))
            .one(db)
            .await?
            .ok_or(Error::NotFound)?;
        let case = cases::Model::find(db, app, report.case_id, now).await?;
        Ok(Self { report, case })
    }

    pub(crate) async fn duplicate_in(
        tx: &DatabaseTransaction,
        author: Author,
        target: Target,
    ) -> Result<Option<Uuid>> {
        let Some(case) = cases::Model::find_for_target(tx, author.app, target).await? else {
            return Ok(None);
        };
        Ok(reports::Entity::find()
            .filter(reports::Column::AppId.eq(author.app.as_uuid()))
            .filter(reports::Column::CaseId.eq(case.id))
            .filter(reports::Column::ReporterId.eq(author.user))
            .one(tx)
            .await?
            .map(|row| row.id))
    }

    pub(crate) async fn create_in(
        tx: &DatabaseTransaction,
        reporter: Author,
        target: Target,
        locked: &LockedTarget,
        reason: ReportReason,
        now: i64,
    ) -> Result<Uuid> {
        locked.require_reportable(reporter)?;
        let case = match cases::Model::find_for_target(tx, reporter.app, target).await? {
            Some(case) => case,
            None => {
                cases::Model::create(
                    tx,
                    reporter.app,
                    target,
                    locked.preview(),
                    locked.revision(),
                )
                .await?
            }
        };
        let report = reports::ActiveModel {
            id: Set(Uuid::new_v4()),
            app_id: Set(reporter.app.as_uuid()),
            case_id: Set(case.id),
            reporter_id: Set(reporter.user),
            reason: Set(reason.as_str().into()),
            reported_at_ms: Set(now),
        }
        .insert(tx)
        .await?;
        Ok(report.id)
    }

    pub(crate) async fn close_author_removal_in(
        tx: &DatabaseTransaction,
        author: Author,
        target: Target,
        revision: i64,
        now: i64,
    ) -> Result<()> {
        if let Some(case) = cases::Model::find_for_target(tx, author.app, target).await?
            && !case.closed()
        {
            case.close(tx, author, revision, Outcome::TargetRemoved, now)
                .await?;
        }
        Ok(())
    }

    pub(crate) fn target(&self) -> Result<Target> {
        self.case.target()
    }

    /// 被举报的那一版：此后修订推进帖子行，证据版仍按这个版次取证。
    pub(crate) fn target_revision(&self) -> i64 {
        self.case.target_revision
    }

    pub(crate) fn closed(&self) -> bool {
        self.case.closed()
    }

    pub(crate) async fn finish_in(
        self,
        tx: &DatabaseTransaction,
        maintainer: Author,
        revision: i64,
        outcome: Outcome,
        now: i64,
    ) -> Result<Resolution> {
        self.case
            .close(tx, maintainer, revision, outcome, now)
            .await?
            .resolution(self.report.id)
    }

    pub(crate) fn resolution(&self) -> Result<Resolution> {
        self.case.resolution(self.report.id)
    }

    fn item(&self) -> Result<ReportItem> {
        let (state, outcome) = self.case.state()?;
        let reason = match self.report.reason.as_str() {
            "spam" => ReportReason::Spam,
            "personalInfo" => ReportReason::PersonalInfo,
            "inappropriate" => ReportReason::Inappropriate,
            "other" => ReportReason::Other,
            _ => return Err(Error::Storage),
        };
        Ok(ReportItem {
            report_id: self.report.id.to_string(),
            target_type: self.case.target()?.kind(),
            preview: self.case.preview.clone(),
            reason,
            reported_at_ms: self.report.reported_at_ms,
            state,
            outcome,
        })
    }

    pub(crate) async fn detail(self, db: &impl ConnectionTrait) -> Result<ReportDetail> {
        let app = AppId::new(self.case.app_id).map_err(|_| Error::Storage)?;
        let evidence = self.target()?.evidence(db, app).await?;
        let item = self.item()?;
        let (post_id, category, title) = match evidence.post {
            Some((id, category, title)) => (Some(id.to_string()), Some(category), Some(title)),
            None => (None, None, None),
        };
        Ok(ReportDetail {
            item,
            post_id,
            category,
            title,
            body: evidence.body,
            // 移除会推进帖子行的修订，但案件对应的是被举报的公开版。
            target_revision: self.case.target_revision,
        })
    }

    pub(crate) async fn page(
        db: &impl ConnectionTrait,
        app: AppId,
        scan: Scan,
        state: Option<ReportState>,
        now: i64,
    ) -> Result<CursorPage<ReportItem>> {
        use reports::Column as C;
        let mut candidates = reports::Entity::find()
            .filter(C::AppId.eq(app.as_uuid()))
            .filter(C::ReportedAtMs.lte(scan.as_of_ms))
            .order_by_desc(C::ReportedAtMs)
            .order_by_desc(C::Id)
            .limit(scan.fetch_limit());
        if let Some(Position(ms, id)) = scan.after {
            candidates = candidates.filter(
                Expr::tuple([C::ReportedAtMs.into_expr(), C::Id.into_expr()])
                    .lt(Expr::tuple([Expr::val(ms), Expr::val(id)])),
            );
        }
        let candidates = candidates.find_also_related(cases::Entity).all(db).await?;
        scan.page(candidates, |(report, case)| {
            let pos = Position(report.reported_at_ms, report.id);
            let case = case.ok_or(Error::Storage)?;
            if !case.retained(now)
                || match state {
                    Some(ReportState::Pending) => case.closed(),
                    Some(ReportState::Processed) => !case.closed(),
                    None => false,
                }
            {
                return Ok((pos, None));
            }
            Ok((pos, Some(Self { report, case }.item()?)))
        })
    }
}
