use serde::{Deserialize, Deserializer};
use utoipa::{IntoParams, ToSchema};

use crate::{
    miniapps::precision_speed::community::{
        policy::{
            Error, Field, Issue, LocatedIssue, MAX_IMAGES, MAX_SAFE_INTEGER, Reason, Result,
            decimal,
        },
        posts::{
            attachment::{self, Change},
            submission::{Category, Draft, TextPatch, expected_revision, reply_text},
        },
        topics::SelectionInput,
        workflow::{admission::validate_ids, topics::TopicSubmission},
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
    #[param(value_type = Option<u8>, minimum = 1, maximum = 50, default = 20)]
    limit: Option<String>,
}

impl TopicSearchQuery {
    pub(crate) fn text(&self) -> &str {
        self.query.as_deref().unwrap_or_default()
    }

    pub(crate) fn limit(&self) -> Result<usize> {
        self.limit.as_deref().map_or(Ok(20), |raw| {
            decimal(raw, 1, 50, Field::Limit).map(|n| n as usize)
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
    /// 有序图片槽位：0–9 个互不相同的预留 `imageId`，数组顺序即展示顺序、索引 0 为封面。
    /// 首提省略与 `[]` 都表示无配图。
    #[serde(default, rename = "imageIds")]
    #[schema(value_type = Vec<String>, max_items = 9)]
    image_ids: ImageList,
    /// 测速记录附件：引用本人一条私存成绩，提交时就固化成读数快照。省略表示无附件。
    #[serde(default, rename = "scoreReport")]
    #[schema(value_type = Option<ScoreReport>)]
    score_report: ScoreReportInput,
}

impl CreatePost {
    pub(crate) fn validated(self) -> Result<(Draft, Option<Vec<TopicChoice>>)> {
        Ok((
            Draft::new(self.draft_id, self.category, &self.title, &self.body)?,
            self.topics,
        ))
    }

    /// 有序槽清单：`None` 表示本版没有配图（首提省略与 `[]` 等价）。
    pub(crate) fn images(&self) -> Result<Option<Vec<Uuid>>> {
        Ok(match self.image_ids.ids()? {
            Some(ids) if ids.is_empty() => None,
            other => other,
        })
    }

    /// 本版附件：首提省略与 `null` 都是「没有附件」。
    pub(crate) fn attachment(&self) -> Result<Change> {
        self.score_report.first()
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
        /// 有序图片槽位；省略继承当前版媒体，`[]` 表示清空配图。
        #[serde(default, rename = "imageIds")]
        #[schema(value_type = Vec<String>, max_items = 9)]
        image_ids: ImageList,
        /// 测速记录附件：省略继承当前版，`null` 清空，对象替换。
        #[serde(default, rename = "scoreReport")]
        #[schema(value_type = Option<ScoreReport>)]
        score_report: ScoreReportInput,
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
        /// 有序图片槽位；省略继承当前版媒体，`[]` 表示清空配图。
        #[serde(default, rename = "imageIds")]
        #[schema(value_type = Vec<String>, max_items = 9)]
        image_ids: ImageList,
        /// 测速记录附件：省略继承当前版，`null` 清空，对象替换。
        #[serde(default, rename = "scoreReport")]
        #[schema(value_type = Option<ScoreReport>)]
        score_report: ScoreReportInput,
    },
}

impl RevisePost {
    /// 本版附件：省略继承当前版，`null` 清空，对象替换。
    pub(crate) fn attachment(&self) -> Result<Change> {
        match self {
            Self::RetryUnchanged { score_report, .. } | Self::Revise { score_report, .. } => {
                score_report.revision()
            }
        }
    }

    /// 有序槽清单：`None` 表示省略（继承当前版媒体），`Some([])` 表示清空配图。
    pub(crate) fn images(&self) -> Result<Option<Vec<Uuid>>> {
        match self {
            Self::RetryUnchanged { image_ids, .. } | Self::Revise { image_ids, .. } => {
                image_ids.ids()
            }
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
                image_ids,
                score_report,
                ..
            } => {
                let text = if category.is_some() || title.is_some() || body.is_some() {
                    Some(TextPatch::new(
                        *category,
                        title.as_deref(),
                        body.as_deref(),
                    )?)
                } else if topics.is_some()
                    || !matches!(image_ids, ImageList::Omitted)
                    || score_report.requested()
                {
                    // 只改配图或附件也是一次合法修订：换图、换附件不需要同时改文字。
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

/// `imageIds` 的原始形态：区分「省略」「形状非法」与「数组」。
///
/// 元素先按 JSON 值收下再逐个解析：若直接解成 `Vec<Uuid>`，坏元素会让整包解析失败并落到
/// `field:"input"`，客户端就无法按位置定位是哪张图写错了。数量、重复与归属不在这里判，
/// 统一由域的批校验回`field:"imageIds"` 与零基 `index`。
#[derive(Debug, Default)]
pub(crate) enum ImageList {
    #[default]
    Omitted,
    /// 显式 `null` 与非数组：形状不对，但没有可指的位置。
    Malformed,
    Items(Vec<serde_json::Value>),
}

impl ImageList {
    /// 解析成槽 ID 清单：`None` 表示没提供（首提 = 无配图，修订 = 继承）。
    fn ids(&self) -> Result<Option<Vec<Uuid>>> {
        let items = match self {
            Self::Omitted => return Ok(None),
            Self::Malformed => return Err(Issue::invalid(Field::ImageIds)),
            Self::Items(items) => items,
        };
        let mut parsed = Vec::with_capacity(items.len());
        let mut issues = Vec::new();
        for (index, value) in items.iter().enumerate() {
            match value.as_str().and_then(|raw| Uuid::parse_str(raw).ok()) {
                Some(id) => parsed.push(id),
                None => issues.push(LocatedIssue::at(
                    Field::ImageIds,
                    index.min(MAX_IMAGES),
                    Reason::Invalid,
                )),
            }
        }
        if !issues.is_empty() {
            return Err(Error::Issues(issues));
        }
        // 数量、重复与 nil 与受理共用同一处判据，解析阶段就能回 `422`。
        validate_ids(&parsed)?;
        Ok(Some(parsed))
    }
}

impl<'de> Deserialize<'de> for ImageList {
    fn deserialize<D: Deserializer<'de>>(input: D) -> std::result::Result<Self, D::Error> {
        Ok(match serde_json::Value::deserialize(input)? {
            serde_json::Value::Array(items) => Self::Items(items),
            _ => Self::Malformed,
        })
    }
}

/// 帖子附件引用的本人成绩：`resultId` 是成绩标识，`expectedRevision` 是其
/// `resultRevision`（不透明，不解析为数字）。
///
/// 这张结构只用于声明契约形状；实际解析走 [`ScoreReportInput`]，因为形状问题必须
/// 收成域内的字段级拒绝，而不是整包反序列化失败。
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
#[allow(
    dead_code,
    reason = "字段只供 ToSchema 声明形状，取值走 ScoreReportInput"
)]
pub(crate) struct ScoreReport {
    #[schema(format = "uuid")]
    result_id: String,
    /// 不透明版本令牌，不解析为数字。
    expected_revision: String,
}

/// `scoreReport` 的原始形态：区分「省略」「显式 `null`」与「对象」。
///
/// 修订时省略表示继承当前版附件，显式 `null` 表示清空；两者不能混为一谈，
/// 因此不能用 `Option<Option<T>>`——serde 把两者都解成 `None`。
///
/// 形状不对时先收下再在 [`ScoreReportInput::change`] 里按 `field:"scoreReport"` 拒绝：
/// 若直接按字段类型解析，坏形状会退化成整单 `422 invalid_input`（`field:"input"`），
/// 客户端就无法定位是附件写错了。
#[derive(Debug, Default)]
pub(crate) enum ScoreReportInput {
    #[default]
    Omitted,
    Cleared,
    /// 非对象、缺字段、多余字段或字段类型不对。
    Malformed,
    Reference {
        result_id: String,
        expected_revision: String,
    },
}

impl ScoreReportInput {
    /// 首提：省略与 `null` 都是「本版没有附件」。
    pub(crate) fn first(&self) -> Result<Change> {
        self.change(Change::Clear)
    }

    /// 修订：省略继承当前版，`null` 清空，对象替换。
    pub(crate) fn revision(&self) -> Result<Change> {
        self.change(Change::Inherit)
    }

    /// 客户端是否动了附件；省略以外都算一次显式修改，因此可以单独成一次修订。
    pub(crate) const fn requested(&self) -> bool {
        !matches!(self, Self::Omitted)
    }

    fn change(&self, omitted: Change) -> Result<Change> {
        match self {
            Self::Omitted => Ok(omitted),
            Self::Cleared => Ok(Change::Clear),
            Self::Reference {
                result_id,
                expected_revision,
            } => Ok(Change::Set(attachment::Reference {
                result_id: result_uuid(result_id)?,
                expected_revision: revision_token(expected_revision)?,
            })),
            Self::Malformed => Err(Issue::invalid(Field::ScoreReport)),
        }
    }
}

/// `resultId` 必须是规范小写连字符形式：同一条成绩只接受一种写法。
fn result_uuid(raw: &str) -> Result<Uuid> {
    Uuid::parse_str(raw)
        .ok()
        .filter(|uuid| uuid.to_string() == raw)
        .ok_or_else(|| Issue::invalid(Field::ScoreReport))
}

/// 成绩版本令牌是不透明字符串，只约束可用字符与长度，不在这里解析语义。
fn revision_token(raw: &str) -> Result<String> {
    let valid = (1..=128).contains(&raw.len())
        && raw
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
    valid
        .then(|| raw.to_owned())
        .ok_or_else(|| Issue::invalid(Field::ScoreReport))
}

impl<'de> Deserialize<'de> for ScoreReportInput {
    fn deserialize<D: Deserializer<'de>>(input: D) -> std::result::Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(input)?;
        if value.is_null() {
            return Ok(Self::Cleared);
        }
        // 形状问题一律收成 `Malformed`，由调用方按 `field:"scoreReport"` 回 `422`。
        Ok(match serde_json::from_value::<ScoreReport>(value) {
            Ok(ScoreReport {
                result_id,
                expected_revision,
            }) => Self::Reference {
                result_id,
                expected_revision,
            },
            Err(_) => Self::Malformed,
        })
    }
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

    const ID: &str = "0b3a4f1c-1111-4111-8111-111111111111";

    /// `imageIds` 已按有序清单受理：省略与 `[]` 都表示没有清单，数组元素逐个解析成槽 ID。
    #[test]
    fn image_list_is_parsed_per_position() {
        let base = r#""draftId":"d","category":"networkExperience","title":"标题","body":"正文""#;
        assert_eq!(create(&format!("{{{base}}}")).images().unwrap(), None);
        let empty = create(&format!("{{{base},\"imageIds\":[]}}"));
        assert_eq!(
            empty.images().unwrap(),
            None,
            "首提的空数组等价于无配图，不建空版媒体"
        );
        let two = create(&format!(
            "{{{base},\"imageIds\":[\"{ID}\",\"0b3a4f1c-2222-4222-8222-222222222222\"]}}"
        ));
        assert_eq!(two.images().unwrap().unwrap().len(), 2, "顺序即展示顺序");
    }

    /// 元素不是 UUID、显式 `null`、批内重复与超量都按 `field:"imageIds"` 与零基位置回显。
    #[test]
    fn image_list_reports_shape_errors_by_index() {
        let base = r#""draftId":"d","category":"networkExperience","title":"标题","body":"正文""#;
        let issues = |body: &str| match create(body).images() {
            Err(Error::Issues(issues)) => issues,
            // 非数组没有可指的位置，按单条 `field:"imageIds"` 拒绝。
            Err(Error::Invalid(issue)) => vec![LocatedIssue {
                field: issue.field,
                reason: issue.reason,
                index: None,
            }],
            other => panic!("{body} 应当按 imageIds 拒绝：{other:?}"),
        };
        assert_eq!(
            issues(&format!("{{{base},\"imageIds\":[1,\"{ID}\"]}}")),
            vec![LocatedIssue {
                field: Field::ImageIds,
                reason: Reason::Invalid,
                index: Some(0),
            }]
        );
        assert_eq!(
            issues(&format!("{{{base},\"imageIds\":\"不是数组\"}}")),
            vec![LocatedIssue {
                field: Field::ImageIds,
                reason: Reason::Invalid,
                index: None,
            }]
        );
        assert_eq!(
            issues(&format!("{{{base},\"imageIds\":[\"{ID}\",\"{ID}\"]}}")),
            vec![LocatedIssue {
                field: Field::ImageIds,
                reason: Reason::Invalid,
                index: Some(1),
            }],
            "重复项指向后出现的位置"
        );
        let over = format!(
            "{{{base},\"imageIds\":[{}]}}",
            vec![format!("\"{ID}\""); 10].join(",")
        );
        assert_eq!(
            issues(&over),
            vec![LocatedIssue {
                field: Field::ImageIds,
                reason: Reason::Length,
                index: Some(MAX_IMAGES),
            }],
            "超量只报首个越界位置"
        );
    }

    /// 附件的三种意图必须分清：省略继承、`null` 清空、对象替换。
    #[test]
    fn revise_attachment_distinguishes_omitted_null_and_reference() {
        let omitted: RevisePost =
            serde_json::from_str(r#"{"mode":"retryUnchanged","expectedRevision":1}"#)
                .expect("纯文字重提保持原契约");
        assert_eq!(omitted.attachment().unwrap(), Change::Inherit);
        assert_eq!(
            omitted.images().unwrap(),
            None,
            "省略 imageIds 在修订里表示继承"
        );
        let cleared: RevisePost = serde_json::from_str(
            r#"{"mode":"retryUnchanged","expectedRevision":1,"scoreReport":null}"#,
        )
        .expect("显式 null 是清空");
        assert_eq!(cleared.attachment().unwrap(), Change::Clear);
        let replaced: RevisePost = serde_json::from_str(&format!(
            r#"{{"mode":"retryUnchanged","expectedRevision":1,"scoreReport":{{"resultId":"{ID}","expectedRevision":"rev-1"}}}}"#
        ))
        .expect("引用本人一条成绩");
        assert_eq!(
            replaced.attachment().unwrap(),
            Change::Set(attachment::Reference {
                result_id: Uuid::parse_str(ID).unwrap(),
                expected_revision: "rev-1".into(),
            })
        );
        let clear: RevisePost =
            serde_json::from_str(r#"{"mode":"retryUnchanged","expectedRevision":1,"imageIds":[]}"#)
                .expect("清空配图是一次合法修订");
        assert_eq!(clear.images().unwrap(), Some(vec![]));
    }

    /// 坏形状一律指向 `scoreReport`，不能退化成整包的 `field:"input"`。
    #[test]
    fn malformed_attachment_points_at_the_score_report_field() {
        for malformed in [
            format!(r#"{{"resultId":"{ID}"}}"#),
            format!(r#"{{"resultId":"{ID}","expectedRevision":"rev","extra":1}}"#),
            r#"{"resultId":"not-a-uuid","expectedRevision":"rev"}"#.to_owned(),
            format!(r#"{{"resultId":"{ID}","expectedRevision":""}}"#),
            r#""文本""#.to_owned(),
        ] {
            let raw = format!(
                r#"{{"mode":"retryUnchanged","expectedRevision":1,"scoreReport":{malformed}}}"#
            );
            let parsed: RevisePost = serde_json::from_str(&raw).expect("形状由域内判定");
            assert!(
                matches!(
                    parsed.attachment(),
                    Err(Error::Invalid(Issue {
                        field: Field::ScoreReport,
                        reason: Reason::Invalid,
                    }))
                ),
                "{malformed} 应当按 scoreReport 拒绝"
            );
        }
    }

    /// 首提里省略与 `null` 都是「本版没有附件」。
    #[test]
    fn first_submission_treats_omitted_and_null_as_no_attachment() {
        for body in [
            r#"{"draftId":"d","category":"networkExperience","title":"标题","body":"正文"}"#,
            r#"{"draftId":"d","category":"networkExperience","title":"标题","body":"正文","scoreReport":null}"#,
        ] {
            let parsed: CreatePost = serde_json::from_str(body).expect("首提接受该字段");
            assert_eq!(parsed.attachment().unwrap(), Change::Clear);
        }
    }
}
