use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;
use utoipa::ToSchema;

use super::super::policy::{
    Error, Field, Issue, MAX_SAFE_INTEGER, Reason, Result, ReviewFailure, range,
};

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

pub(crate) fn reply_text(body: &str) -> Result<String> {
    text(body, Field::Body, 500)
}

fn text(value: &str, field: Field, max: usize) -> Result<String> {
    let normalized = value
        .trim_matches(|c: char| c == '﻿' || (c.is_whitespace() && c != ''))
        .nfc()
        .collect::<String>();
    if normalized.is_empty() || normalized.graphemes(true).take(max + 1).count() > max {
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

pub(crate) fn validate_revision(
    before: &PostText,
    after: &PostText,
    failure: &ReviewFailure,
    retry_unchanged: bool,
) -> Result<()> {
    let allowed = match failure {
        ReviewFailure::Unavailable(_) => before == after,
        ReviewFailure::Rejected(fields) => {
            !retry_unchanged
                && fields.iter().all(|field| match field {
                    Field::Title => before.title != after.title,
                    Field::Body => before.body != after.body,
                    _ => false,
                })
        }
    };
    allowed.then_some(()).ok_or(Error::Conflict)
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
        let after = PostText {
            title: "新标题".into(),
            ..before.clone()
        };
        let rejected = ReviewFailure::Rejected(vec![Field::Title]);
        assert_eq!(
            validate_revision(&before, &before, &rejected, false),
            Err(Error::Conflict)
        );
        assert!(validate_revision(&before, &after, &rejected, false).is_ok());
        assert!(validate_revision(&before, &after, &rejected, true).is_err());
        let unavailable = ReviewFailure::Unavailable(vec![Field::Body]);
        assert!(validate_revision(&before, &before, &unavailable, true).is_ok());
        assert!(validate_revision(&before, &before, &unavailable, false).is_ok());
        assert!(validate_revision(&before, &after, &unavailable, false).is_err());
    }
}
