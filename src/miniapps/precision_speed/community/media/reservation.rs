use super::*;
use crate::platform::{
    auth::Sessions,
    storage::{
        CommunityFiles, FileError, FileReference, PrivateFiles, Purpose, SealedFile, Slot,
        UploadForm,
        images::{InputFormat, MAX_INPUT_BYTES},
    },
};
use loco_rs::app::AppContext;
use sea_orm::{ConnectionTrait, DbBackend, FromQueryResult, Statement, Value};
use std::collections::HashSet;

use super::super::policy::{Issue, LocatedIssue, MAX_IMAGES, Reason};

#[cfg(test)]
#[path = "../../../../../tests/fixtures/precision_speed/community/media/reservations_b2.rs"]
mod tests;

const TABLE: &str = "precision_speed_community_media_reservations";

#[derive(Clone, Copy)]
pub(crate) struct DraftSource<'a> {
    pub draft: &'a str,
    pub expected_revision: Option<i64>,
}

#[derive(Serialize)]
pub(crate) struct ImageInput<'a> {
    local: &'a str,
    bytes: i32,
    mime: &'a str,
    replaces: Option<Uuid>,
}

impl<'a> ImageInput<'a> {
    pub(crate) fn new(
        local: &'a str,
        bytes: i32,
        mime: &'a str,
        replaces: Option<Uuid>,
    ) -> Result<Self> {
        if local.trim().is_empty()
            || local.len() > 128
            || local.contains('\0')
            || !(1..=MAX_INPUT_BYTES as i32).contains(&bytes)
            || replaces.is_some_and(|id| id.is_nil())
            || format(mime).is_none()
        {
            return Err(Issue::invalid(Field::Images));
        }
        Ok(Self {
            local,
            bytes,
            mime,
            replaces,
        })
    }
}

/// 预留请求的原始一项：字段未校验，序号由调用方按 `images` 零基位置给出。
#[derive(Clone, Copy)]
pub(crate) struct ImageSpec<'a> {
    pub(crate) local: &'a str,
    pub(crate) bytes: i64,
    pub(crate) mime: &'a str,
    pub(crate) replaces: Option<Uuid>,
}

