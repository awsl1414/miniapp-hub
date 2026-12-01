use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;
use utoipa::ToSchema;

use super::super::policy::{Error, Field, Issue, MAX_SAFE_INTEGER, Reason, Result, range};

#[derive(Debug, Eq, PartialEq, Clone, Copy, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Category {
    NetworkExperience,
    BroadbandPlan,
}

impl Category {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::NetworkExperience => "networkExperience",
            Self::BroadbandPlan => "broadbandPlan",
        }
    }
}

impl TryFrom<&str> for Category {
    type Error = Error;

    fn try_from(value: &str) -> Result<Self> {
        match value {
            "networkExperience" => Ok(Self::NetworkExperience),
            "broadbandPlan" => Ok(Self::BroadbandPlan),
            _ => Err(Issue::invalid(Field::Category)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Draft {
    pub(crate) id: String,
    pub(crate) text: PostText,
}

impl Draft {
    pub(crate) fn new(id: String, category: Category, title: &str, body: &str) -> Result<Self> {
        Ok(Self {
            id: draft_id(id)?,
            text: PostText {
                category,
                title: text(title, Field::Title, 40)?,
                body: text(body, Field::Body, 1000)?,
            },
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct PostText {
    pub(crate) category: Category,
    pub(crate) title: String,
    pub(crate) body: String,
}

pub(crate) fn draft_id(id: String) -> Result<String> {
    if id.trim().is_empty() || id.contains('\0') {
        return Err(Issue::invalid(Field::DraftId));
    }
    Ok(id)
}

const MAX_TEXT_SCALARS: usize = 2_500;
const MAX_TEXT_BYTES: usize = 4 * MAX_TEXT_SCALARS;

pub(crate) fn reply_text(body: &str) -> Result<String> {
    text(body, Field::Body, 500)
}

fn text(value: &str, field: Field, max: usize) -> Result<String> {
    let normalized = value
        .trim_matches(|c: char| c == '﻿' || (c.is_whitespace() && c != ''))
        .nfc()
        .collect::<String>();
    if normalized.is_empty()
        || normalized.len() > MAX_TEXT_BYTES
        || normalized.chars().take(MAX_TEXT_SCALARS + 1).count() > MAX_TEXT_SCALARS
        || normalized.graphemes(true).take(max + 1).count() > max
    {
        return Err(Error::Invalid(Issue {
            field,
            reason: Reason::Length,
        }));
    }
    if normalized.contains('\0') {
        return Err(Issue::invalid(field));
    }
    Ok(normalized)
}

pub(crate) fn excerpt(body: &str) -> String {
    match body.grapheme_indices(true).nth(120) {
        Some((end, _)) => format!("{}…", &body[..end]),
        None => body.to_owned(),
    }
}

pub(crate) fn expected_revision(value: i64) -> Result<i64> {
    range(value, 1, MAX_SAFE_INTEGER, Field::ExpectedRevision)
}

pub(crate) fn next_revision(value: i64) -> Result<i64> {
    value
        .checked_add(1)
        .filter(|n| *n <= MAX_SAFE_INTEGER)
        .ok_or(Error::Conflict)
}

#[cfg(test)]
use super::super::policy::ReviewFailure;

#[derive(Debug, Serialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub(crate) enum RevisionMode {
    RetryUnchanged,
    Revise(TextPatch),
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct TextPatch {
    pub(crate) category: Option<Category>,
    pub(crate) title: Option<String>,
    pub(crate) body: Option<String>,
}

impl TextPatch {
    pub(crate) fn new(
        category: Option<Category>,
        title: Option<&str>,
        body: Option<&str>,
    ) -> Result<Self> {
        if category.is_none() && title.is_none() && body.is_none() {
            return Err(Issue::invalid(Field::Input));
        }
        Ok(Self {
            category,
            title: title
                .map(|value| text(value, Field::Title, 40))
                .transpose()?,
            body: body
                .map(|value| text(value, Field::Body, 1000))
                .transpose()?,
        })
    }
}

impl RevisionMode {
    #[cfg(test)]
    pub(crate) fn apply(&self, before: PostText, failure: &ReviewFailure) -> Result<PostText> {
        match (self, failure) {
            (Self::RetryUnchanged, ReviewFailure::Unavailable(_)) => Ok(before),
            (Self::Revise(patch), ReviewFailure::Rejected(fields))
                if fields.iter().all(|field| match field {
                    Field::Title => patch
                        .title
                        .as_ref()
                        .is_some_and(|value| *value != before.title),
                    Field::Body => patch
                        .body
                        .as_ref()
                        .is_some_and(|value| *value != before.body),
                    _ => false,
                }) =>
            {
                Ok(PostText {
                    category: patch.category.unwrap_or(before.category),
                    title: patch.title.clone().unwrap_or(before.title),
                    body: patch.body.clone().unwrap_or(before.body),
                })
            }
            _ => Err(Error::Conflict),
        }
    }
}

pub(crate) struct VersionReview {
    pub(crate) state: &'static str,
    pub(crate) fields: serde_json::Value,
}

impl VersionReview {
    #[cfg(test)]
    pub(super) fn text(failure: Option<&ReviewFailure>) -> Result<Self> {
        let (state, fields) = match failure {
            None => ("published", &[][..]),
            Some(ReviewFailure::Rejected(fields)) => ("rejected", fields.as_slice()),
            Some(ReviewFailure::Unavailable(fields)) => ("reviewUnavailable", fields.as_slice()),
        };
        Ok(Self {
            state,
            fields: serde_json::to_value(fields).map_err(|_| Error::Storage)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CATEGORY: Category = Category::NetworkExperience;

    #[test]
    fn input_uses_nfc_and_counts_extended_graphemes() {
        let family = "👩‍👩‍👧‍👧";
        let title = family.repeat(40);
        let draft = Draft::new("d".into(), CATEGORY, &format!(" {title} "), "e\u{301}").unwrap();
        assert_eq!(draft.text.title, title);
        assert_eq!(draft.text.body, "é");
        assert!(Draft::new("d".into(), CATEGORY, &family.repeat(41), "有效").is_err());
        assert!(reply_text(&family.repeat(501)).is_err());
        assert!(reply_text(&family.repeat(400)).is_err());
        assert!(reply_text(&family.repeat(350)).is_ok());
        assert_eq!(
            excerpt(&family.repeat(121)),
            format!("{}…", family.repeat(120))
        );
    }

    #[test]
    fn revision_changes_rejected_fields_and_preserves_unavailable_content() {
        let before = Draft::new("d".into(), CATEGORY, "标题", "正文")
            .unwrap()
            .text;
        let revision = RevisionMode::Revise(TextPatch::new(None, Some("新标题"), None).unwrap());
        let rejected = ReviewFailure::Rejected(vec![Field::Title]);
        assert!(revision.apply(before.clone(), &rejected).is_ok());
        assert!(
            RevisionMode::RetryUnchanged
                .apply(before.clone(), &rejected)
                .is_err()
        );
        let unavailable = ReviewFailure::Unavailable(vec![Field::Body]);
        assert_eq!(
            RevisionMode::RetryUnchanged
                .apply(before.clone(), &unavailable)
                .unwrap(),
            before
        );
        assert!(revision.apply(before, &unavailable).is_err());
    }
}
