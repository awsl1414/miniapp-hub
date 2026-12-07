use std::collections::HashSet;

use axum::http::HeaderMap;
use axum::response::Response;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sea_orm::{ConnectionTrait, FromQueryResult};
use sha2::{Digest, Sha256};

use super::super::policy::{Issue, LocatedIssue, MAX_IMAGES, Reason};
use super::{
    reference,
    reservation::{now, sql},
    *,
};
use crate::{
    models::miniapp_sessions::Model as Session,
    platform::{
        applications::AppId,
        auth::AuthError,
        storage::{
            FileError, FileReference, PrivateFiles, Purpose, ReferenceState, SealedFile, Slot,
        },
    },
};

#[cfg(test)]
#[path = "../../../../../tests/fixtures/precision_speed/community/media/image_grants.rs"]
pub(super) mod tests;

/// 图票有效期：弱网下取 9 张 `full` 仍够用，同时保持「短时能力位」而不是会话替换。
pub(crate) const TICKET_MS: i64 = 300_000;

const TABLE: &str = "precision_speed_community_media_grants";
const IMAGES: &str = "precision_speed_community_media_grant_images";

/// 票的依据：三种读者的授权基础完全不同，签发与每次读字节都走同一处复核。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Public,
    Mine,
    Report,
}

/// 票只覆盖一个变体；`thumb` 与 `full` 是两笔不同的能力。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Variant {
    Thumb,
    Full,
}

impl View {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw {
            "public" => Some(Self::Public),
            "mine" => Some(Self::Mine),
            "report" => Some(Self::Report),
            _ => None,
        }
    }

    const fn code(self) -> i16 {
        match self {
            Self::Public => 1,
            Self::Mine => 2,
            Self::Report => 3,
        }
    }

    fn from_code(code: i16) -> Result<Self> {
        match code {
            1 => Ok(Self::Public),
            2 => Ok(Self::Mine),
            3 => Ok(Self::Report),
            _ => Err(Error::Storage),
        }
    }
}

impl Variant {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw {
            "thumb" => Some(Self::Thumb),
            "full" => Some(Self::Full),
            _ => None,
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Thumb => "thumb",
            Self::Full => "full",
        }
    }

    const fn code(self) -> i16 {
        match self {
            Self::Thumb => 1,
            Self::Full => 2,
        }
    }

    fn from_code(code: i16) -> Result<Self> {
        match code {
            1 => Ok(Self::Thumb),
            2 => Ok(Self::Full),
            _ => Err(Error::Storage),
        }
    }

    const fn thumbnail(self) -> bool {
        matches!(self, Self::Thumb)
    }
}

/// 已校验的取授权请求；`images` 顺序即响应顺序，服务端不重排。
pub(crate) struct GrantRequest {
    pub(crate) images: Vec<Uuid>,
    pub(crate) variant: Variant,
    pub(crate) view: View,
    pub(crate) report: Option<Uuid>,
}

/// 1–9 个互不相同且非 nil 的图标识；越界按零基序号回显 `length`，重复或 nil 回显 `invalid`。
pub(crate) fn images(ids: &[Uuid]) -> Result<Vec<Uuid>> {
    if ids.is_empty() {
        return Err(Issue::invalid(Field::ImageIds));
    }
    let mut seen = HashSet::new();
    let mut issues = Vec::new();
    for (index, id) in ids.iter().enumerate() {
        let reason = if index >= MAX_IMAGES {
            Some(Reason::Length)
        } else if id.is_nil() || !seen.insert(*id) {
            Some(Reason::Invalid)
        } else {
            None
        };
        if let Some(reason) = reason {
            issues.push(LocatedIssue::at(
                Field::ImageIds,
                index.min(MAX_IMAGES),
                reason,
            ));
        }
    }
    if !issues.is_empty() {
        return Err(Error::Issues(issues));
    }
    Ok(ids.to_vec())
}

/// 一次复核需要的票范围。版次不在其中：它是复核结果，读字节时要与票记下的版次比对。
#[derive(Clone, Copy)]
struct Scope {
    app: AppId,
    post: Uuid,
    view: View,
    report: Option<Uuid>,
    user: Option<Uuid>,
    session: Option<i64>,
}

