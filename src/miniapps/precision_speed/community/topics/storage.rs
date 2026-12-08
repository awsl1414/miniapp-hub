use sea_orm::{
    ActiveValue::Set, ColumnTrait, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect, prelude::Uuid,
};
use serde::{Deserialize, Serialize};

use crate::{
    models::{
        precision_speed_community_topic_links as links,
        precision_speed_community_topic_names as catalog,
        precision_speed_community_topic_snapshots as snapshots,
    },
    platform::applications::AppId,
};

use super::{MAX_SELECTIONS, Selection, first_key_positions, names::normalize_name};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PostVersion {
    pub(crate) app: AppId,
    pub(crate) post_id: Uuid,
    pub(crate) revision: i64,
}

impl PostVersion {
    fn key(self) -> (Uuid, Uuid, i64) {
        (self.app.as_uuid(), self.post_id, self.revision)
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("话题选择超过五项")]
    TooManySelections,
    #[error("第 {0} 项话题不属于当前应用或不存在")]
    UnknownTopic(usize),
    #[error("缺少帖子当版话题快照")]
    MissingSnapshot,
    #[error("当版话题快照没有审核通过")]
    UnapprovedSnapshot,
    #[error("当版话题快照无效")]
    InvalidSnapshot,
    #[error("公开话题关联与帖子版本不一致")]
    LinkVersionMismatch,
    #[error("话题数据库操作失败")]
    Db(#[from] DbErr),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Choice {
    pub(crate) position: usize,
    pub(crate) key: String,
    pub(crate) display: String,
    source: ChoiceSource,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
enum ChoiceSource {
    NewName,
    Existing(Uuid),
}

impl ChoiceSource {
    fn existing_id(self) -> Option<Uuid> {
        match self {
            Self::NewName => None,
            Self::Existing(id) => Some(id),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct SubmittedChoice {
    requested: RequestedChoice,
    resolved: Choice,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum RequestedChoice {
    Id(Uuid),
    Name(String),
}

impl From<&Selection> for RequestedChoice {
    fn from(selection: &Selection) -> Self {
        match selection {
            Selection::Id(id) => Self::Id(*id),
            Selection::Name(name) => Self::Name(name.display.clone()),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PreparedSelections {
    version: PostVersion,
    submitted: Vec<SubmittedChoice>,
}

fn selected(submitted: &[SubmittedChoice]) -> impl Iterator<Item = &Choice> {
    first_key_positions(submitted.iter().map(|item| item.resolved.key.as_str()))
        .map(|index| &submitted[index].resolved)
}

impl PreparedSelections {
    pub(crate) fn new_names_for_review(&self) -> impl Iterator<Item = (usize, &str)> {
        selected(&self.submitted)
            .filter(|choice| choice.source == ChoiceSource::NewName)
            .map(|choice| (choice.position, choice.display.as_str()))
    }

    pub(crate) fn for_revision(&self, version: PostVersion) -> Result<Self, Error> {
        if !self.is_next_version(version) {
            return Err(Error::InvalidSnapshot);
        }
        Ok(Self {
            version,
            submitted: self.submitted.clone(),
        })
    }

    fn is_next_version(&self, version: PostVersion) -> bool {
        version.app == self.version.app
            && version.post_id == self.version.post_id
            && self.version.revision.checked_add(1) == Some(version.revision)
    }

    pub(crate) fn fixes_rejected_name(&self, index: usize, revised: &Self) -> Result<bool, Error> {
        if !self.is_next_version(revised.version) {
            return Err(Error::InvalidSnapshot);
        }
        let original = selected(&self.submitted)
            .find(|choice| choice.position == index && choice.source == ChoiceSource::NewName)
            .ok_or(Error::InvalidSnapshot)?;
        Ok(!selected(&revised.submitted).any(|choice| choice.key == original.key))
    }
}

pub(crate) async fn prepare_selections(
    db: &impl ConnectionTrait,
    version: PostVersion,
    input: &[Selection],
) -> Result<PreparedSelections, Error> {
    if input.len() > MAX_SELECTIONS {
        return Err(Error::TooManySelections);
    }
    let app = version.app.as_uuid();
    let mut choices = Vec::with_capacity(input.len());
    for (position, selection) in input.iter().enumerate() {
        let (key, display, source) = match selection {
            Selection::Id(id) => {
                let row = catalog::Entity::find_by_id((app, *id))
                    .one(db)
                    .await?
                    .ok_or(Error::UnknownTopic(position))?;
                (
                    row.normalized_name,
                    row.display_name,
                    ChoiceSource::Existing(row.id),
                )
            }
            Selection::Name(name) => {
                let existing = catalog::Entity::find()
                    .filter(catalog::Column::AppId.eq(app))
                    .filter(catalog::Column::NormalizedName.eq(&name.key))
                    .one(db)
                    .await?;
                existing.map_or_else(
                    || {
                        (
                            name.key.clone(),
                            name.display.clone(),
                            ChoiceSource::NewName,
                        )
                    },
                    |row| {
                        (
                            row.normalized_name,
                            row.display_name,
                            ChoiceSource::Existing(row.id),
                        )
                    },
                )
            }
        };
        choices.push(SubmittedChoice {
            requested: selection.into(),
            resolved: Choice {
                position,
                key,
                display,
                source,
            },
        });
    }
    validate_submitted(&choices)?;
    Ok(PreparedSelections {
        version,
        submitted: choices,
    })
}

fn validate_choices(choices: &[Choice]) -> Result<(), Error> {
    if choices.len() > MAX_SELECTIONS
        || choices.first().is_some_and(|choice| choice.position != 0)
        || choices
            .windows(2)
            .any(|pair| pair[0].position >= pair[1].position)
        || choices
            .iter()
            .any(|choice| choice.position >= MAX_SELECTIONS || !valid_choice(choice))
        || first_key_positions(choices.iter().map(|choice| choice.key.as_str())).count()
            != choices.len()
    {
        return Err(Error::InvalidSnapshot);
    }
    Ok(())
}

fn valid_choice(choice: &Choice) -> bool {
    !choice.source.existing_id().is_some_and(|id| id.is_nil())
        && normalize_name(&choice.display)
            .is_ok_and(|name| name.display == choice.display && name.key == choice.key)
}

fn validate_submitted(items: &[SubmittedChoice]) -> Result<(), Error> {
    if items.len() > MAX_SELECTIONS
        || items.iter().enumerate().any(|(index, item)| {
            let choice = &item.resolved;
            index != choice.position
                || !valid_choice(choice)
                || match &item.requested {
                    RequestedChoice::Id(id) => choice.source != ChoiceSource::Existing(*id),
                    RequestedChoice::Name(display) => !normalize_name(display).is_ok_and(|name| {
                        name.display == *display
                            && name.key == choice.key
                            && (choice.source != ChoiceSource::NewName
                                || name.display == choice.display)
                    }),
                }
        })
    {
        return Err(Error::InvalidSnapshot);
    }
    Ok(())
}

/// 调用方持父帖锁；只有当版 T1 通过后才可冻结审核结果，不再查目录。
pub(crate) async fn freeze_approved_in(
    tx: &DatabaseTransaction,
    prepared: &PreparedSelections,
) -> Result<(), Error> {
    let reviewed = selected(&prepared.submitted).collect::<Vec<_>>();
    store_snapshot_in(
        tx,
        prepared,
        Some(serde_json::to_value(reviewed).map_err(|_| Error::InvalidSnapshot)?),
    )
    .await
}

pub(crate) async fn save_unapproved_in(
    tx: &DatabaseTransaction,
    prepared: &PreparedSelections,
) -> Result<(), Error> {
    store_snapshot_in(tx, prepared, None).await
}

async fn store_snapshot_in(
    tx: &DatabaseTransaction,
    prepared: &PreparedSelections,
    reviewed: Option<serde_json::Value>,
) -> Result<(), Error> {
    let (app, post_id, revision) = prepared.version.key();
    snapshots::Entity::insert(snapshots::ActiveModel {
        app_id: Set(app),
        post_id: Set(post_id),
        revision: Set(revision),
        reviewed_choices: Set(reviewed),
        submitted_choices_v1: Set(Some(
            serde_json::to_value(&prepared.submitted).map_err(|_| Error::InvalidSnapshot)?,
        )),
    })
    .exec(tx)
    .await?;
    Ok(())
}

pub(crate) async fn load_unapproved_snapshot(
    db: &impl ConnectionTrait,
    version: PostVersion,
) -> Result<PreparedSelections, Error> {
    let row = snapshots::Entity::find_by_id(version.key())
        .one(db)
        .await?
        .ok_or(Error::MissingSnapshot)?;
    if row.reviewed_choices.is_some() {
        return Err(Error::InvalidSnapshot);
    }
    let submitted = decode_submitted(row.submitted_choices_v1.ok_or(Error::InvalidSnapshot)?)?;
    Ok(PreparedSelections { version, submitted })
}

fn decode_submitted(value: serde_json::Value) -> Result<Vec<SubmittedChoice>, Error> {
    let submitted: Vec<SubmittedChoice> =
        serde_json::from_value(value).map_err(|_| Error::InvalidSnapshot)?;
    validate_submitted(&submitted)?;
    Ok(submitted)
}

pub(crate) async fn load_approved_snapshot(
    db: &impl ConnectionTrait,
    version: PostVersion,
) -> Result<Vec<Choice>, Error> {
    load_approved(db, version, false).await
}

pub(crate) async fn load_current_approved_snapshot(
    db: &impl ConnectionTrait,
    version: PostVersion,
) -> Result<Vec<Choice>, Error> {
    load_approved(db, version, true).await
}

async fn load_approved(
    db: &impl ConnectionTrait,
    version: PostVersion,
    require_input: bool,
) -> Result<Vec<Choice>, Error> {
    let row = snapshots::Entity::find_by_id(version.key())
        .one(db)
        .await?
        .ok_or(Error::MissingSnapshot)?;
    let submitted = row.submitted_choices_v1.map(decode_submitted).transpose()?;
    if require_input && submitted.is_none() {
        return Err(Error::InvalidSnapshot);
    }
    let choices: Vec<Choice> =
        serde_json::from_value(row.reviewed_choices.ok_or(Error::UnapprovedSnapshot)?)
            .map_err(|_| Error::InvalidSnapshot)?;
    validate_choices(&choices)?;
    if let Some(submitted) = &submitted
        && !selected(submitted).eq(choices.iter())
    {
        return Err(Error::InvalidSnapshot);
    }
    Ok(choices)
}

/// 调用方持有父帖锁并确认当版应公开；事务失败时不能只保留帖子更新。
/// 单个事务只处理一个帖子的公开或解绑，否则需统一预先确定所有话题的锁序。
pub(crate) async fn link_published_in(
    tx: &DatabaseTransaction,
    version: PostVersion,
    published_at_ms: i64,
) -> Result<(), Error> {
    let mut choices = load_approved_snapshot(tx, version).await?;
    let (app, post_id, revision) = version.key();
    // 发布和解绑按相同规范键序取得目录行锁；链接写入仍保留原选择位置。
    choices.sort_unstable_by(|a, b| a.key.cmp(&b.key));
    for choice in choices {
        let topic_id = catalog::Model::link_name_in(
            tx,
            app,
            &choice.key,
            &choice.display,
            choice.source.existing_id(),
            published_at_ms,
        )
        .await?;
        links::Entity::insert(links::ActiveModel {
            app_id: Set(app),
            post_id: Set(post_id),
            topic_id: Set(topic_id),
            revision: Set(revision),
            position: Set(i32::try_from(choice.position).map_err(|_| Error::InvalidSnapshot)?),
            published_at_ms: Set(published_at_ms),
        })
        .exec(tx)
        .await?;
    }
    Ok(())
}

/// 调用方先锁父帖，按旧公开版本解绑，再推进或移除帖子；所有写入必须同事务。
pub(crate) async fn unlink_in(tx: &DatabaseTransaction, version: PostVersion) -> Result<(), Error> {
    let (app, post_id, revision) = version.key();
    let candidates = links::Entity::find()
        .filter(links::Column::AppId.eq(app))
        .filter(links::Column::PostId.eq(post_id))
        .all(tx)
        .await?;
    if candidates.is_empty() {
        return Ok(());
    }
    if candidates.iter().any(|link| link.revision != revision) {
        return Err(Error::LinkVersionMismatch);
    }
    let locked = catalog::Entity::find()
        .filter(catalog::Column::AppId.eq(app))
        .filter(catalog::Column::Id.is_in(candidates.iter().map(|candidate| candidate.topic_id)))
        .order_by_asc(catalog::Column::NormalizedName)
        .lock_exclusive()
        .all(tx)
        .await?;
    let deleted = links::Entity::delete_many()
        .filter(links::Column::AppId.eq(app))
        .filter(links::Column::PostId.eq(post_id))
        .filter(links::Column::Revision.eq(revision))
        .exec(tx)
        .await?;
    if locked.len() != candidates.len() || deleted.rows_affected != candidates.len() as u64 {
        return Err(Error::LinkVersionMismatch);
    }
    for topic in locked {
        topic.unlink_name_in(tx).await?;
    }
    Ok(())
}

/// 必须在同一父帖事务内先清除旧快照，再推进版本；组合外键不允许把旧审核沿用到新版。
pub(crate) async fn clear_snapshot_in(
    tx: &DatabaseTransaction,
    version: PostVersion,
) -> Result<(), Error> {
    snapshots::Entity::delete_by_id(version.key())
        .exec(tx)
        .await?;
    Ok(())
}
