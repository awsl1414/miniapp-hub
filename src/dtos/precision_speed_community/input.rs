use serde::{Deserialize, Deserializer};
use utoipa::{IntoParams, ToSchema};

use crate::{
    miniapps::precision_speed::community::{
        policy::{Field, Issue, MAX_SAFE_INTEGER, Reason, Result, decimal},
        posts::submission::{Category, Draft, TextPatch, expected_revision, reply_text},
        topics::SelectionInput,
        workflow::topics::TopicSubmission,
    },
    platform::query::{Field as ParsedField, Parser, QueryError, QueryParams, rejected_keys},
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

// 查询参数不走 serde：`deny_unknown_fields` 的报错文本只是实现细节，拿不到
// 稳定的键名。下面每个 `parse` 用同一个游标，未知键与非法值都变成回显项。

impl QueryParams for TopicSearchQuery {
    fn parse(raw: &str) -> std::result::Result<Self, QueryError> {
        let mut parser = Parser::new(raw);
        let mut query = Self {
            query: None,
            limit: None,
        };
        while let Some(ParsedField { key, value }) = parser.next()? {
            match key.as_str() {
                "query" => {
                    if query.query.replace(value).is_some() {
                        parser.invalid("query");
                    }
                }
                "limit" => {
                    if query.limit.replace(value).is_some() {
                        parser.invalid("limit");
                    }
                }
                _ => parser.unknown(&key),
            }
        }
        parser.finish(query)
    }
}

impl QueryParams for FeedQuery {
    fn parse(raw: &str) -> std::result::Result<Self, QueryError> {
        let mut parser = Parser::new(raw);
        let mut query = Self {
            category: None,
            limit: None,
            cursor: None,
        };
        while let Some(ParsedField { key, value }) = parser.next()? {
            match key.as_str() {
                "category" => match Category::try_from(value.as_str()) {
                    Ok(category) => {
                        if query.category.replace(category).is_some() {
                            parser.invalid("category");
                        }
                    }
                    Err(_) => parser.invalid("category"),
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

impl QueryParams for PageQuery {
    fn parse(raw: &str) -> std::result::Result<Self, QueryError> {
        let mut parser = Parser::new(raw);
        let mut query = Self {
            limit: None,
            cursor: None,
        };
        while let Some(ParsedField { key, value }) = parser.next()? {
            match key.as_str() {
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

impl QueryParams for NoQuery {
    fn parse(raw: &str) -> std::result::Result<Self, QueryError> {
        match rejected_keys(raw)? {
            keys if keys.is_empty() => Ok(Self {}),
            keys => Err(QueryError::Issues(keys)),
        }
    }
}

impl QueryParams for RemoveQuery {
    fn parse(raw: &str) -> std::result::Result<Self, QueryError> {
        let mut parser = Parser::new(raw);
        let mut revision: Option<String> = None;
        let mut only: Option<String> = None;
        while let Some(ParsedField { key, value }) = parser.next()? {
            match key.as_str() {
                "expectedRevision" => {
                    if revision.replace(value).is_some() {
                        parser.invalid("expectedRevision");
                    }
                }
                "unpublishedOnly" => {
                    if only.replace(value).is_some() {
                        parser.invalid("unpublishedOnly");
                    }
                }
                _ => parser.unknown(&key),
            }
        }
        parser.finish(Self {
            // 缺失时留空，交给 `validated` 按 `expectedRevision` 语义拒绝。
            expected_revision: revision.unwrap_or_default(),
            unpublished_only: only,
        })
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
    /// 有序图片槽位。图片能力尚未交付：**提供即 `422 not_implemented`**，不保存、不回显内容。
    #[serde(default, rename = "imageIds")]
    #[schema(value_type = Vec<String>, max_items = 9)]
    image_ids: Provided,
    /// 测速记录附件。附件能力尚未交付：**提供即 `422 not_implemented`**，不保存、不回显内容。
    #[serde(default, rename = "scoreReport")]
    #[schema(value_type = Object)]
    score_report: Provided,
}

impl CreatePost {
    pub(crate) fn validated(self) -> Result<(Draft, Option<Vec<TopicChoice>>)> {
        Ok((
            Draft::new(self.draft_id, self.category, &self.title, &self.body)?,
            self.topics,
        ))
    }

    pub(crate) fn unsupported(&self) -> Vec<Issue> {
        unsupported(&self.image_ids, &self.score_report)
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
        /// 有序图片槽位。图片能力尚未交付：**提供即 `422 not_implemented`**。
        #[serde(default, rename = "imageIds")]
        #[schema(value_type = Vec<String>, max_items = 9)]
        image_ids: Provided,
        /// 测速记录附件。附件能力尚未交付：**提供即 `422 not_implemented`**。
        #[serde(default, rename = "scoreReport")]
        #[schema(value_type = Object)]
        score_report: Provided,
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
        /// 有序图片槽位。图片能力尚未交付：**提供即 `422 not_implemented`**。
        #[serde(default, rename = "imageIds")]
        #[schema(value_type = Vec<String>, max_items = 9)]
        image_ids: Provided,
        /// 测速记录附件。附件能力尚未交付：**提供即 `422 not_implemented`**。
        #[serde(default, rename = "scoreReport")]
        #[schema(value_type = Object)]
        score_report: Provided,
    },
}

impl RevisePost {
    /// 重提与修订一律先拒绝未交付的富字段，避免它们被当成「没有提供」而静默丢弃。
    pub(crate) fn unsupported(&self) -> Vec<Issue> {
        match self {
            Self::RetryUnchanged {
                image_ids,
                score_report,
                ..
            }
            | Self::Revise {
                image_ids,
                score_report,
                ..
            } => unsupported(image_ids, score_report),
        }
    }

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
                ..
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

/// 图片与测速附件的能力尚未交付（B3 媒体、B4 附件，见
/// `docs/miniapps/precision-speed/b3-publication-boundary-decision.md`）。
///
/// 这里只记录「客户端是否提供了该字段」，内容一律不解析也不保存：字段形状、长度、
/// 显式 `[]` 或 `null` 都算提供过。原因是不接受的内容若按字段类型解析，坏形状会先
/// 退化成整单 `422 invalid_input`（`field:"input"`），又把平台缺口说成用户填写错误。
/// 拒绝与回显统一在 [`unsupported`] 里生成，客户端据此显示「该能力尚未实现」。
#[derive(Debug, Default)]
pub(crate) struct Provided {
    present: bool,
}

impl<'de> Deserialize<'de> for Provided {
    fn deserialize<D: Deserializer<'de>>(input: D) -> std::result::Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(input)?;
        Ok(Self { present: true })
    }
}

fn unsupported(image_ids: &Provided, score_report: &Provided) -> Vec<Issue> {
    let mut issues = Vec::new();
    for (present, field) in [
        (image_ids.present, Field::ImageIds),
        (score_report.present, Field::ScoreReport),
    ] {
        if present {
            issues.push(Issue {
                field,
                reason: Reason::Unsupported,
            });
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::query::{KeyIssue, KeyReason};

    fn issues<T: QueryParams>(raw: &str) -> Vec<(String, KeyReason)> {
        match T::parse(raw) {
            Err(QueryError::Issues(issues)) => issues
                .into_iter()
                .map(|issue| (issue.key().to_owned(), issue.reason()))
                .collect(),
            Err(QueryError::Malformed) => panic!("{raw} 不应是编码损坏"),
            Ok(_) => panic!("{raw} 应被拒绝"),
        }
    }

    fn unknown(key: &str) -> (String, KeyReason) {
        (key.to_owned(), KeyReason::Unknown)
    }

    #[test]
    fn feed_query_reports_every_unknown_key_and_bad_enum_value() {
        assert_eq!(issues::<FeedQuery>("extra=1"), [unknown("extra")]);
        assert_eq!(
            issues::<FeedQuery>("_wx_redirect=manual&category=bogus"),
            [
                unknown("_wx_redirect"),
                ("category".into(), KeyReason::Invalid)
            ]
        );
        // 已知键重复出现同样带键名，reason 用 invalid 区分未知键。
        assert_eq!(
            issues::<FeedQuery>("limit=1&limit=2"),
            [("limit".into(), KeyReason::Invalid)]
        );
        let parsed = FeedQuery::parse("category=networkExperience&limit=20&cursor=x")
            .ok()
            .unwrap();
        assert_eq!(parsed.category, Some(Category::NetworkExperience));
        assert_eq!(parsed.limit.as_deref(), Some("20"));
        assert_eq!(parsed.cursor.as_deref(), Some("x"));
        assert_eq!(FeedQuery::parse("").ok().unwrap().category, None);
    }

    #[test]
    fn page_query_reports_unknown_keys_and_duplicates() {
        assert_eq!(issues::<PageQuery>("page=2"), [unknown("page")]);
        assert_eq!(
            issues::<PageQuery>("cursor=a&cursor=b"),
            [("cursor".into(), KeyReason::Invalid)]
        );
        let parsed = PageQuery::parse("limit=5&cursor=y").ok().unwrap();
        assert_eq!(parsed.limit.as_deref(), Some("5"));
        assert_eq!(parsed.cursor.as_deref(), Some("y"));
    }

    #[test]
    fn no_query_accepts_only_an_empty_query_string() {
        assert!(NoQuery::parse("").is_ok());
        assert_eq!(
            issues::<NoQuery>("_wx_redirect=manual"),
            [unknown("_wx_redirect")]
        );
        assert_eq!(
            NoQuery::parse("x=y").err(),
            Some(QueryError::Issues(vec![KeyIssue::new(
                "x",
                KeyReason::Unknown
            )]))
        );
    }

    #[test]
    fn remove_query_reports_unknown_keys_and_bad_flags() {
        assert_eq!(issues::<RemoveQuery>("extra=1"), [unknown("extra")]);
        assert_eq!(
            issues::<RemoveQuery>("expectedRevision=1&expectedRevision=2"),
            [("expectedRevision".into(), KeyReason::Invalid)]
        );
        // 取值语义仍由 `validated` 负责，不在解析层混用键问题。
        let bad = RemoveQuery::parse("expectedRevision=1&unpublishedOnly=yes")
            .ok()
            .unwrap();
        assert_eq!(
            bad.validated(),
            Err(
                crate::miniapps::precision_speed::community::policy::Error::Invalid(
                    crate::miniapps::precision_speed::community::policy::Issue {
                        field: Field::UnpublishedOnly,
                        reason:
                            crate::miniapps::precision_speed::community::policy::Reason::Invalid,
                    }
                )
            )
        );
        let parsed = RemoveQuery::parse("expectedRevision=3&unpublishedOnly=true")
            .ok()
            .unwrap();
        assert_eq!(parsed.expected_revision, "3");
        assert_eq!(parsed.unpublished_only.as_deref(), Some("true"));
    }

    #[test]
    fn topic_search_query_reports_unknown_keys() {
        assert_eq!(issues::<TopicSearchQuery>("extra=1"), [unknown("extra")]);
        let parsed = TopicSearchQuery::parse("query=%E6%B5%8B&limit=5")
            .ok()
            .unwrap();
        assert_eq!(parsed.text(), "测");
        assert_eq!(parsed.limit().ok(), Some(5));
    }

    #[test]
    fn broken_percent_encoding_stays_a_bad_request() {
        for raw in ["limit=%FF", "limit=%", "limit", "limit=1&"] {
            assert_eq!(
                FeedQuery::parse(raw).err(),
                Some(QueryError::Malformed),
                "{raw}"
            );
        }
    }

    fn create(body: &str) -> CreatePost {
        serde_json::from_str(body).expect("应当解成 CreatePost")
    }

    /// 未交付字段只记录「提供过」：形状、长度、显式 `[]`/`null` 都不参与解析，
    /// 否则坏形状会先退化成整单 `invalid_input`，把能力缺口说成用户填写错误。
    #[test]
    fn undelivered_fields_are_detected_without_parsing_their_content() {
        let base = r#""draftId":"d","category":"networkExperience","title":"标题","body":"正文""#;
        assert!(create(&format!("{{{base}}}")).unsupported().is_empty());
        for value in ["[]", "null", "\"不是数组\"", "[1,2]", "[\"a\",\"a\"]"] {
            let body = format!("{{{base},\"imageIds\":{value}}}");
            assert_eq!(
                create(&body).unsupported(),
                vec![Issue {
                    field: Field::ImageIds,
                    reason: Reason::Unsupported,
                }],
                "{value}"
            );
        }
        let both = create(&format!(
            "{{{base},\"scoreReport\":{{\"v\":1}},\"imageIds\":[]}}"
        ));
        assert_eq!(
            both.unsupported(),
            vec![
                Issue {
                    field: Field::ImageIds,
                    reason: Reason::Unsupported,
                },
                Issue {
                    field: Field::ScoreReport,
                    reason: Reason::Unsupported,
                },
            ]
        );
    }

    /// 重提的两个分支都要先拦未交付字段，不能因为 `retryUnchanged` 不读正文而漏判。
    #[test]
    fn revise_modes_reject_undelivered_fields() {
        let retry: RevisePost = serde_json::from_str(
            r#"{"mode":"retryUnchanged","expectedRevision":1,"scoreReport":null}"#,
        )
        .expect("重提应当接受并识别该字段");
        assert_eq!(
            retry.unsupported(),
            vec![Issue {
                field: Field::ScoreReport,
                reason: Reason::Unsupported,
            }]
        );
        let revise: RevisePost = serde_json::from_str(
            r#"{"mode":"revise","expectedRevision":2,"title":"新标题","imageIds":["a"]}"#,
        )
        .expect("修订应当接受并识别该字段");
        assert_eq!(
            revise.unsupported(),
            vec![Issue {
                field: Field::ImageIds,
                reason: Reason::Unsupported,
            }]
        );
        let plain: RevisePost =
            serde_json::from_str(r#"{"mode":"retryUnchanged","expectedRevision":1}"#)
                .expect("纯文字重提保持原契约");
        assert!(plain.unsupported().is_empty());
    }
}
