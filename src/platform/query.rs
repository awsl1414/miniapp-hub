//! 严格的查询参数解析与键名回显。
//!
//! 所有入口都拒绝接口未声明的查询键，包括看起来像调试选项的前缀。客户端注入
//! 这类键往往自己看不见（例如微信开发者工具的 `redirect: "manual"` 会追加
//! `_wx_redirect=manual`，真机不追加），所以 422 必须回显具体键名，调用方才
//! 能定位并移除。键名来自客户端，回显前统一收敛长度与字符。

/// 单个回显键名的字节上限。够容纳真实键名，又限制客户端用超长键放大响应。
pub(crate) const MAX_KEY_BYTES: usize = 64;
/// 单次响应回显的键数上限，避免超长查询串被逐条展开。
pub(crate) const MAX_KEYS: usize = 16;
/// 截断标记，让客户端看出键名不完整而不是另一个键。
const TRUNCATED: &str = "...";

/// 键被拒绝的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyReason {
    /// 请求携带了接口未声明的键。
    Unknown,
    /// 已声明的键取值不合法或重复出现。
    Invalid,
}

impl KeyReason {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Invalid => "invalid",
        }
    }
}

/// 一条待回显的查询键问题。键名在构造时已收敛，回显处不必再考虑注入或放大。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeyIssue {
    key: String,
    reason: KeyReason,
}

impl KeyIssue {
    pub(crate) fn new(key: &str, reason: KeyReason) -> Self {
        Self {
            key: echoed(key),
            reason,
        }
    }

    /// 已收敛的键名，可直接回显。
    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    pub(crate) fn reason(&self) -> KeyReason {
        self.reason
    }
}

/// 组装 422 的 `details`。
///
/// 只放接口侧生成的字段和收敛后的客户端键名，因此可以整体公开。
pub(crate) fn details(issues: &[KeyIssue]) -> serde_json::Value {
    let issues: Vec<_> = issues
        .iter()
        .map(|issue| {
            serde_json::json!({
                // 键名描述的是查询串本身，和已知键的 `field` 语义（如 `limit`）分开。
                "field": "query",
                "key": issue.key(),
                "reason": issue.reason().as_str(),
            })
        })
        .collect();
    serde_json::json!({ "issues": issues })
}

/// 不接受任何查询键的入口：无参数通过，其余键逐个记为未知。
///
/// 这类接口本来就不解析这些参数，所以不做百分号解码：原样回显客户端发出的
/// 文本既不会把它当成已声明的字段，也不会因解码失败而丢掉键名。
pub(crate) fn unknown_keys(raw: Option<&str>) -> Vec<KeyIssue> {
    raw.unwrap_or_default()
        .split('&')
        .filter(|part| !part.is_empty())
        .take(MAX_KEYS)
        .map(|part| {
            KeyIssue::new(
                part.split_once('=').map_or(part, |(key, _)| key),
                KeyReason::Unknown,
            )
        })
        .collect()
}

/// 同样不接受查询键，但要求编码可解码（否则 `Malformed`，按 400 处理）。
///
/// 返回被拒绝的键；空清单表示没有参数，调用方应放行。
pub(crate) fn rejected_keys(raw: &str) -> Result<Vec<KeyIssue>, QueryError> {
    let mut parser = Parser::new(raw);
    while let Some(Field { key, .. }) = parser.next()? {
        parser.unknown(&key);
    }
    match parser.finish(()) {
        Ok(()) => Ok(Vec::new()),
        Err(QueryError::Issues(issues)) => Ok(issues),
        Err(error) => Err(error),
    }
}

/// 查询串语法或百分号编码损坏，按 400 处理。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Malformed;

/// 严格解析的结果：要么语法错误，要么带回显项的键问题清单。
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum QueryError {
    Malformed,
    Issues(Vec<KeyIssue>),
}

impl From<Malformed> for QueryError {
    fn from(_: Malformed) -> Self {
        Self::Malformed
    }
}

/// 由 DTO 自己声明已知键。
///
/// 不用 serde 解析查询串：`deny_unknown_fields` 的报错文本只是实现细节，
/// 拿不到稳定的键名，也无法逐条列出多个未知键。
pub(crate) trait QueryParams: Sized {
    fn parse(raw: &str) -> Result<Self, QueryError>;
}

/// 一个已解码的查询字段。
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Field {
    pub(crate) key: String,
    pub(crate) value: String,
}

/// 逐字段遍历查询串的解析游标。
///
/// 已知键的取值判定留在各 DTO：这里只负责解码、记录回显项和限额。
pub(crate) struct Parser<'a> {
    parts: std::str::Split<'a, char>,
    issues: Vec<KeyIssue>,
    stopped: bool,
}

impl<'a> Parser<'a> {
    pub(crate) fn new(raw: &'a str) -> Self {
        Self {
            parts: raw.split('&'),
            issues: Vec::new(),
            // 空的查询串（URI 以 `?` 结尾）不算参数，`&&` 和尾随 `&` 才是语法错误。
            stopped: raw.is_empty(),
        }
    }

    /// 取出下一个已解码的字段；语法或编码损坏返回 `Malformed`。
    ///
    /// 回显项达到上限后停止遍历：调用方随后只会拿到错误。
    pub(crate) fn next(&mut self) -> Result<Option<Field>, QueryError> {
        if self.stopped {
            return Ok(None);
        }
        let Some(raw) = self.parts.next() else {
            return Ok(None);
        };
        if raw.is_empty() {
            return Err(QueryError::Malformed);
        }
        let (key, value) = raw.split_once('=').ok_or(Malformed)?;
        Ok(Some(Field {
            key: decode(key)?,
            value: decode(value)?,
        }))
    }