pub(crate) struct Issued {
    pub(crate) token: String,
    pub(crate) expires_at_ms: i64,
    pub(crate) images: Vec<Uuid>,
    pub(crate) variant: Variant,
}

/// 图票：服务端只存摘要、截止、覆盖清单与依据；读字节时按它重验。
pub(crate) struct Ticket {
    scope: Scope,
    revision: i64,
    variant: Variant,
    images: Vec<Uuid>,
    expired: bool,
}

impl Ticket {
    /// 票只覆盖签发时的那几张图与那一个变体；其余一律按不匹配处理。
    pub(crate) fn covers(&self, image: Uuid, variant: Variant) -> bool {
        !self.expired && self.variant == variant && self.images.contains(&image)
    }
}

/// 字节端点的失败出口：一律空体，不返回挑战头，不暴露资源存在性。
#[derive(Debug)]
pub(crate) enum ReadError {
    /// 票、当版、会话/角色、案件或精确引用任一不成立。
    Denied,
    /// 本来有权却带 `Range`：不支持部分读取。
    Range,
    /// 依赖暂时不可读；失权优先于磁盘失败。
    Unavailable,
}

#[derive(FromQueryResult)]
struct Row {
    post_id: Uuid,
    revision: i64,
    view: i16,
    variant: i16,
    user_id: Option<Uuid>,
    session_id: Option<i64>,
    report_id: Option<Uuid>,
    expired: bool,
}

/// 按摘要查票。`None` 表示这张票从未存在（含拿会话凭据冒充），与「已过期」分开。
pub(crate) async fn ticket(
    db: &impl ConnectionTrait,
    app: AppId,
    digest: [u8; 32],
) -> Result<Option<Ticket>> {
    let statement = sql(
        format!(
            "SELECT post_id,revision,view,variant,user_id,session_id,report_id,
                    expires_at_ms <= floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS expired
             FROM {TABLE} WHERE app_id=$1 AND digest=$2"
        ),
        [app.as_uuid().into(), digest.to_vec().into()],
    );
    let Some(row) = Row::find_by_statement(statement).one(db).await? else {
        return Ok(None);
    };
    let images = db
        .query_all_raw(sql(
            format!("SELECT image_id FROM {IMAGES} WHERE app_id=$1 AND digest=$2"),
            [app.as_uuid().into(), digest.to_vec().into()],
        ))
        .await?
        .into_iter()
        .map(|found| found.try_get("", "image_id").map_err(Error::from))
        .collect::<Result<Vec<Uuid>>>()?;
    Ok(Some(Ticket {
        scope: Scope {
            app,
            post: row.post_id,
            view: View::from_code(row.view)?,
            report: row.report_id,
            user: row.user_id,
            session: row.session_id,
        },
        revision: row.revision,
        variant: Variant::from_code(row.variant)?,
        images,
        expired: row.expired,
    }))
}