/// 逐项校验预留输入：非法项按 `images` 零基序号回显；超过 9 张是整批 `length`，不带序号。
/// 与状态冲突分开：这里是 `422 invalid_input`，不是 `409`。
pub(crate) fn validated<'a>(specs: &'a [ImageSpec<'a>]) -> Result<Vec<ImageInput<'a>>> {
    if specs.len() > MAX_IMAGES {
        return Err(Error::Issues(vec![LocatedIssue {
            field: Field::Images,
            reason: Reason::Length,
            index: None,
        }]));
    }
    let mut issues = Vec::new();
    let mut seen = HashSet::new();
    for (index, spec) in specs.iter().enumerate() {
        let duplicated = !seen.insert(spec.local);
        let invalid = spec.local.trim().is_empty()
            || spec.local.len() > 128
            || spec.local.contains('\0')
            || duplicated
            || !(1..=MAX_INPUT_BYTES as i64).contains(&spec.bytes)
            || spec.replaces.is_some_and(|id| id.is_nil())
            || format(spec.mime).is_none();
        if invalid {
            issues.push(LocatedIssue::at(Field::Images, index, Reason::Invalid));
        }
    }
    if !issues.is_empty() {
        return Err(Error::Issues(issues));
    }
    specs
        .iter()
        .map(|spec| {
            ImageInput::new(
                spec.local,
                i32::try_from(spec.bytes).map_err(|_| Issue::invalid(Field::Images))?,
                spec.mime,
                spec.replaces,
            )
        })
        .collect()
}

fn format(mime: &str) -> Option<InputFormat> {
    match mime {
        "image/jpeg" => Some(InputFormat::Jpeg),
        "image/png" => Some(InputFormat::Png),
        "image/webp" => Some(InputFormat::Webp),
        _ => None,
    }
}

/// 声明的 `mime` 对应的代次格式码（1/2/3 与 `InputFormat` 判别值一致）。
fn format_code(mime: &str) -> Result<i16> {
    format(mime).map(|value| value as i16).ok_or(Error::Storage)
}

/// 声明的 `mime` 是否就是库里记下的代次格式码。
fn declares(mime: &str, code: i16) -> bool {
    format_code(mime).is_ok_and(|value| value == code)
}

#[derive(Clone, Copy)]
pub(crate) enum Intent {
    /// 只查证原批次是否已确认，不执行写入。契约的「回包丢失与原槽恢复」用它区分
    /// 「未提交」与「已提交」，当前没有独立的 HTTP 入口，保留给域内与隔离验证。
    #[allow(dead_code, reason = "只查证入口由隔离验证与后续客户端恢复流程使用")]
    Verify,
    Confirm,
}

pub(crate) enum Reservations {
    Absent,
    First(Vec<(String, UploadForm)>),
    Ready(Vec<Original>),
    /// 原槽已关闭或已过期：同样的表单与上传窗不能再发，只能重新预留。
    /// 载荷保留逐槽状态供隔离验证断言，HTTP 只投影成 `409 upload_expired`。
    #[allow(dead_code, reason = "逐槽状态供隔离验证断言，生产只投影错误码")]
    Expired(Vec<Original>),
    /// 原槽已写入字节但未确认封存：客户端应改调「完成」而不是重新预留。
    /// 载荷保留逐槽状态供隔离验证断言，HTTP 只投影成 `409` + `reservation_not_replayable`。
    #[allow(dead_code, reason = "逐槽状态供隔离验证断言，生产只投影错误码")]
    NotReplayable(Vec<Original>),
}

pub(crate) struct Original {
    pub local: String,
    pub id: Uuid,
    pub state: SlotState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SlotState {
    Ready(i64),
    Unsealed,
    Closed,
}

#[derive(FromQueryResult)]
pub(super) struct Reservation {
    pub(super) id: Uuid,
    pub(super) source_revision: Option<i64>,
    local_image_id: String,
    format: i16,
    size_bytes: i32,
    pub(super) session_id: i64,
    pub(super) expires_at_ms: i64,
    pub(super) generation: Option<Uuid>,
    pub(super) closed: bool,
    pub(super) occupied: bool,
    replaced_by: Option<Uuid>,
}

impl Reservation {
    /// 库里存的代次格式码（1=JPEG、2=PNG、3=WebP）。
    fn format(&self) -> Result<InputFormat> {
        match self.format {
            1 => Ok(InputFormat::Jpeg),
            2 => Ok(InputFormat::Png),
            3 => Ok(InputFormat::Webp),
            _ => Err(Error::Storage),
        }
    }
}

/// 一个候槽当前的可用阶段。过期即归入 `Closed`：客户端能做的动作完全相同（重新预留）。
async fn slot_state(
    fence: &CommunityFiles<'_>,
    files: &PrivateFiles,
    row: &Reservation,
    reference: i64,
) -> Result<SlotState> {
    if row.closed {
        return Ok(SlotState::Closed);
    }
    match row.generation {
        // 已封存：只有未绑定截止有意义，上传窗对它不再生效。
        Some(generation) => Ok(
            match fence.unbound_until_ms(files, row.id, generation).await {
                Ok(deadline) if deadline > reference => SlotState::Ready(deadline),
                // 同上：读不出截止或已过期都按已关处理，不给客户端额外信息。
                _ => SlotState::Closed,
            },
        ),
        None if row.expires_at_ms <= reference => Ok(SlotState::Closed),
        None => Ok(match fence.unsealed_until_ms(files, row.id).await {
            Ok(_) => SlotState::Unsealed,
            // 失败关闭：查不到封存截止就按「窗口已关」处理。原因不外传是故意的——
            // 调用方只应该知道「现在不能传」，库层故障由同一请求的其它读写与作业日志承担。
            Err(_) => SlotState::Closed,
        }),
    }
}

pub(super) struct DraftLock<'a> {
    tx: &'a DatabaseTransaction,
    author: Author,
    source: DraftSource<'a>,
    session: i64,
}

pub(super) fn sql(query: impl Into<String>, args: impl IntoIterator<Item = Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, query, args)
}

