use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::{
    miniapps::precision_speed::community::{
        policy::{Field, MAX_SAFE_INTEGER, Result, decimal, range},
        posts::{removal::TargetKind, submission::Category},
    },
    platform::query::{Field as ParsedField, Parser, QueryError, QueryParams},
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

impl TryFrom<&str> for ReportState {
    type Error = ();

    fn try_from(value: &str) -> std::result::Result<Self, Self::Error> {
        match value {
            "pending" => Ok(Self::Pending),
            "processed" => Ok(Self::Processed),
            _ => Err(()),
        }
    }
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

// 查询参数不走 serde：`deny_unknown_fields` 的报错文本拿不到键名。
impl QueryParams for ReportQuery {
    fn parse(raw: &str) -> std::result::Result<Self, QueryError> {
        let mut parser = Parser::new(raw);
        let mut query = Self {
            state: None,
            limit: None,
            cursor: None,
        };
        while let Some(ParsedField { key, value }) = parser.next()? {
            match key.as_str() {
                "state" => match ReportState::try_from(value.as_str()) {
                    Ok(state) => {
                        if query.state.replace(state).is_some() {
                            parser.invalid("state");
                        }
                    }
                    Err(()) => parser.invalid("state"),
                },
                "limit" => {
                    if query.limit.replace(value).is_some() {
                        parser.invalid("limit");
                    }
                }
                "cursor" => {
                    if query.cursor.replace(value).is_some() {
                        parser.invalid("cursor");
                    }
                }
                _ => parser.unknown(&key),
            }
        }
        parser.finish(query)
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

#[cfg(test)]
mod query_tests {
    use super::*;
    use crate::platform::query::KeyReason;

    fn issues(raw: &str) -> Vec<(String, KeyReason)> {
        match ReportQuery::parse(raw) {
            Err(QueryError::Issues(issues)) => issues
                .into_iter()
                .map(|issue| (issue.key().to_owned(), issue.reason()))
                .collect(),
            Ok(_) => panic!("{raw} 应被拒绝"),
            Err(QueryError::Malformed) => panic!("{raw} 不应是编码损坏"),
        }
    }

    #[test]
    fn report_query_reports_unknown_keys_and_bad_state() {
        assert_eq!(
            issues("extra=1"),
            [("extra".to_owned(), KeyReason::Unknown)]
        );
        assert_eq!(
            issues("_wx_redirect=manual&state=bogus"),
            [
                ("_wx_redirect".to_owned(), KeyReason::Unknown),
                ("state".to_owned(), KeyReason::Invalid),
            ]
        );
        let parsed = ReportQuery::parse("state=processed&limit=20&cursor=c")
            .ok()
            .unwrap();
        assert!(matches!(parsed.state, Some(ReportState::Processed)));
        assert_eq!(parsed.limit().ok(), Some(20));
        assert_eq!(parsed.cursor.as_deref(), Some("c"));
    }
}
