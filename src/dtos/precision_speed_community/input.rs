use serde::{Deserialize, Deserializer};
use utoipa::{IntoParams, ToSchema};

use crate::miniapps::precision_speed::community::{
    policy::{Field, Issue, MAX_SAFE_INTEGER, Result, decimal},
    posts::submission::{Category, Draft, TextPatch, expected_revision, reply_text},
    topics::SelectionInput,
    workflow::topics::TopicSubmission,
};
use sea_orm::prelude::Uuid;

#[derive(Deserialize, ToSchema)]
#[serde(untagged, deny_unknown_fields)]
pub(crate) enum TopicChoice {
    Existing {
        #[serde(rename = "topicId")]
        topic_id: String,
    },
    Name {
        name: String,
    },
}

pub(crate) fn topic_choices(items: &[TopicChoice]) -> Vec<SelectionInput<'_>> {
    items
        .iter()
        .map(|item| match item {
            TopicChoice::Existing { topic_id } => SelectionInput::Id(topic_id),
            TopicChoice::Name { name } => SelectionInput::Name(name),
        })
        .collect()
}

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(crate) struct TopicSearchQuery {
    query: Option<String>,
    #[param(value_type = Option<u8>, minimum = 1, maximum = 20, default = 20)]
    limit: Option<String>,
}

impl TopicSearchQuery {
    pub(crate) fn text(&self) -> &str {
        self.query.as_deref().unwrap_or_default()
    }

    pub(crate) fn limit(&self) -> Result<usize> {
        self.limit.as_deref().map_or(Ok(20), |raw| {
            decimal(raw, 1, 20, Field::Limit).map(|n| n as usize)
        })
    }
}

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
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false, max_items = 5)]
    topics: Option<Vec<TopicChoice>>,
}

impl CreatePost {
    pub(crate) fn validated(self) -> Result<(Draft, Option<Vec<TopicChoice>>)> {
        Ok((
            Draft::new(self.draft_id, self.category, &self.title, &self.body)?,
            self.topics,
        ))
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(
    tag = "mode",
    deny_unknown_fields,
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum RevisePost {
    RetryUnchanged {
        #[serde(rename = "expectedRevision")]
        #[schema(minimum = 1, maximum = 9007199254740991i64)]
        expected_revision: i64,
    },
    Revise {
        #[serde(rename = "expectedRevision")]
        #[schema(minimum = 1, maximum = 9007199254740991i64)]
        expected_revision: i64,
        #[serde(default, deserialize_with = "present")]
        #[schema(nullable = false)]
        category: Option<Category>,
        #[serde(default, deserialize_with = "present")]
        #[schema(nullable = false, min_length = 1)]
        title: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[schema(nullable = false, min_length = 1)]
        body: Option<String>,
        #[serde(default, deserialize_with = "present")]
        #[schema(nullable = false, max_items = 5)]
        topics: Option<Vec<TopicChoice>>,
    },
}

impl RevisePost {
    pub(crate) fn choices(&self) -> Option<Vec<SelectionInput<'_>>> {
        match self {
            Self::Revise { topics, .. } => topics.as_deref().map(topic_choices),
            Self::RetryUnchanged { .. } => None,
        }
    }

    pub(crate) fn validated<'a>(
        &self,
        post_id: Uuid,
        topics: Option<&'a [SelectionInput<'a>]>,
    ) -> Result<TopicSubmission<'a>> {
        match self {
            Self::RetryUnchanged {
                expected_revision: revision,
            } => Ok(TopicSubmission::Retry {
                post_id,
                expected: expected_revision(*revision)?,
            }),
            Self::Revise {
                expected_revision: revision,
                category,
                title,
                body,
                ..
            } => {
                let text = if category.is_some() || title.is_some() || body.is_some() {
                    Some(TextPatch::new(
                        *category,
                        title.as_deref(),
                        body.as_deref(),
                    )?)
                } else if topics.is_some() {
                    None
                } else {
                    return Err(Issue::invalid(Field::Input));
                };
                Ok(TopicSubmission::Revise {
                    post_id,
                    expected: expected_revision(*revision)?,
                    text,
                    topics,
                })
            }
        }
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