pub(super) async fn now(tx: &DatabaseTransaction) -> Result<i64> {
    Ok(tx
        .query_one_raw(sql(
            "SELECT floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint AS ms",
            [],
        ))
        .await?
        .ok_or(Error::Storage)?
        .try_get("", "ms")?)
}

impl DraftSource<'_> {
    /// 路径上的草稿键与预期版。草稿键不合法对客户端等同于「不存在」（不区分写得对不对）。
    fn validate(self) -> Result<()> {
        if self.draft.trim().is_empty() || self.draft.contains('\0') {
            return Err(Error::NotFound);
        }
        if self
            .expected_revision
            .is_some_and(|r| !(1..=MAX_SAFE_INTEGER).contains(&r))
        {
            return Err(Issue::invalid(Field::ExpectedRevision));
        }
        Ok(())
    }
}

impl<'a> DraftLock<'a> {
    pub(super) fn first_submission(
        tx: &'a DatabaseTransaction,
        author: Author,
        draft: &'a str,
        session: i64,
    ) -> Self {
        Self {
            tx,
            author,
            source: DraftSource {
                draft,
                expected_revision: None,
            },
            session,
        }
    }
    pub(super) async fn after_receipt(
        tx: &'a DatabaseTransaction,
        author: Author,
        source: DraftSource<'a>,
        session: i64,
    ) -> Result<Self> {
        lock_key(tx, author, "draft", source.draft.as_bytes()).await?;
        match (
            Post::for_draft(tx, author, source.draft).await?,
            source.expected_revision,
        ) {
            (None, None) => (),
            (Some(row), Some(expected)) => {
                let row = Post::lock(tx, author.app, row.id).await?;
                row.require_owner(author)?;
                if row.revision != expected
                    || !matches!(row.state.as_str(), "rejected" | "reviewUnavailable")
                {
                    return Err(Error::Conflict);
                }
            }
            _ => return Err(Error::Conflict),
        }
        Ok(Self {
            tx,
            author,
            source,
            session,
        })
    }

    fn scope(&self) -> [Value; 3] {
        [
            self.author.app.as_uuid().into(),
            self.author.user.into(),
            self.source.draft.into(),
        ]
    }

    pub(super) async fn by_id(&self, id: Uuid) -> Result<Option<Reservation>> {
        Ok(Reservation::find_by_statement(sql(format!("SELECT * FROM {TABLE} WHERE (app_id,user_id,draft_id)=($1,$2,$3) AND id=$4 FOR UPDATE"), self.scope().into_iter().chain([id.into()]))).one(self.tx).await?)
    }

    fn exact(&self, row: &Reservation) -> bool {
        row.session_id == self.session && row.source_revision == self.source.expected_revision
    }

