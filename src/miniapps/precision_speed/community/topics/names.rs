use std::{collections::BTreeMap, sync::LazyLock};

use unicode_normalization::UnicodeNormalization;

const _: () = assert!(
    unicode_normalization::UNICODE_VERSION.0 == 18
        && unicode_normalization::UNICODE_VERSION.1 == 0
        && unicode_normalization::UNICODE_VERSION.2 == 0
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NameError {
    Required,
    Characters,
    Length,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(crate) struct Name {
    pub(crate) display: String,
    pub(crate) key: String,
}

pub(crate) fn normalize_name(input: &str) -> Result<Name, NameError> {
    normalize(input, false)?.ok_or(NameError::Required)
}

pub(crate) fn normalize_query(input: &str) -> Result<Option<Name>, NameError> {
    normalize(input, true)
}

fn normalize(input: &str, query: bool) -> Result<Option<Name>, NameError> {
    if input.len() > 2048 || input.chars().take(513).count() > 512 {
        return Err(NameError::Length);
    }
    let collapsed = input
        .split(white_space)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let name = collapsed
        .strip_prefix('#')
        .map_or(collapsed.as_str(), |name| name.trim_start_matches(' '));
    let display: String = name.nfc().collect();
    if display.is_empty() && query {
        return Ok(None);
    }
    let mut has_base = false;
    let mut accepts_mark = false;
    for point in display.chars() {
        match property(&UCD.characters, point) {
            Kind::Letter => {
                has_base = true;
                accepts_mark = true;
            }
            Kind::Digit => {
                has_base = true;
                accepts_mark = false;
            }
            Kind::Mark if accepts_mark => (),
            _ if point == ' ' || point == '-' => accepts_mark = false,
            _ => return Err(NameError::Characters),
        }
    }
    if !has_base && !query {
        return Err(NameError::Required);
    }
    if !((if query { 1 } else { 2 })..=20).contains(&graphemes(&display)) {
        return Err(NameError::Length);
    }
    let mut folded = String::new();
    for point in display.chars() {
        if let Some(mapping) = UCD.folds.get(&point) {
            folded.push_str(mapping);
        } else {
            folded.push(point);
        }
    }
    let key: String = folded.nfc().collect();
    if key.len() > 2048 || display.len() > 2048 {
        return Err(NameError::Length);
    }
    Ok(Some(Name { display, key }))
}

fn white_space(c: char) -> bool {
    matches!(c, '\u{0009}'..='\u{000D}' | ' ' | '\u{0085}' | '\u{00A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}')
}

#[derive(Clone, Copy, Default)]
enum Kind {
    Letter,
    Digit,
    Mark,
    #[default]
    Other,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Break {
    Extend,
    Spacing,
    Prepend,
    L,
    V,
    T,
    Lv,
    Lvt,
    #[default]
    Other,
}

#[derive(Clone, Copy, Default)]
enum Indic {
    Consonant,
    Extend,
    Linker,
    #[default]
    Other,
}

type Table<T> = Vec<(u32, u32, T)>;

struct Data {
    characters: Table<Kind>,
    breaks: Table<Break>,
    indic: Table<Indic>,
    folds: BTreeMap<char, String>,
}

// 四张派生表与小程序冻结向量共用 Unicode 18.0.0 口径；许可见 UNICODE-LICENSE.txt。
// 来源：小程序 fc3b7d77071c1aceab2bb24dc380f8c2d28c29c0 的 shared/community/topic-name.ts。
// 话题规范键可持久化，不随 Rust 工具链或其他社区文本的 Unicode 版本更新。
static UCD: LazyLock<Data> = LazyLock::new(|| Data {
    characters: ranges(include_str!("characterKindData.txt"), |kind| match kind {
        "letter" => Some(Kind::Letter),
        "digit" => Some(Kind::Digit),
        "mark" => Some(Kind::Mark),
        _ => None,
    }),
    breaks: ranges(include_str!("graphemeBreakData.txt"), |kind| match kind {
        "Extend" => Some(Break::Extend),
        "SpacingMark" => Some(Break::Spacing),
        "Prepend" => Some(Break::Prepend),
        "L" => Some(Break::L),
        "V" => Some(Break::V),
        "T" => Some(Break::T),
        _ => None,
    }),
    indic: ranges(
        include_str!("indicConjunctBreakData.txt"),
        |kind| match kind {
            "Consonant" => Some(Indic::Consonant),
            "Extend" => Some(Indic::Extend),
            "Linker" => Some(Indic::Linker),
            _ => None,
        },
    ),
    folds: include_str!("latinCaseFoldData.txt")
        .split_ascii_whitespace()
        .map(|row| {
            let (key, parts) = row.split_once(':').expect("UCD Case_Folding");
            (scalar(key), parts.split(':').map(scalar).collect())
        })
        .collect(),
});

fn hex(s: &str) -> u32 {
    u32::from_str_radix(s, 16).expect("UCD 十六进制码点")
}
fn scalar(s: &str) -> char {
    char::from_u32(hex(s)).expect("UCD 标量")
}

fn ranges<T: Copy>(data: &str, decode: impl Fn(&str) -> Option<T>) -> Table<T> {
    let mut result = Vec::new();
    for line in data.lines() {
        let (kind, values) = line.split_once(' ').expect("UCD 区间");
        if let Some(kind) = decode(kind) {
            result.extend(values.split_ascii_whitespace().map(|value| {
                let (start, end) = value.split_once('-').unwrap_or((value, value));
                (hex(start), hex(end), kind)
            }));
        }
    }
    result.sort_unstable_by_key(|r| r.0);
    assert!(result.windows(2).all(|pair| pair[0].1 < pair[1].0));
    result
}

fn property<T: Copy + Default>(table: &Table<T>, point: char) -> T {
    let point = point as u32;
    let index = table.partition_point(|range| range.1 < point);
    table
        .get(index)
        .filter(|range| range.0 <= point)
        .map_or_else(T::default, |range| range.2)
}

fn break_of(c: char) -> Break {
    if matches!(c, '\u{AC00}'..='\u{D7A3}') {
        if (c as u32 - 0xAC00).is_multiple_of(28) {
            Break::Lv
        } else {
            Break::Lvt
        }
    } else {
        property(&UCD.breaks, c)
    }
}

// 只接受已验证话题字符；控制符、ZWJ、区域指示符和 emoji 不可能进入分段。
fn graphemes(value: &str) -> usize {
    use Break::{L, Lv, Lvt, T, V};
    let mut count = 0;
    let mut previous = Break::Other;
    let mut linked = false;
    for c in value.chars() {
        let next = break_of(c);
        let indic = property(&UCD.indic, c);
        let join = matches!(
            (previous, next),
            (L, L | V | Lv | Lvt) | (Lv | V, V | T) | (Lvt | T, T)
        ) || matches!(next, Break::Extend | Break::Spacing)
            || previous == Break::Prepend
            || (linked && matches!(indic, Indic::Consonant));
        if count == 0 || !join {
            count += 1;
        }
        // 冻结口径按连接符继承分段状态，元音开头的巴厘连写也算一个字素。
        linked = matches!(indic, Indic::Linker) || (linked && matches!(indic, Indic::Extend));
        previous = next;
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_18_reference_vectors() {
        for (raw, display, key) in [
            ("　#\u{85} 网络\t\n 测速\u{202F}", "网络 测速", "网络 测速"),
            ("Cafe\u{301}", "Café", "café"),
            ("Straße", "Straße", "strasse"),
            ("A\u{30A}\u{301} 线", "Ǻ 线", "ǻ 线"),
            ("İT ΣЯ", "İT ΣЯ", "i\u{307}t ΣЯ"),
            ("각나", "각나", "각나"),
            ("ＡＢ", "ＡＢ", "ａｂ"),
            ("字\u{E0100}形", "字\u{E0100}形", "字\u{E0100}形"),
            ("၁２", "၁２", "၁２"),
            (" - 8 ", "- 8", "- 8"),
            ("q\u{1ADE}x", "q\u{1ADE}x", "q\u{1ADE}x"),
        ] {
            assert_eq!(
                normalize_name(raw),
                Ok(Name {
                    display: display.into(),
                    key: key.into()
                })
            );
        }
        for c in ["𠀀", "q\u{301}", "क्ष", "ᬅ᭄ᬓ", "q\u{1ADE}"] {
            assert_eq!(normalize_name(c), Err(NameError::Length), "{c}");
            assert!(normalize_name(&c.repeat(2)).is_ok());
            assert!(normalize_name(&c.repeat(20)).is_ok());
            assert_eq!(normalize_name(&c.repeat(21)), Err(NameError::Length));
        }
        for raw in [
            "##网络",
            "网络#测速",
            "＃网络",
            "\u{FEFF}网络",
            "网络\u{200B}测速",
            "😀猫",
            "a_b",
            "a—b",
            "2²",
            "\u{301}ab",
            "a-\u{301}b",
            "a \u{301}b",
            "2\u{301}b",
            "a\u{200D}b",
            "a\u{3164}",
        ] {
            assert_eq!(normalize_name(raw), Err(NameError::Characters), "{raw}");
        }
        for raw in ["", " #　", "---", "- -"] {
            assert_eq!(normalize_name(raw), Err(NameError::Required));
        }
        assert_eq!(normalize_query("　"), Ok(None));
        assert!(normalize_query("宽").is_ok());
        assert!(normalize_query("-").is_ok());
        assert_eq!(normalize_query("　#\t"), Ok(None));
    }

    #[test]
    fn combining_marks_cannot_bypass_raw_input_budget() {
        let within = format!("q{}x", "\u{1ade}".repeat(510));
        let over = format!("q{}x", "\u{1ade}".repeat(511));
        assert_eq!(normalize_name(&within).unwrap().display, within);
        assert_eq!(normalize_name(&over), Err(NameError::Length));
        assert_eq!(normalize_name(&" ".repeat(2049)), Err(NameError::Length));
    }
}