/// 签发图票：依据先复核一次（含精确 F1 出处），再一次写入摘要、截止与覆盖清单。
pub(crate) async fn issue(
    db: &DatabaseConnection,
    files: &PrivateFiles,
    app: AppId,
    actor: Option<&Authenticated>,
    post: Uuid,
    request: &GrantRequest,
) -> Result<Issued> {
    let (user, session) = match request.view {
        // 公开版只依赖帖子自身的当前公开状态，不把读者会话写进依据。
        View::Public => (None, None),
        View::Mine | View::Report => {
            let actor = actor.ok_or(Error::Unauthorized)?;
            let session = actor.session_reference(db).await.map_err(auth_error)?;
            (Some(actor.user_id()), Some(session.row_id()))
        }
    };
    let scope = Scope {
        app,
        post,
        view: request.view,
        report: request.report,
        user,
        session,
    };
    let basis = snapshot(db, files, &scope, &request.images).await?;
    let mut secret = [0_u8; 32];
    getrandom::fill(&mut secret).map_err(|_| Error::Storage)?;
    let token = URL_SAFE_NO_PAD.encode(secret);
    let digest = Sha256::digest(token.as_bytes()).to_vec();
    let tx = db.begin().await?;
    let expires_at_ms = match tx
        .query_one_raw(sql(
            format!(
                "INSERT INTO {TABLE}
                    (app_id,digest,post_id,revision,view,variant,user_id,session_id,report_id,expires_at_ms)
                 VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,
                    floor(extract(epoch FROM clock_timestamp())*1000)::bigint + $10)
                 RETURNING expires_at_ms"
            ),
            [
                app.as_uuid().into(),
                digest.clone().into(),
                post.into(),
                basis.revision.into(),
                request.view.code().into(),
                request.variant.code().into(),
                user.into(),
                session.into(),
                request.report.into(),
                TICKET_MS.into(),
            ],
        ))
        .await
    {
        Ok(Some(found)) => match found.try_get::<i64>("", "expires_at_ms") {
            Ok(expires_at_ms) => expires_at_ms,
            Err(_) => {
                tx.rollback().await?;
                return Err(Error::Storage);
            }
        },
        Ok(None) => {
            tx.rollback().await?;
            return Err(Error::Storage);
        }
        Err(error) => {
            tx.rollback().await?;
            return Err(Error::from(error));
        }
    };
    for image in &request.images {
        if let Err(error) = tx
            .execute_raw(sql(
                format!("INSERT INTO {IMAGES} (app_id,digest,image_id) VALUES ($1,$2,$3)"),
                [app.as_uuid().into(), digest.clone().into(), (*image).into()],
            ))
            .await
        {
            tx.rollback().await?;
            return Err(Error::from(error));
        }
    }
    tx.commit().await?;
    Ok(Issued {
        token,
        expires_at_ms,
        images: request.images.clone(),
        variant: request.variant,
    })
}

/// 一次复核的结果：当版与它的精确出处。`Bound` 只认已绑定稳定引用，`Candidate` 只认精确未绑定代次。
struct Basis {
    app: AppId,
    revision: i64,
    work: Uuid,
    subject: Uuid,
    exact: Exact,
    media: Vec<Media>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Exact {
    Bound,
    Candidate,
}

#[derive(Clone, Copy)]
struct Media {
    slot: Uuid,
    generation: Uuid,
    deadline_ms: i64,
}

/// 一次复核给出的读图出处。
#[derive(Clone, Copy, PartialEq, Eq)]
struct Reading {
    revision: i64,
    subject: Uuid,
    slot: Uuid,
    generation: Uuid,
    binding: Binding,
    deadline_ms: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Binding {
    /// 已绑定版：精确稳定引用。
    Bound(Uuid),
    /// 本人待审版：精确未绑定代次，读时按域截止收窄。
    Candidate,
}

/// 社区槽的 `SealedFile`：主体是帖子作者，用途固定为社区，与 F1 的 `EXACT` 谓词一致。
fn sealed(app: AppId, subject: Uuid, slot: Uuid, generation: Uuid) -> SealedFile {
    SealedFile {
        slot: Slot {
            app,
            subject,
            id: slot,
            purpose: Purpose::Community,
        },
        generation,
    }
}

impl Basis {
    fn file(&self, media: &Media) -> SealedFile {
        sealed(self.app, self.subject, media.slot, media.generation)
    }