    /// 重放原批次：录存只带槽 ID 清单，表单与上传窗不可重发，因此只回放当前可用状态。
    ///
    /// 三类结果必须分开：仍是可复用的就绪代次（`Ready`）、已关闭或已过期
    /// （`Expired`）、已写入字节但未确认封存（`NotReplayable`）。
    async fn original(
        &self,
        fence: &CommunityFiles<'_>,
        files: &PrivateFiles,
        ids: Vec<(String, Uuid)>,
        inputs: &[ImageInput<'_>],
    ) -> Result<Reservations> {
        if ids.len() != inputs.len()
            || !ids
                .iter()
                .zip(inputs)
                .all(|(entry, input)| entry.0 == input.local)
        {
            return Err(Error::Issues(vec![LocatedIssue {
                field: Field::Images,
                reason: Reason::Invalid,
                index: None,
            }]));
        }
        let mut order: Vec<_> = (0..ids.len()).collect();
        order.sort_unstable_by_key(|&i| ids[i].1);
        let mut rows = Vec::with_capacity(order.len());
        for i in order {
            let row = self.by_id(ids[i].1).await?.ok_or_else(|| {
                Error::Issues(vec![LocatedIssue::at(Field::Images, i, Reason::Invalid)])
            })?;
            let same = self.exact(&row)
                && !row.occupied
                && row.local_image_id == inputs[i].local
                && row.size_bytes == inputs[i].bytes
                && declares(inputs[i].mime, row.format);
            if !same {
                return Err(Error::Issues(vec![LocatedIssue::at(
                    Field::Images,
                    i,
                    Reason::Invalid,
                )]));
            }
            rows.push((i, row));
        }
        let reference = now(self.tx).await?;
        let mut states = Vec::with_capacity(rows.len());
        for (i, row) in rows {
            let state = slot_state(fence, files, &row, reference).await?;
            states.push((i, state, row));
        }
        states.sort_unstable_by_key(|entry| entry.0);
        let expired = states
            .iter()
            .any(|(_, state, _)| *state == SlotState::Closed);
        let originals: Vec<_> = states
            .into_iter()
            .map(|(_, state, row)| Original {
                local: row.local_image_id,
                id: row.id,
                state,
            })
            .collect();
        Ok(if expired {
            Reservations::Expired(originals)
        } else if originals
            .iter()
            .all(|r| matches!(r.state, SlotState::Ready(_)))
        {
            Reservations::Ready(originals)
        } else {
            Reservations::NotReplayable(originals)
        })
    }

    async fn issue(
        &self,
        fence: &CommunityFiles<'_>,
        files: &PrivateFiles,
        inputs: &[ImageInput<'_>],
    ) -> Result<Vec<(String, UploadForm)>> {
        let count: i64 = self.tx.query_one_raw(sql(format!("SELECT count(*) n FROM {TABLE} WHERE (app_id,user_id,draft_id)=($1,$2,$3) AND NOT closed AND expires_at_ms > $4"), self.scope().into_iter().chain([now(self.tx).await?.into()])))
            .await?.ok_or(Error::Storage)?.try_get("", "n")?;
        if count + inputs.len() as i64 > MAX_IMAGES as i64 {
            return Err(Error::Issues(vec![LocatedIssue {
                field: Field::Images,
                reason: Reason::Length,
                index: None,
            }]));
        }
        let mut forms = Vec::with_capacity(inputs.len());
        for (index, input) in inputs.iter().enumerate() {
            let prior = Reservation::find_by_statement(sql(format!("SELECT * FROM {TABLE} WHERE (app_id,user_id,draft_id,local_image_id)=($1,$2,$3,$4) AND (NOT closed OR replaced_by IS NULL) ORDER BY id FOR UPDATE"), self.scope().into_iter().chain([input.local.into()]))).all(self.tx).await?;
            match (prior.as_slice(), input.replaces) {
                ([], None) => (),
                ([row], Some(id))
                    if self.exact(row)
                        && row.id == id
                        && !row.occupied
                        && row.replaced_by.is_none() =>
                {
                    if !row.closed {
                        if row.expires_at_ms > now(self.tx).await? {
                            // 原槽仍在上传窗内：不能当「被替换」重新签发。
                            return Err(Error::Issues(vec![LocatedIssue::at(
                                Field::Images,
                                index,
                                Reason::Invalid,
                            )]));
                        }
                        fence.cancel(id).await.map_err(|_| Error::Storage)?;
                        self.tx
                            .execute_raw(sql(
                                format!("UPDATE {TABLE} SET closed=true WHERE id=$1"),
                                [id.into()],
                            ))
                            .await?;
                    }
                }
                // 替换目标不存在、错归属、已占用或已被替换：按项回显，不宣称状态冲突。
                _ => {
                    return Err(Error::Issues(vec![LocatedIssue::at(
                        Field::Images,
                        index,
                        Reason::Invalid,
                    )]));
                }
            }
            let form = fence.issue(files, input.bytes).await.map_err(file_error)?;
            self.tx.execute_raw(sql(format!("INSERT INTO {TABLE} (app_id,user_id,draft_id,id,source_revision,local_image_id,format,size_bytes,session_id,expires_at_ms) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)"),self.scope().into_iter().chain([form.slot.id.into(),self.source.expected_revision.into(),input.local.into(),(format_code(input.mime)?).into(),input.bytes.into(),self.session.into(),form.expires_at_ms.into()]))).await?;
            if let Some(id) = input.replaces {
                self.tx
                    .execute_raw(sql(
                        format!("UPDATE {TABLE} SET replaced_by=$2 WHERE id=$1"),
                        [id.into(), form.slot.id.into()],
                    ))
                    .await?;
            }
            forms.push((input.local.to_owned(), form));
        }
        Ok(forms)
    }
}

pub(super) fn file_error(error: FileError) -> Error {
    match error {
        FileError::Missing => Error::NotFound,
        _ => Error::Storage,
    }
}

/// 封存结果：坏图/超限解码是「图片自身不合格」，与字段填写错误的 `422 invalid_input` 分开。
fn completion_error(error: FileError) -> Error {
    match error {
        FileError::Missing => Error::NotFound,
        FileError::Conflict => Error::Conflict,
        FileError::Image(_) | FileError::InvalidLimit => Error::MediaInvalid,
        FileError::Object(_) => Error::MediaInvalid,
        _ => Error::Storage,
    }
}

impl Writes<'_> {
    pub(crate) async fn reserve_images(
        &self,
        env: &FileEnv<'_>,
        source: DraftSource<'_>,
        action: &Action,
        intent: Intent,
        inputs: &[ImageInput<'_>],
    ) -> Result<Reservations> {
        source.validate()?;
        if inputs.is_empty() {
            let author = self.author();
            return self
                .transaction(Authorization::Write, |tx| {
                    Box::pin(async move {
                        env.fence(&tx, &self.session).await?;
                        let session = self
                            .session
                            .session_reference(tx.as_ref())
                            .await
                            .map_err(|_| Error::Unauthorized)?;
                        DraftLock::after_receipt(&tx, author, source, session.row_id()).await?;
                        self.session
                            .lock_for_write(&tx, author.app, author.user)
                            .await
                            .map_err(|_| Error::Unauthorized)?;
                        Ok(Reservations::Ready(vec![]))
                    })
                })
                .await;
        }
        // `validated` 已拦下越界与重复；这里只是同一约束的防御性复核，形状与它保持一致。
        if inputs.len() > MAX_IMAGES
            || inputs.iter().map(|i| i.local).collect::<HashSet<_>>().len() != inputs.len()
        {
            return Err(Error::Issues(vec![LocatedIssue {
                field: Field::Images,
                reason: if inputs.len() > MAX_IMAGES {
                    Reason::Length
                } else {
                    Reason::Invalid
                },
                index: None,
            }]));
        }
        let author = self.author();
        self.transaction(Authorization::Write, |tx| Box::pin(async move {
            let fence = env.fence(&tx, &self.session).await?;
            let session = self.session.session_reference(tx.as_ref()).await.map_err(|_| Error::Unauthorized)?;
            let receipt = action.receipt(author, Operation::ReserveImages, &(source.draft,source.expected_revision,inputs))?;
            let record = receipt.lock(&tx).await?;
            let draft = DraftLock::after_receipt(&tx,author,source,session.row_id()).await?;
            let result = match record {
                Some(Recorded::ReservedImages { session: id, slots }) if id == session.row_id() => draft.original(&fence, env.files, slots, inputs).await?,
                Some(_) => return Err(Error::Conflict),
                None if matches!(intent,Intent::Verify) => Reservations::Absent,
                None => {
                    let forms = draft.issue(&fence,env.files,inputs).await?;
                    let slots = forms.iter().map(|(local,form)| (local.clone(),form.slot.id)).collect();
                    receipt.remember(&tx, now(&tx).await?, Recorded::ReservedImages { session: session.row_id(), slots }).await?;
                    Reservations::First(forms)
                }
            };
            self.session.lock_for_write(&tx,author.app,author.user).await.map_err(|_| Error::Unauthorized)?;
            let final_time = now(&tx).await?;
            if matches!(&result, Reservations::First(forms) if forms.iter().any(|(_,form)| form.expires_at_ms <= final_time)) { return Err(Error::Conflict); }
            Ok(result)
        })).await
    }

    pub(crate) async fn cancel_images(
        &self,
        env: &FileEnv<'_>,
        source: DraftSource<'_>,
        action: &Action,
        intent: Intent,
        ids: &[Uuid],
    ) -> Result<Option<Vec<Uuid>>> {
        source.validate()?;
        let mut order = ids.to_vec();
        order.sort_unstable();
        if ids.is_empty() || ids.len() > MAX_IMAGES {
            return Err(Error::Issues(vec![LocatedIssue {
                field: Field::ImageIds,
                reason: Reason::Length,
                index: None,
            }]));
        }
        // 批内重复指「后出现的那一项」：它在清单里的零基位置才是要回显的下标。
        let mut seen = HashSet::new();
        if let Some(index) = ids.iter().position(|id| !seen.insert(*id)) {
            return Err(Error::Issues(vec![LocatedIssue::at(
                Field::ImageIds,
                index,
                Reason::Invalid,
            )]));
        }
        let order = &order;
        let author = self.author();
        self.transaction(Authorization::Write, |tx| {
            Box::pin(async move {
                let fence = env.fence(&tx, &self.session).await?;
                let session = self
                    .session
                    .session_reference(tx.as_ref())
                    .await
                    .map_err(|_| Error::Unauthorized)?;
                let receipt = action.receipt(
                    author,
                    Operation::CancelImages,
                    &(source.draft, source.expected_revision, ids),
                )?;
                let record = receipt.lock(&tx).await?;
                let draft = DraftLock::after_receipt(&tx, author, source, session.row_id()).await?;
                let result = match record {
                    Some(Recorded::CancelledImages { session: id, slots })
                        if id == session.row_id() =>
                    {
                        Some(slots)
                    }
                    Some(_) => {
                        return Err(Error::Issues(vec![LocatedIssue {
                            field: Field::ImageIds,
                            reason: Reason::Invalid,
                            index: None,
                        }]));
                    }
                    None if matches!(intent, Intent::Verify) => None,
                    None => {
                        let mut rows = Vec::with_capacity(order.len());
                        for (index, &id) in order.iter().enumerate() {
                            let row = draft
                                .by_id(id)
                                .await?
                                .filter(|row| draft.exact(row) && !row.occupied)
                                .ok_or_else(|| {
                                    Error::Issues(vec![LocatedIssue::at(
                                        Field::ImageIds,
                                        index,
                                        Reason::Invalid,
                                    )])
                                })?;
                            rows.push(row);
                        }
                        for row in rows.into_iter().filter(|r| !r.closed) {
                            fence.cancel(row.id).await.map_err(|error| match error {
                                FileError::Missing => Error::Conflict,
                                _ => Error::Storage,
                            })?;
                            tx.execute_raw(sql(
                                format!("UPDATE {TABLE} SET closed=true WHERE id=$1"),
                                [row.id.into()],
                            ))
                            .await?;
                        }
                        let slots = ids.to_vec();
                        receipt
                            .remember(
                                &tx,
                                now(&tx).await?,
                                Recorded::CancelledImages {
                                    session: session.row_id(),
                                    slots: slots.clone(),
                                },
                            )
                            .await?;
                        Some(slots)
                    }
                };
                self.session
                    .lock_for_write(&tx, author.app, author.user)
                    .await
                    .map_err(|_| Error::Unauthorized)?;
                Ok(result)
            })
        })
        .await
    }

    pub(crate) async fn complete_image(
        &self,
        env: &FileEnv<'_>,
        source: DraftSource<'_>,
        id: Uuid,
    ) -> Result<i64> {
        source.validate()?;
        let author = self.author();
        let expected = self
            .transaction(Authorization::Write, |tx| {
                Box::pin(async move {
                    env.fence(&tx, &self.session).await?;
                    let session = self
                        .session
                        .session_reference(tx.as_ref())
                        .await
                        .map_err(|_| Error::Unauthorized)?;
                    let draft =
                        DraftLock::after_receipt(&tx, author, source, session.row_id()).await?;
                    let row = draft
                        .by_id(id)
                        .await?
                        .filter(|row| draft.exact(row) && !row.closed && !row.occupied)
                        .ok_or(Error::NotFound)?;
                    // 已封存的槽只有未绑定截止有意义；未封存的才受预留后的上传窗约束。
                    if row.expires_at_ms <= now(&tx).await? {
                        return Err(if row.generation.is_some() {
                            Error::NotFound
                        } else {
                            Error::UploadExpired
                        });
                    }
                    self.session
                        .lock_for_write(&tx, author.app, author.user)
                        .await
                        .map_err(|_| Error::Unauthorized)?;
                    row.format()
                })
            })
            .await?;
        let slot = Slot {
            app: author.app,
            subject: author.user,
            purpose: Purpose::Community,
            id,
        };
        let generation = env
            .files
            .complete_as(env.ctx, &self.session, slot, Some(expected))
            .await
            .map_err(completion_error)?;
        self.transaction(Authorization::Write, |tx| {
            Box::pin(async move {
                let fence = env.fence(&tx, &self.session).await?;
                let session = self
                    .session
                    .session_reference(tx.as_ref())
                    .await
                    .map_err(|_| Error::Unauthorized)?;
                let draft = DraftLock::after_receipt(&tx, author, source, session.row_id()).await?;
                let row = draft
                    .by_id(id)
                    .await?
                    .filter(|row| draft.exact(row) && !row.closed && !row.occupied)
                    .ok_or(Error::NotFound)?;
                if row.generation.is_some_and(|saved| saved != generation) {
                    return Err(Error::Conflict);
                }
                // 裁定 1：封存后的域就绪截止就是 F1 精确未绑定截止，不再与上传窗取早。
                let until = fence
                    .unbound_until_ms(env.files, id, generation)
                    .await
                    .map_err(completion_error)?;
                tx.execute_raw(sql(
                    format!("UPDATE {TABLE} SET generation=$2, expires_at_ms=$3 WHERE id=$1"),
                    [id.into(), generation.into(), until.into()],
                ))
                .await?;
                self.session
                    .lock_for_write(&tx, author.app, author.user)
                    .await
                    .map_err(|_| Error::Unauthorized)?;
                if until <= now(&tx).await? {
                    return Err(Error::NotFound);
                }
                Ok(until)
            })
        })
        .await
    }

    /// 释放一张已绑定到本人帖子的配图：只释放引用，不删帖、不改帖版与其余配图。
    ///
    /// 「已绑定」指 F1 已为这个代次写下稳定引用；释放把该引用交回回收，同时把这张图从
    /// 当版有序清单里摘掉并关掉它的预留槽，于是它不再计入帖子、也不再占配额。
    /// 待审在途的版本拒绝释放：受理、领取与末图收敛都按连续位置复核整组，
    /// 中途少一格会让整版判为冲突。
    pub(crate) async fn release_image(
        &self,
        env: &FileEnv<'_>,
        action: &Action,
        id: Uuid,
    ) -> Result<Uuid> {
        if id.is_nil() {
            return Err(Error::NotFound);
        }
        let author = self.author();
        self.transaction(Authorization::Write, |tx| {
            Box::pin(async move {
                env.fence(&tx, &self.session).await?;
                // 会话引用只为在取锁前确认当前会话仍有效，这里不需要它的行号。
                let _session = self
                    .session
                    .session_reference(tx.as_ref())
                    .await
                    .map_err(|_| Error::Unauthorized)?;
                let receipt = action.receipt(author, Operation::ReleaseImage, &id)?;
                let released = match receipt.lock(&tx).await? {
                    Some(Recorded::ReleasedImage { slot }) if slot == id => slot,
                    Some(_) => return Err(Error::Conflict),
                    None => {
                        let bound = bound_images(&tx, author, id).await?;
                        if bound.is_empty() {
                            return Err(Error::NotFound);
                        }
                        for draft in bound.iter().map(|row| row.draft_id.as_str()).collect::<HashSet<_>>() {
                            lock_key(&tx, author, "draft", draft.as_bytes()).await?;
                        }
                        for post in bound.iter().map(|row| row.post_id).collect::<HashSet<_>>() {
                            let locked = Post::lock(&tx, author.app, post).await?;
                            locked.require_owner(author)?;
                            // 位置连续性是受理与收敛复复核的前提；解析在途时不许挪。
                            if locked.state == "media_pending_v1" {
                                return Err(Error::Conflict);
                            }
                        }
                        for row in &bound {
                            release_reference(&tx, author, id, row).await?;
                        }
                        // 预留槽转成已关闭：不再占草稿配额，也不再被当作可复用就绪代次。
                        //
                        // 当版的有序清单本身不能改：私图行自引用 `(work_id, previous_position)`，
                        // 删中间一格会断链，且那份清单就是审核组证据。它靠代次的
                        // `reference_released_at` 退出读投影与图票（见 `posts::media` 与 `media::grants`）。
                        tx.execute_raw(sql(
                            format!("UPDATE {TABLE} SET occupied=false, closed=true WHERE (app_id,user_id,id)=($1,$2,$3)"),
                            [author.app.as_uuid().into(), author.user.into(), id.into()],
                        ))
                        .await?;
                        receipt
                            .remember(&tx, now(&tx).await?, Recorded::ReleasedImage { slot: id })
                            .await?;
                        id
                    }
                };
                self.session
                    .lock_for_write(&tx, author.app, author.user)
                    .await
                    .map_err(|_| Error::Unauthorized)?;
                Ok(released)
            })
        })
        .await
    }
}

#[derive(FromQueryResult)]
pub(super) struct BoundImage {
    post_id: Uuid,
    draft_id: String,
    work_id: Uuid,
    generation: Uuid,
}

/// 这个槽仍在作者本人哪些当版清单里。已删除、已下架与历史版不算。
///
/// 「已绑定」的判据必须与读投影一致：引用已释放的代次虽然仍留在不可变的有序清单里，
/// 但对客户端已经不算绑定（否则换新动作键重放会被当成又一次释放）。
///
/// 同一槽可能被后续修订版原样复用，所以命中可以不止一行；每一行的 `work_id`
/// 各自对应一个稳定引用标识，而 F1 一个代次只记一个引用，未绑定的行会自然报缺失。
async fn bound_images(
    tx: &DatabaseTransaction,
    author: Author,
    id: Uuid,
) -> Result<Vec<BoundImage>> {
    Ok(BoundImage::find_by_statement(sql(
        "SELECT p.id post_id,p.draft_id,a.work_id,i.generation
         FROM precision_speed_community_media_private_images i
         JOIN precision_speed_community_media_admissions a USING (work_id)
         JOIN miniapp_private_file_generations g ON g.id = i.generation
         JOIN precision_speed_community_text_posts p ON (p.app_id,p.id,p.revision)=(a.app_id,a.post_id,a.revision)
         WHERE i.slot_id=$1 AND i.app_id=$2 AND i.user_id=$3 AND a.approved AND i.approved
           AND g.reference_released_at IS NULL
           AND p.state IN ('published','rejected','reviewUnavailable','media_pending_v1')",
        [id.into(), author.app.as_uuid().into(), author.user.into()],
    ))
    .all(tx)
    .await?)
}

/// 释放该行对应工作版上的稳定引用。未绑定的代次本来就没有引用可释放，按无操作处理。
async fn release_reference(
    tx: &DatabaseTransaction,
    author: Author,
    id: Uuid,
    row: &BoundImage,
) -> Result<()> {
    let reference = FileReference {
        file: SealedFile {
            slot: Slot {
                app: author.app,
                subject: author.user,
                purpose: Purpose::Community,
                id,
            },
            generation: row.generation,
        },
        id: super::reference::stable(row.work_id, id, row.generation),
    };
    match PrivateFiles::release_reference_in(tx, reference).await {
        Ok(()) | Err(FileError::Missing) => Ok(()),
        Err(_) => Err(Error::Storage),
    }
}

pub(crate) struct FileEnv<'a> {
    pub ctx: &'a AppContext,
    pub files: &'a PrivateFiles,
    pub sessions: &'a Sessions,
    pub key: &'a str,
}

impl FileEnv<'_> {
    pub(super) async fn fence<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        actor: &Authenticated,
    ) -> Result<CommunityFiles<'a>> {
        PrivateFiles::community_in(tx, self.sessions, self.key, actor)
            .await
            .map_err(file_error)
    }
}
