mod names;
pub(crate) mod reads;
pub(crate) mod storage;

use std::collections::HashSet;

use sea_orm::prelude::Uuid;

pub(crate) use names::{Name, NameError, normalize_query};

const MAX_SELECTIONS: usize = 5;

pub(crate) enum SelectionInput<'a> {
    Id(&'a str),
    Name(&'a str),
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Selection {
    Id(Uuid),
    Name(Name),
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct SelectionError {
    pub(crate) index: usize,
    pub(crate) kind: SelectionErrorKind,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum SelectionErrorKind {
    TooMany,
    InvalidId,
    InvalidName(NameError),
}

pub(crate) fn validate_selections(
    input: &[SelectionInput<'_>],
) -> Result<Vec<Selection>, SelectionError> {
    if input.len() > MAX_SELECTIONS {
        return Err(SelectionError {
            index: MAX_SELECTIONS,
            kind: SelectionErrorKind::TooMany,
        });
    }
    // 保留重复项的原始下标；同应用 ID 查得规范键后才能统一去重。
    input
        .iter()
        .enumerate()
        .map(|(index, item)| {
            match item {
                SelectionInput::Id(raw) => Uuid::parse_str(raw)
                    .map(Selection::Id)
                    .map_err(|_| SelectionErrorKind::InvalidId),
                SelectionInput::Name(raw) => names::normalize_name(raw)
                    .map(Selection::Name)
                    .map_err(SelectionErrorKind::InvalidName),
            }
            .map_err(|kind| SelectionError { index, kind })
        })
        .collect()
}

/// 输入是按原选择顺序排列的规范键；ID 的键必须来自已核验同应用归属的查询。
/// 返回原始下标，便于关联位置化审核结果。
pub(crate) fn first_key_positions<'a>(
    keys: impl IntoIterator<Item = &'a str>,
) -> impl Iterator<Item = usize> {
    let mut seen = HashSet::new();
    keys.into_iter()
        .enumerate()
        .filter_map(move |(index, key)| seen.insert(key).then_some(index))
}

#[cfg(test)]
mod tests;
