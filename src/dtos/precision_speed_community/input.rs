use serde::{Deserialize, Deserializer};
use serde_json::Value;
use utoipa::{IntoParams, ToSchema};

use crate::miniapps::precision_speed::community::{
    policy::{Field, Issue, MAX_SAFE_INTEGER, Result, decimal},
    posts::submission::{Category, Draft, expected_revision, reply_text},
};

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub(crate) struct FeedQuery {
    pub(crate) category: Option<Category>,
    #[param(value_type = Option<u8>, minimum = 1, maximum = 50, default = 20)]
    pub(crate) limit: Option<String>,
    pub(crate) cursor: Option<String>,
}

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(crate) struct PageQuery {
    #[param(value_type = Option<u8>, minimum = 1, maximum = 50, default = 20)]
    pub(crate) limit: Option<String>,
    pub(crate) cursor: Option<String>,
}

impl PageQuery {
    pub(crate) fn limit(&self) -> Result<usize> {
        self.limit.as_deref().map_or(Ok(20), |raw| {
            decimal(raw, 1, 50, Field::Limit).map(|n| n as usize)
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NoQuery {}

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub(crate) struct RemoveQuery {
    #[param(value_type = i64, minimum = 1, maximum = 9007199254740991i64)]
    pub(crate) expected_revision: String,
    pub(crate) unpublished_only: Option<String>,
}

impl RemoveQuery {
    pub(crate) fn validated(self) -> Result<(i64, bool)> {
        let revision = decimal(
            &self.expected_revision,
            1,
            MAX_SAFE_INTEGER,
            Field::ExpectedRevision,
        )?;
        let only = match self.unpublished_only.as_deref() {
            None => false,
            Some("true") => true,
            _ => return Err(Issue::invalid(Field::UnpublishedOnly)),
        };
        Ok((revision, only))
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct CreatePost {
    draft_id: String,
    category: Category,
    /// 裁剪及 NFC 后为 1–40 个扩展字素。
    #[schema(min_length = 1)]
    title: String,
    /// 裁剪及 NFC 后为 1–1000 个扩展字素。
    #[schema(min_length = 1)]
    body: String,
    #[schema(max_items = 0)]
    image_ids: Vec<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(max_items = 0)]
    topics: Option<Vec<Value>>,
    #[serde(default, deserialize_with = "present")]
    /// 文字阶段不接受此字段。
    score_report: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    #[schema(ignore)]
    score_evidence: Option<Value>,
}

impl CreatePost {
    pub(crate) fn validated(self) -> Result<Draft> {
        validate_rich_fields(
            self.image_ids,
            self.topics,
            self.score_report,
            self.score_evidence,
        )?;
        Draft::new(self.draft_id, self.category, &self.title, &self.body)
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct RevisePost {
    draft_id: String,
    category: Category,
    /// 裁剪及 NFC 后为 1–40 个扩展字素。
    #[schema(min_length = 1)]
    title: String,
    /// 裁剪及 NFC 后为 1–1000 个扩展字素。
    #[schema(min_length = 1)]
    body: String,
    #[schema(max_items = 0)]
    image_ids: Vec<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(max_items = 0)]
    topics: Option<Vec<Value>>,
    #[serde(default, deserialize_with = "present")]
    /// 文字阶段不接受此字段。
    score_report: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    #[schema(ignore)]
    score_evidence: Option<Value>,
    #[schema(minimum = 1, maximum = 9007199254740991i64)]
    expected_revision: i64,
    #[serde(default, deserialize_with = "present")]
    /// 文字阶段不接受此字段。
    reuse_confirmed_attachment: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    /// 出现时只允许 true，并且不能同时传 topics。
    retry_unchanged: Option<bool>,
}

impl RevisePost {
    pub(crate) fn validated(self) -> Result<(Draft, i64, bool)> {
        if self.reuse_confirmed_attachment.is_some() {
            return Err(Issue::unsupported(Field::ReuseConfirmedAttachment));
        }
        let has_topics = self.topics.is_some();
        validate_rich_fields(
            self.image_ids,
            self.topics,
            self.score_report,
            self.score_evidence,
        )?;
        if self.retry_unchanged == Some(false) || (self.retry_unchanged.is_some() && has_topics) {
            return Err(Issue::invalid(Field::RetryUnchanged));
        }
        Ok((
            Draft::new(self.draft_id, self.category, &self.title, &self.body)?,
            expected_revision(self.expected_revision)?,
            self.retry_unchanged.is_some(),
        ))
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateReply {
    /// 裁剪及 NFC 后为 1–500 个扩展字素。
    #[schema(min_length = 1)]
    body: String,
}

impl CreateReply {
    pub(crate) fn validated(self) -> Result<String> {
        reply_text(&self.body)
    }
}

fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(input).map(Some)
}

fn validate_rich_fields(
    image_ids: Vec<String>,
    topics: Option<Vec<Value>>,
    score_report: Option<Value>,
    score_evidence: Option<Value>,
) -> Result<()> {
    for (provided, field) in [
        (!image_ids.is_empty(), Field::ImageIds),
        (topics.is_some_and(|list| !list.is_empty()), Field::Topics),
        (score_report.is_some(), Field::ScoreReport),
        (score_evidence.is_some(), Field::ScoreEvidence),
    ] {
        if provided {
            return Err(Issue::unsupported(field));
        }
    }
    Ok(())
}
