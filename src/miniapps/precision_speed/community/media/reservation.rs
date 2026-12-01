use super::*;
use crate::platform::{
    auth::Sessions,
    storage::{
        CommunityFiles, FileError, PrivateFiles, Purpose, Slot, UploadForm,
        images::{InputFormat, MAX_INPUT_BYTES},
    },
};
use loco_rs::app::AppContext;
use sea_orm::{ConnectionTrait, DbBackend, FromQueryResult, Statement, Value};
use std::collections::HashSet;

#[cfg(test)]
#[path = "../../../../../tests/fixtures/precision_speed/community/media/reservations_b2.rs"]
mod tests;

pub(super) const MAX_IMAGES: usize = 9;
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
        format(mime)?;
        if local.trim().is_empty()
            || local.len() > 128
            || local.contains('\0')
            || !(1..=MAX_INPUT_BYTES as i32).contains(&bytes)
            || replaces.is_some_and(|id| id.is_nil())
        {
            return Err(Error::Conflict);
        }
        Ok(Self {
            local,
            bytes,
            mime,
            replaces,
        })
    }
}

fn format(mime: &str) -> Result<InputFormat> {
    match mime {
        "image/jpeg" => Ok(InputFormat::Jpeg),
        "image/png" => Ok(InputFormat::Png),
        "image/webp" => Ok(InputFormat::Webp),
        _ => Err(Error::Conflict),
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Intent {
    Verify,
    Confirm,
}

pub(crate) enum Reservations {
    Absent,
    First(Vec<(String, UploadForm)>),
    Ready(Vec<Original>),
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
    fn validate(self) -> Result<()> {
        if self.draft.trim().is_empty()
            || self.draft.contains('\0')
            || self
                .expected_revision
                .is_some_and(|r| !(1..=MAX_SAFE_INTEGER).contains(&r))
        {
            return Err(Error::Conflict);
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
            return Err(Error::Storage);
        }
        let mut order: Vec<_> = (0..ids.len()).collect();
        order.sort_unstable_by_key(|&i| ids[i].1);
        let mut rows = Vec::with_capacity(order.len());
        for i in order {
            let row = self.by_id(ids[i].1).await?.ok_or(Error::Storage)?;
            if !self.exact(&row)
                || row.occupied
                || row.local_image_id != inputs[i].local
                || row.size_bytes != inputs[i].bytes
                || row.format != format(inputs[i].mime)? as i16
            {
                return Err(Error::Storage);
            }
            rows.push((i, row));
        }
        let mut states = Vec::with_capacity(rows.len());
        for (i, row) in rows {
            let mut until = row.expires_at_ms;
            let state = if row.closed || row.expires_at_ms <= now(self.tx).await? {
                SlotState::Closed
            } else if let Some(generation) = row.generation {
                SlotState::Ready(
                    row.expires_at_ms.min(
                        fence
                            .unbound_until_ms(files, row.id, generation)
                            .await
                            .map_err(|_| Error::Storage)?,
                    ),
                )
            } else {
                until = until.min(
                    fence
                        .unsealed_until_ms(files, row.id)
                        .await
                        .map_err(|_| Error::Storage)?,
                );
                SlotState::Unsealed
            };
            states.push((
                i,
                until,
                Original {
                    local: row.local_image_id,
                    id: row.id,
                    state,
                },
            ));
        }
        let final_time = now(self.tx).await?;
        if states.iter().any(|(_, until, slot)| match slot.state {
            SlotState::Ready(deadline) => deadline <= final_time,
            SlotState::Unsealed => *until <= final_time,
            SlotState::Closed => false,
        }) {
            return Err(Error::Storage);
        }
        states.sort_unstable_by_key(|entry| entry.0);
        let states: Vec<_> = states.into_iter().map(|entry| entry.2).collect();
        Ok(
            if states
                .iter()
                .all(|r| matches!(r.state, SlotState::Ready(_)))
            {
                Reservations::Ready(states)
            } else {
                Reservations::NotReplayable(states)
            },
        )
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
            return Err(Error::Conflict);
        }
        let mut forms = Vec::with_capacity(inputs.len());
        for input in inputs {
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
                            return Err(Error::Conflict);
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
                _ => return Err(Error::Conflict),
            }
            let form = fence.issue(files, input.bytes).await.map_err(file_error)?;
            self.tx.execute_raw(sql(format!("INSERT INTO {TABLE} (app_id,user_id,draft_id,id,source_revision,local_image_id,format,size_bytes,session_id,expires_at_ms) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)"),self.scope().into_iter().chain([form.slot.id.into(),self.source.expected_revision.into(),input.local.into(),(format(input.mime)? as i16).into(),input.bytes.into(),self.session.into(),form.expires_at_ms.into()]))).await?;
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
        if inputs.len() > MAX_IMAGES
            || inputs.iter().map(|i| i.local).collect::<HashSet<_>>().len() != inputs.len()
        {
            return Err(Error::Conflict);
        }
        let author = self.author();
        self.transaction(Authorization::Write, |tx| Box::pin(async move {
            let fence = env.fence(&tx, &self.session).await?;
            let session = self.session.session_reference(tx.as_ref()).await.map_err(|_| Error::Unauthorized)?;
            let receipt = action.receipt(author, Operation::ReserveImages, now(&tx).await?, &(source.draft,source.expected_revision,inputs))?;
            let record = receipt.lock(&tx).await?;
            let draft = DraftLock::after_receipt(&tx,author,source,session.row_id()).await.map_err(|error| {
                if record.is_some() && error == Error::Conflict { Error::Storage } else { error }
            })?;
            receipt.validate_window(now(&tx).await?)?;
            let result = match record {
                Some(Recorded::ReservedImages { session: id, slots }) if id == session.row_id() => draft.original(&fence, env.files, slots, inputs).await?,
                Some(_) => return Err(Error::Storage),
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
            receipt.validate_window(final_time)?;
            if matches!(&result, Reservations::First(forms) if forms.iter().any(|(_,form)| form.expires_at_ms <= final_time)) { return Err(Error::Storage); }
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
        if ids.is_empty() || ids.len() > MAX_IMAGES || order.windows(2).any(|p| p[0] == p[1]) {
            return Err(Error::Conflict);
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
                    now(&tx).await?,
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
                    Some(_) => return Err(Error::Storage),
                    None if matches!(intent, Intent::Verify) => None,
                    None => {
                        let mut rows = Vec::with_capacity(order.len());
                        for &id in order {
                            let row = draft
                                .by_id(id)
                                .await?
                                .filter(|row| draft.exact(row) && !row.occupied)
                                .ok_or(Error::Storage)?;
                            rows.push(row);
                        }
                        for row in rows.into_iter().filter(|r| !r.closed) {
                            fence.cancel(row.id).await.map_err(|_| Error::Storage)?;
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
                receipt.validate_window(now(&tx).await?)?;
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
                    if row.expires_at_ms <= now(&tx).await? {
                        return Err(Error::NotFound);
                    }
                    self.session
                        .lock_for_write(&tx, author.app, author.user)
                        .await
                        .map_err(|_| Error::Unauthorized)?;
                    match row.format {
                        1 => Ok(InputFormat::Jpeg),
                        2 => Ok(InputFormat::Png),
                        3 => Ok(InputFormat::Webp),
                        _ => Err(Error::Storage),
                    }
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
            .map_err(file_error)?;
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
                let until = row.expires_at_ms.min(
                    fence
                        .unbound_until_ms(env.files, id, generation)
                        .await
                        .map_err(file_error)?,
                );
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