    fn reading(&self, image: Uuid) -> Result<Reading> {
        let media = self
            .media
            .iter()
            .find(|media| media.slot == image)
            .ok_or(Error::NotFound)?;
        Ok(Reading {
            revision: self.revision,
            subject: self.subject,
            slot: media.slot,
            generation: media.generation,
            binding: match self.exact {
                Exact::Bound => {
                    Binding::Bound(reference::stable(self.work, media.slot, media.generation))
                }
                Exact::Candidate => Binding::Candidate,
            },
            deadline_ms: media.deadline_ms,
        })
    }
}

impl Reading {
    fn file(&self, app: AppId) -> SealedFile {
        sealed(app, self.subject, self.slot, self.generation)
    }
}

#[derive(FromQueryResult)]
struct MediaRow {
    work_id: Uuid,
    user_id: Uuid,
    slot_id: Uuid,
    generation: Uuid,
    deadline_ms: i64,
}

/// 取字节：读前复核 → 由 F1 以精确出处读对象 → 读后复核。
///
/// 两次复核各自开一次只读一致快照，对象 I/O 落在两次快照之间，不跨 I/O 持库锁。
/// 撤销、退出、下架、换版或释放引用只要在读窗内发生，已读到的字节一律作废。
pub(crate) async fn read(
    db: &DatabaseConnection,
    files: &PrivateFiles,
    ticket: &Ticket,
    image: Uuid,
    headers: &HeaderMap,
) -> std::result::Result<Response, ReadError> {
    let before = revalidate(db, files, ticket, image).await?;
    let thumbnail = ticket.variant.thumbnail();
    let read = match before.binding {
        Binding::Bound(id) => {
            let reference = FileReference {
                file: before.file(ticket.scope.app),
                id,
            };
            // 依据已在读前快照里复核完；F1 仍在真正读对象前按精确稳定引用判一次。
            files
                .authorized_image(reference, thumbnail, headers, |_| async { Ok(()) })
                .await
        }
        Binding::Candidate => {
            let deadline_ms = before.deadline_ms;
            files
                .authorized_evidence(
                    before.file(ticket.scope.app),
                    thumbnail,
                    headers,
                    |_| async move { Ok(deadline_ms) },
                )
                .await
        }
    };
    let response = read.map_err(f1_error)?;
    if revalidate(db, files, ticket, image).await? != before {
        return Err(ReadError::Denied);
    }
    Ok(response)
}

/// 读字节用的一次复核：票范围、当版、会话/角色、案件与精确 F1 出处。
async fn revalidate(
    db: &DatabaseConnection,
    files: &PrivateFiles,
    ticket: &Ticket,
    image: Uuid,
) -> std::result::Result<Reading, ReadError> {
    let basis = snapshot(db, files, &ticket.scope, &[image])
        .await
        .map_err(domain_error)?;
    // 票签发时的那一版必须仍是复核得到的当版；换版后旧票一律失权。
    if basis.revision != ticket.revision {
        return Err(ReadError::Denied);
    }
    basis.reading(image).map_err(domain_error)
}

/// 只读一致快照：一次事务内复核依据与精确 F1 出处。
async fn snapshot(
    db: &DatabaseConnection,
    files: &PrivateFiles,
    scope: &Scope,
    images: &[Uuid],
) -> Result<Basis> {
    let tx = db
        .begin_with_config(Some(IsolationLevel::RepeatableRead), None)
        .await?;
    if tx
        .execute_unprepared("SET TRANSACTION READ ONLY")
        .await
        .is_err()
    {
        tx.rollback().await.ok();
        return Err(Error::Storage);
    }
    let outcome = basis(&tx, files, scope, images).await;
    match (outcome, tx.rollback().await) {
        (Ok(basis), Ok(())) => Ok(basis),
        (Err(error), _) => Err(error),
        (Ok(_), Err(_)) => Err(Error::Storage),
    }
}

async fn basis(
    tx: &DatabaseTransaction,
    files: &PrivateFiles,
    scope: &Scope,
    images: &[Uuid],
) -> Result<Basis> {
    let post = Post::find(tx, scope.app, scope.post).await?;
    // 会话撤销等待在途事务结束，因此这里读到的不活跃会话就是已失效的会话。
    if let (Some(user), Some(session)) = (scope.user, scope.session)
        && !Session::has_active_reference(tx, scope.app, user, session)
            .await
            .map_err(|_| Error::Storage)?
    {
        return Err(Error::NotFound);
    }
    let (revision, exact) = match scope.view {
        View::Public => {
            post.require_public()?;
            (post.revision, Exact::Bound)
        }
        View::Mine => {
            // 本人当前未删除、未下架的版；下架与审核失败版不提供（申诉走维护案件）。
            if scope.user != Some(post.user_id) {
                return Err(Error::NotFound);
            }
            match post.state.as_str() {
                "published" => (post.revision, Exact::Bound),
                "media_pending_v1" => (post.revision, Exact::Candidate),
                _ => return Err(Error::NotFound),
            }
        }
        View::Report => {
            let author = Author {
                app: scope.app,
                user: scope.user.ok_or(Error::NotFound)?,
            };
            // 非维护者与「该帖没有证据版」同样 404：不暴露帖子或案件是否存在。
            if !Maintainer::holds(tx, author).await? {
                return Err(Error::NotFound);
            }
            let report = Report::find(
                tx,
                scope.app,
                scope.report.ok_or(Error::NotFound)?,
                now(tx).await?,
            )
            .await?;
            match report.target()? {
                Target::Post(id) if id == post.id => (report.target_revision(), Exact::Bound),
                _ => return Err(Error::NotFound),
            }
        }
    };
    let rows = MediaRow::find_by_statement(sql(
        "SELECT a.work_id,a.user_id,i.slot_id,i.generation,
                LEAST(a.deadline_ms,r.expires_at_ms) AS deadline_ms
         FROM precision_speed_community_media_admissions a
         JOIN precision_speed_community_media_private_images i USING (work_id)
         JOIN miniapp_private_file_generations g ON g.id = i.generation
         JOIN precision_speed_community_media_reservations r
              ON (r.id,r.app_id,r.user_id,r.draft_id,r.session_id,r.generation)
               = (i.slot_id,i.app_id,i.user_id,i.draft_id,i.session_id,i.generation)
         WHERE (a.app_id,a.post_id,a.revision)=($1,$2,$3)
           AND g.reference_released_at IS NULL
         ORDER BY i.position",
        [scope.app.as_uuid().into(), post.id.into(), revision.into()],
    ))
    .all(tx)
    .await?;
    let Some(first) = rows.first() else {
        return Err(Error::NotFound);
    };
    let (work, subject) = (first.work_id, first.user_id);
    if rows
        .iter()
        .any(|row| row.work_id != work || row.user_id != subject)
    {
        return Err(Error::Storage);
    }
    let media: Vec<Media> = rows
        .iter()
        .map(|row| Media {
            slot: row.slot_id,
            generation: row.generation,
            deadline_ms: row.deadline_ms,
        })
        .collect();
    // 任一图不属于当版有序媒体即整单拒绝，不做部分签发。
    if images
        .iter()
        .any(|image| media.iter().all(|media| media.slot != *image))
    {
        return Err(Error::NotFound);
    }
    let basis = Basis {
        app: scope.app,
        revision,
        work,
        subject,
        exact,
        media,
    };
    confirm(tx, files, &basis).await?;
    Ok(basis)
}

/// 精确出处复核：已绑定只认稳定引用，待审只认精确未绑定代次；两者都用 F1 自己的谓词。
async fn confirm(tx: &DatabaseTransaction, files: &PrivateFiles, basis: &Basis) -> Result<()> {
    for media in &basis.media {
        match basis.exact {
            Exact::Bound => {
                let reference = FileReference {
                    file: basis.file(media),
                    id: reference::stable(basis.work, media.slot, media.generation),
                };
                match files.reference_state(reference).await {
                    Ok(Some(ReferenceState::Bound)) => (),
                    Ok(_) => return Err(Error::NotFound),
                    Err(error) => return Err(file_error(error)),
                }
            }
            Exact::Candidate => {
                PrivateFiles::full_evidence_in(tx, basis.file(media))
                    .await
                    .map_err(file_error)?;
            }
        }
    }
    Ok(())
}

fn f1_error(error: FileError) -> ReadError {
    match error {
        FileError::Missing => ReadError::Denied,
        FileError::Range => ReadError::Range,
        _ => ReadError::Unavailable,
    }
}

fn file_error(error: FileError) -> Error {
    match error {
        FileError::Missing => Error::NotFound,
        _ => Error::Storage,
    }
}

fn domain_error(error: Error) -> ReadError {
    match error {
        Error::NotFound | Error::Unauthorized => ReadError::Denied,
        _ => ReadError::Unavailable,
    }
}

fn auth_error(error: AuthError) -> Error {
    match error {
        AuthError::Unauthorized => Error::Unauthorized,
        _ => Error::Storage,
    }
}