    pub(crate) fn unknown(&mut self, key: &str) {
        self.record(key, KeyReason::Unknown);
    }

    pub(crate) fn invalid(&mut self, key: &str) {
        self.record(key, KeyReason::Invalid);
    }

    /// 没有回显项时给出解析结果，否则把所有键问题交给调用方。
    pub(crate) fn finish<T>(self, value: T) -> Result<T, QueryError> {
        if self.issues.is_empty() {
            Ok(value)
        } else {
            Err(QueryError::Issues(self.issues))
        }
    }

    fn record(&mut self, key: &str, reason: KeyReason) {
        if self.issues.len() < MAX_KEYS {
            self.issues.push(KeyIssue::new(key, reason));
        } else {
            self.stopped = true;
        }
    }
}

/// 把百分号编码的字段解码成 UTF-8 文本。
///
/// 表单解码会容忍坏百分号和无效 UTF-8，接口需要区分编码损坏与字段不合法。
pub(crate) fn decode(raw: &str) -> Result<String, Malformed> {
    let decoded = decoded_bytes(raw).collect::<Result<Vec<_>, _>>()?;
    String::from_utf8(decoded).map_err(|_| Malformed)
}

fn decoded_bytes(raw: &str) -> impl Iterator<Item = Result<u8, Malformed>> + '_ {
    let mut bytes = raw.bytes();
    let hex = |byte: Option<u8>| {
        byte.and_then(|b| char::from(b).to_digit(16))
            .map(|digit| digit as u8)
            .ok_or(Malformed)
    };
    std::iter::from_fn(move || {
        Some(match bytes.next()? {
            b'%' => {
                hex(bytes.next()).and_then(|high| hex(bytes.next()).map(|low| (high << 4) | low))
            }
            b'+' => Ok(b' '),
            byte => Ok(byte),
        })
    })
}

/// 收敛客户端键名：只保留可打印 ASCII，超长截断并标记。
fn echoed(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_KEY_BYTES));
    let mut truncated = false;
    for ch in raw.chars() {
        if out.len() == MAX_KEY_BYTES {
            truncated = true;
            break;
        }
        out.push(if ch.is_ascii_graphic() { ch } else { '?' });
    }
    if truncated {
        out.truncate(MAX_KEY_BYTES - TRUNCATED.len());
        out.push_str(TRUNCATED);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issues(raw: Option<&str>) -> Vec<(String, KeyReason)> {
        unknown_keys(raw)
            .into_iter()
            .map(|issue| (issue.key, issue.reason))
            .collect()
    }

    #[test]
    fn absent_and_empty_query_strings_pass_as_no_keys() {
        assert!(issues(None).is_empty());
        assert!(issues(Some("")).is_empty());
        assert!(issues(Some("&&")).is_empty());
        let mut parser = Parser::new("");
        assert_eq!(parser.next(), Ok(None));
        assert_eq!(Parser::new("&&").next().unwrap_err(), QueryError::Malformed);
    }

    #[test]
    fn every_declared_nothing_key_is_reported_individually() {
        assert_eq!(
            issues(Some("_wx_redirect=manual&redirect=manual")),
            [
                ("_wx_redirect".to_owned(), KeyReason::Unknown),
                ("redirect".to_owned(), KeyReason::Unknown),
            ]
        );
    }

    #[test]
    fn echoed_keys_are_bounded_and_printable() {
        let long = "k".repeat(MAX_KEY_BYTES * 4);
        assert_eq!(
            echoed(&long),
            format!("{}{TRUNCATED}", "k".repeat(MAX_KEY_BYTES - TRUNCATED.len()))
        );
        assert_eq!(echoed(&"k".repeat(MAX_KEY_BYTES)).len(), MAX_KEY_BYTES);
        assert_eq!(echoed("a b\nc\u{4e2d}"), "a?b?c?");
        assert_eq!(echoed(""), "");
    }

    #[test]
    fn issue_count_is_capped_and_details_are_public_shape() {
        let raw = (0..MAX_KEYS * 3)
            .map(|index| format!("k{index}=1"))
            .collect::<Vec<_>>()
            .join("&");
        let issues = unknown_keys(Some(&raw));
        assert_eq!(issues.len(), MAX_KEYS);
        assert_eq!(
            details(&issues[..1]),
            serde_json::json!({"issues":[{"field":"query","key":"k0","reason":"unknown"}]})
        );
        assert_eq!(
            details(&[KeyIssue::new("limit", KeyReason::Invalid)]),
            serde_json::json!({"issues":[{"field":"query","key":"limit","reason":"invalid"}]})
        );
    }

    fn drain(raw: &str) -> Result<Vec<Field>, QueryError> {
        let mut parser = Parser::new(raw);
        let mut fields = Vec::new();
        while let Some(field) = parser.next()? {
            fields.push(field);
        }
        Ok(fields)
    }

    #[test]
    fn parser_decodes_fields_and_rejects_syntax_damage() {
        assert_eq!(
            drain("a=%74rue&b=x+y"),
            Ok(vec![
                Field {
                    key: "a".into(),
                    value: "true".into()
                },
                Field {
                    key: "b".into(),
                    value: "x y".into()
                },
            ])
        );
        for raw in ["a", "a=1&", "a=1&&b=2", "a=%", "a=%FF"] {
            assert_eq!(drain(raw), Err(QueryError::Malformed), "{raw}");
        }
    }
}
