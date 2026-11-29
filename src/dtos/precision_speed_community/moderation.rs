use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::miniapps::precision_speed::community::{
    policy::{Field, MAX_SAFE_INTEGER, Result, decimal, range},
    posts::{removal::TargetKind, submission::Category},
};

#[derive(Clone, Copy, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ReportReason {
    Spam,
    PersonalInfo,
    Inappropriate,
    Other,
}

impl ReportReason {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Spam => "spam",
            Self::PersonalInfo => "personalInfo",
            Self::Inappropriate => "inappropriate",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ReportState {
    Pending,
    Processed,
}

#[derive(Clone, Copy, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Outcome {
    TakenDown,
    TargetRemoved,
}

impl Outcome {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::TakenDown => "takenDown",
            Self::TargetRemoved => "targetRemoved",
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CreateReport {
    pub(crate) target_type: TargetKind,
    pub(crate) target_id: String,
    pub(crate) reason: ReportReason,
}

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(crate) struct ReportQuery {
    pub(crate) state: Option<ReportState>,
    #[param(value_type = Option<u8>, minimum = 1, maximum = 50, default = 20)]
    pub(crate) limit: Option<String>,
    pub(crate) cursor: Option<String>,
}

impl ReportQuery {
    pub(crate) fn limit(&self) -> Result<usize> {
        self.limit.as_deref().map_or(Ok(20), |raw| {
            decimal(raw, 1, 50, Field::Limit).map(|n| n as usize)
        })
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ResolveReport {
    #[schema(minimum = 1, maximum = 9007199254740991i64)]
    expected_target_revision: i64,
}

impl ResolveReport {
    pub(crate) fn revision(self) -> Result<i64> {
        range(
            self.expected_target_revision,
            1,
            MAX_SAFE_INTEGER,
            Field::ExpectedTargetRevision,
        )
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ReportResult {
    Submitted,
    Duplicate,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportConfirmation {
    pub(crate) result: ReportResult,
    pub(crate) report_id: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportItem {
    pub(crate) report_id: String,
    pub(crate) target_type: TargetKind,
    pub(crate) preview: String,
    pub(crate) reason: ReportReason,
    pub(crate) reported_at_ms: i64,
    pub(crate) state: ReportState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) outcome: Option<Outcome>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportDetail {
    #[serde(flatten)]
    pub(crate) item: ReportItem,
    pub(crate) target_revision: i64,
    pub(crate) image_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) post_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) category: Option<Category>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) title: Option<String>,
    pub(crate) body: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Resolution {
    pub(crate) report_id: String,
    pub(crate) state: ReportState,
    pub(crate) outcome: Outcome,
    pub(crate) processed_at_ms: i64,
}
