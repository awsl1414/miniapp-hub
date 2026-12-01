use serde::{Deserialize, Deserializer};
use utoipa::{IntoParams, ToSchema};

use crate::miniapps::precision_speed::community::{
    policy::{Field, Issue, MAX_SAFE_INTEGER, Result, decimal},
    posts::submission::{Category, Draft, RevisionMode, TextPatch, expected_revision, reply_text},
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
}

impl CreatePost {
    pub(crate) fn validated(self) -> Result<Draft> {
        Draft::new(self.draft_id, self.category, &self.title, &self.body)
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
    },
}

impl RevisePost {
    pub(crate) fn validated(self) -> Result<(i64, RevisionMode)> {
        match self {
            Self::RetryUnchanged {
                expected_revision: revision,
            } => Ok((expected_revision(revision)?, RevisionMode::RetryUnchanged)),
            Self::Revise {
                expected_revision: revision,
                category,
                title,
                body,
            } => Ok((
                expected_revision(revision)?,
                RevisionMode::Revise(TextPatch::new(category, title.as_deref(), body.as_deref())?),
            )),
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
