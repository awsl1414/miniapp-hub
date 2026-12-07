use std::{collections::HashMap, sync::Arc, time::Duration};

use loco_rs::app::AppContext;
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, Statement, Value,
    prelude::Uuid,
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::{
    integrations::wechat::{
        callback::{CallbackConsumer, CallbackHandlers, CallbackOutcome, VerifiedCallback},
        media_safety::{
            self, MEDIA_CALLBACK_KIND, MediaScene, MediaVerdict, ReviewOrigin, ReviewTicket,
            ReviewUrl, Submission, WechatMediaSafety,
        },
    },
    models::{miniapp_media_reviews as store, miniapp_private_files::CLOCK_MS},
    platform::{
        applications::AppId,
        auth::{Authenticated, Sessions},
        runtime::PlatformRuntime,
        settings::EnabledSettings,
        storage::{
            FileError, PrivateFiles, Purpose, ReadAccess, SealedFile, Slot, UNBOUND_FULL,
            images::DerivativeFormat, objects::ObjectKind,
        },
    },
};

#[cfg(test)]
#[path = "../../../tests/fixtures/miniapp_media_safety_m1/persistence.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../tests/fixtures/miniapp_media_safety_m1/runtime.rs"]
mod wire;

#[allow(dead_code, reason = "社区整组领取未接标准装配")]
pub(crate) mod forum;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ImageBinding {
    pub(crate) app: AppId,
    pub(crate) subject: Uuid,
    pub(crate) attempt: Uuid,
    pub(crate) version: Uuid,
    pub(crate) slot: Uuid,
    pub(crate) purpose: Purpose,
    pub(crate) generation: Uuid,
    pub(crate) digest: [u8; 32],
}

#[derive(PartialEq, Eq)]
pub(crate) struct ReviewImage {
    pub binding: ImageBinding,
    pub format: ImageFormat,
    pub bytes: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageFormat {
    Jpeg,
    Png,
}

impl ImageFormat {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Jpeg => "jpeg",
            Self::Png => "png",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateError {
    InvalidBinding,
    Entropy,
    Storage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CallbackStore {
    Malformed,
    Unavailable,
    Durable(ReceiptOutcome),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReceiptOutcome {
    New,
    Equivalent,
    Conflict,
    Expired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecordedSubmission {
    Accepted,
    Closed,
    Unknown,
    Stale,
}

pub(crate) struct SendPermit {
    binding: ImageBinding,
    scene: MediaScene,
    url: ReviewUrl,
}

impl SendPermit {
    /// 只有提交发送意图的调用者能取出单次 URL。调用中止时，数据库仍禁止重新领取。
    pub(crate) fn into_request(self) -> Option<(ImageBinding, MediaScene, ReviewUrl)> {
        matches!(
            (self.binding.purpose, self.scene),
            (Purpose::Avatar, MediaScene::Profile)
        )
        .then_some((self.binding, self.scene, self.url))
    }
}

/// 由域在写入不可变版本的同一事务内调用；不接受上传原件或外部对象地址。
pub(crate) async fn stage_in(
    txn: &DatabaseTransaction,
    binding: ImageBinding,
    format: ImageFormat,
    bytes: i32,
    scene: MediaScene,
    session: i64,
) -> Result<bool, StateError> {
    if [
        binding.subject,
        binding.attempt,
        binding.version,
        binding.slot,
        binding.generation,
    ]
    .iter()
    .any(Uuid::is_nil)
        || !(1..=10_000_000).contains(&bytes)
        || !matches!(
            (binding.purpose, scene),
            (Purpose::Avatar, MediaScene::Profile)
                | (Purpose::Community, MediaScene::Comment | MediaScene::Forum)
        )
    {
        return Err(StateError::InvalidBinding);
    }
    store::stage(txn, binding, format.as_str(), bytes, scene as i16, session).await
}

pub(crate) async fn stage_forum_in(
    tx: &DatabaseTransaction,
    file: SealedFile,
    session: i64,
    version: Uuid,
    attempt: Uuid,
) -> Result<ReviewImage, StateError> {
    if file.slot.purpose != Purpose::Community {
        return Err(StateError::InvalidBinding);
    }
    let (object, format) = PrivateFiles::full_evidence_in(tx, file)
        .await
        .map_err(|error| match error {
            FileError::Missing => StateError::InvalidBinding,
            _ => StateError::Storage,
        })?;
    let binding = ImageBinding {
        app: file.slot.app,
        subject: file.slot.subject,
        slot: file.slot.id,
        purpose: file.slot.purpose,
        generation: file.generation,
        version,
        attempt,
        digest: object.sha256(),
    };
    let bytes = i32::try_from(object.byte_len()).map_err(|_| StateError::InvalidBinding)?;
    let format = ImageFormat::from(format);
    if !stage_in(tx, binding, format, bytes, MediaScene::Forum, session).await? {
        return Err(StateError::InvalidBinding);
    }
    Ok(ReviewImage {
        binding,
        format,
        bytes,
    })
}

impl From<DerivativeFormat> for ImageFormat {
    fn from(value: DerivativeFormat) -> Self {
        match value {
            DerivativeFormat::Jpeg => Self::Jpeg,
            DerivativeFormat::Png => Self::Png,
        }
    }
}

/// 调用方负责当前业务版本的工作领取与限流。撤回或换版必须在域事务中撤销旧绑定。
pub(crate) async fn claim_once(
    db: &DatabaseConnection,
    binding: ImageBinding,
    origin: &ReviewOrigin,
) -> Result<Option<SendPermit>, StateError> {
    if binding.purpose != Purpose::Avatar {
        return Ok(None);
    }
    let ticket = ReviewTicket::issue(binding.app).map_err(|_| StateError::Entropy)?;
    let Some(scene) = store::claim(db, binding, ticket.digest_for_storage()).await? else {
        return Ok(None);
    };
    if scene != MediaScene::Profile as i16 || binding.purpose != Purpose::Avatar {
        return Err(StateError::Storage);
    }
    Ok(Some(SendPermit {
        binding,
        scene: MediaScene::Profile,
        url: origin.url_for_ticket(ticket),
    }))
}

pub(crate) async fn record_submission(
    db: &DatabaseConnection,
    binding: ImageBinding,
    response: Submission,
) -> Result<RecordedSubmission, StateError> {
    match response {
        Submission::Accepted(trace) => store::accept(db, binding, trace.as_str()).await,
        Submission::Unknown(_) => store::close(db, binding, "unknown").await,
        Submission::Rejected(_) => store::close(db, binding, "rejected").await,
        Submission::NotSent(_) => store::close(db, binding, "not_sent").await,
    }
}

/// 真实取图仍须用返回的完整绑定向 F1 读取净化代次，并核对格式、长度和摘要。
pub(crate) async fn authorize_review_fetch(
    db: &DatabaseConnection,
    ticket_segment: &str,
    expected: Option<ImageBinding>,
) -> Result<Option<ReviewImage>, StateError> {
    let Some(digest) = ReviewTicket::digest_from_path(ticket_segment) else {
        return Ok(None);
    };
    Ok(store::find_fetch(db, digest)
        .await?
        .filter(|image| expected.is_none_or(|scope| scope == image.binding)))
}

pub async fn revoke_in(
    txn: &DatabaseTransaction,
    binding: ImageBinding,
) -> Result<bool, StateError> {
    store::revoke(txn, binding).await
}

pub(crate) async fn receive_verified(
    db: &DatabaseConnection,
    event: VerifiedCallback<AppId>,
) -> CallbackStore {
    let Ok(signed_seconds) = i64::try_from(event.verified_times().0) else {
        return CallbackStore::Malformed;
    };
    let Ok(receipt) = media_safety::parse_callback(event) else {
        return CallbackStore::Malformed;
    };
    let (app, trace) = receipt.key();
    receive_result(db, app, trace.as_str(), receipt.verdict(), signed_seconds).await
}

async fn receive_result(
    db: &DatabaseConnection,
    app: AppId,
    trace: &str,
    verdict: MediaVerdict,
    signed_seconds: i64,
) -> CallbackStore {
    let normalized = match verdict {
        MediaVerdict::Pass => "pass",
        MediaVerdict::Review => "review",
        MediaVerdict::Risky => "risky",
        MediaVerdict::Unclear => "unclear",
    };
    match store::receive(db, app, trace, normalized, signed_seconds).await {
        // 无持久行可证明的过期结果不能映射成 A2 的 Committed 或 Duplicate。
        Ok(ReceiptOutcome::Expired) | Err(_) => CallbackStore::Unavailable,
        Ok(outcome) => CallbackStore::Durable(outcome),
    }
}

/// 域必须已锁定并复验当版，在同一事务内推进自己的状态；事务回滚也撤销审核公开标记。
/// 不能把此前读取的 pass 缓存在事务外。多个附件按固定 attempt 顺序检查，任一失败则回滚。
pub async fn confirm_publish_in(
    txn: &DatabaseTransaction,
    current: ImageBinding,
) -> Result<bool, StateError> {
    store::confirm_publish(txn, current).await
}

pub(crate) async fn reap_receipts(db: &DatabaseConnection, limit: u32) -> Result<u64, StateError> {
    store::reap(db, limit.min(32)).await
}

pub struct MediaReviews {
    db: DatabaseConnection,
    files: Arc<PrivateFiles>,
    sessions: Arc<Sessions>,
    origins: HashMap<AppId, ReviewOrigin>,
    wechat: WechatMediaSafety,
    reads: Arc<Semaphore>,
    /// 送审不在 HTTP 请求里（由清扫任务驱动），所以拿不到请求链上的 deadline；
    /// 它的上界就是全仓唯一的网络超时。
    timeout: Duration,
    #[cfg(test)]
    read_gate: std::sync::Mutex<Option<wire::ReadGate>>,
}

pub(crate) enum Fetch {
    Missing,
    Unavailable,
    Range,
    Image(Vec<u8>, &'static str, OwnedSemaphorePermit),
}

/// 域内受信读图的结果：不产生图票、不重定向、不缓存。
#[allow(dead_code, reason = "受信读图口只在域内装配与专属测试中使用")]
pub(crate) enum ReviewVariant {
    Missing,
    Unavailable,
    Bytes(Vec<u8>, &'static str),
}

/// 图组已领取后的原会话受信字节口（thumb/full）：先复核原会话、当版、精确槽/代次与
/// 净化摘要/长度/格式，再取字节，取后复验；不跨对象 I/O 持库锁，也不发放任何票据。
/// 失权、错版、过期或已绑定回空 `404`，依赖暂坏回 `503`。
#[allow(dead_code, reason = "受信读图口只在域内装配与专属测试中使用")]
pub(crate) async fn read_claimed_variant(
    db: &DatabaseConnection,
    files: &PrivateFiles,
    binding: ImageBinding,
    session: i64,
    thumbnail: bool,
) -> ReviewVariant {
    if binding.purpose != Purpose::Community {
        return ReviewVariant::Missing;
    }
    let expires_at_ms = match claimed_until(db, binding, session, thumbnail).await {
        Ok(Some(until)) => until,
        Ok(None) => return ReviewVariant::Missing,
        Err(()) => return ReviewVariant::Unavailable,
    };
    let file = SealedFile {
        slot: Slot {
            app: binding.app,
            subject: binding.subject,
            id: binding.slot,
            purpose: binding.purpose,
        },
        generation: binding.generation,
    };
    let kind = if thumbnail {
        ObjectKind::Thumbnail
    } else {
        ObjectKind::Full
    };
    let data = files
        .read_variant(file, ReadAccess::Evidence { expires_at_ms }, kind)
        .await;
    // 读盘期间不持行锁；无论成败都先按当前权威复验，已失权即回空 404。
    let current = claimed_until(db, binding, session, thumbnail).await;
    let data = match (data, current) {
        (_, Ok(None)) | (_, Err(())) => return ReviewVariant::Missing,
        (Err(FileError::Object(_) | FileError::Unavailable), _) | (Err(FileError::Missing), _) => {
            return ReviewVariant::Unavailable;
        }
        (Err(_), _) => return ReviewVariant::Missing,
        (Ok(data), Ok(Some(_))) => data,
    };
    let (bytes, format) = data;
    // 长度与摘要已在上游 SQL 的对象记录里精确绑定，并再次由读取器按该记录校验。
    ReviewVariant::Bytes(
        bytes,
        match format {
            DerivativeFormat::Jpeg => "image/jpeg",
            DerivativeFormat::Png => "image/png",
        },
    )
}

/// 精确复核这次已领取尝试仍在可公开前窗口内，并返回最早上界；`None` 表示不可读。
#[allow(dead_code, reason = "受信读图口只在域内装配与专属测试中使用")]
async fn claimed_until(
    db: &DatabaseConnection,
    b: ImageBinding,
    session: i64,
    thumbnail: bool,
) -> Result<Option<i64>, ()> {
    // 只有当次领取仍持有不可延长上界时才可读；缩略图必须与完整图同一封存代次成对存在。
    let paired = if thumbnail {
        "(g.object_b IS NOT NULL AND g.length_b BETWEEN 1 AND 1000000)"
    } else {
        "true"
    };
    let query = format!(
        "SELECT LEAST(floor(extract(epoch FROM a.deadline_at)*1000)::bigint,
                      a.forum_claim_until_ms, g.unbound_until) AS until_ms
         FROM miniapp_media_review_attempts a
         JOIN miniapp_private_files f ON f.id = a.slot_id
         JOIN miniapp_private_file_generations g
           ON g.slot_id = f.id AND g.id = a.image_generation
           AND (g.app_id,g.user_id,g.purpose) = (a.app_id,a.subject_id,a.purpose)
         WHERE (a.app_id,a.attempt_id,a.subject_id,a.business_version,a.image_generation,
                a.image_digest,a.slot_id,a.purpose)=($1,$2,$3,$4,$5,$6,$7,$8)
           AND a.session_id=$9 AND a.scene=3 AND a.forum_claim_until_ms IS NOT NULL
           AND a.phase IN ('sending','accepted') AND (a.verdict IS NULL OR a.verdict='pass')
           AND a.revoked_at IS NULL AND a.conflict_at IS NULL
           AND f.session_id=a.session_id AND {UNBOUND_FULL}
           AND g.object_a=a.image_digest AND g.length_a=a.image_bytes
           AND g.format_a=CASE a.image_format WHEN 'jpeg' THEN 1 WHEN 'png' THEN 2 END
           AND {paired}
           AND g.unbound_until > {CLOCK_MS}
           AND EXISTS (SELECT 1 FROM miniapp_sessions s
               WHERE (s.id,s.app_id,s.user_id)=(a.session_id,a.app_id,a.subject_id)
                 AND s.revoked_at IS NULL AND s.expires_at > clock_timestamp())
           AND LEAST(floor(extract(epoch FROM a.deadline_at)*1000)::bigint,
                     a.forum_claim_until_ms, g.unbound_until) > {CLOCK_MS}"
    );
    let row = db
        .query_one_raw(statement(
            &query,
            scope(b).into_iter().chain([session.into()]),
        ))
        .await
        .map_err(|_| ())?;
    row.map(|row| row.try_get::<i64>("", "until_ms"))
        .transpose()
        .map_err(|_| ())
}

#[allow(dead_code, reason = "受信读图口只在域内装配与专属测试中使用")]
fn scope(b: ImageBinding) -> [Value; 8] {
    [
        b.app.as_uuid().into(),
        b.attempt.into(),
        b.subject.into(),
        b.version.into(),
        b.generation.into(),
        b.digest.to_vec().into(),
        b.slot.into(),
        (b.purpose as i16).into(),
    ]
}

#[allow(dead_code, reason = "受信读图口只在域内装配与专属测试中使用")]
fn statement(text: &str, args: impl IntoIterator<Item = Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, text, args)
}

struct Consumer(DatabaseConnection);

#[async_trait::async_trait]
impl CallbackConsumer for Consumer {
    async fn receive(&self, event: VerifiedCallback<AppId>) -> CallbackOutcome {
        match receive_verified(&self.0, event).await {
            CallbackStore::Durable(ReceiptOutcome::New | ReceiptOutcome::Conflict) => {
                CallbackOutcome::Committed
            }
            CallbackStore::Durable(ReceiptOutcome::Equivalent) => CallbackOutcome::Duplicate,
            CallbackStore::Malformed => CallbackOutcome::Malformed,
            CallbackStore::Unavailable | CallbackStore::Durable(ReceiptOutcome::Expired) => {
                CallbackOutcome::Unavailable
            }
        }
    }
}

impl MediaReviews {
    pub(crate) fn prepare(
        db: &DatabaseConnection,
        settings: &[EnabledSettings],
        files: Option<Arc<PrivateFiles>>,
        sessions: Option<Arc<Sessions>>,
        timeout: Duration,
        handlers: &mut CallbackHandlers,
        #[cfg(test)] wechat_addr: Option<std::net::SocketAddr>,
    ) -> loco_rs::Result<Option<Arc<Self>>> {
        let mut origins = HashMap::new();
        for app in settings {
            if let Some(media) = app.domains().media_review.as_ref() {
                let id = app.binding.id();
                let origin = ReviewOrigin::from_system_config(&media.origin)
                    .map_err(|_| loco_rs::Error::string("图片审核 HTTPS 源无效"))?;
                origins.insert(id, origin);
                handlers.register(
                    id,
                    MEDIA_CALLBACK_KIND.0,
                    MEDIA_CALLBACK_KIND.1,
                    Arc::new(Consumer(db.clone())),
                )?;
            }
        }
        if origins.is_empty() {
            return Ok(None);
        }
        let missing = || loco_rs::Error::string("图片审核依赖未装配");
        let wechat = WechatMediaSafety::new().map_err(loco_rs::Error::wrap)?;
        #[cfg(test)]
        let wechat = wechat_addr.map_or(wechat, WechatMediaSafety::loopback);
        Ok(Some(Arc::new(Self {
            db: db.clone(),
            files: files.ok_or_else(missing)?,
            sessions: sessions.ok_or_else(missing)?,
            origins,
            wechat,
            reads: Arc::new(Semaphore::new(4)),
            timeout,
            #[cfg(test)]
            read_gate: Default::default(),
        })))
    }

    pub fn get(ctx: &AppContext) -> Option<Arc<Self>> {
        PlatformRuntime::get(ctx)?.media_reviews.clone()
    }

    /// 域须先按 R2 取得应用/主体锁与会话写栅栏，再锁业务当版；换版、撤回及擦除同事务撤销旧尝试。
    pub async fn stage_in(
        &self,
        txn: &DatabaseTransaction,
        actor: &Authenticated,
        file: SealedFile,
        version: Uuid,
        attempt: Uuid,
        scene: MediaScene,
    ) -> Result<Option<ImageBinding>, StateError> {
        let slot = file.slot;
        if !self.origins.contains_key(&slot.app)
            || slot.app != actor.app_id()
            || slot.subject != actor.user_id()
        {
            return Err(StateError::InvalidBinding);
        }
        let session = actor
            .session_reference(txn)
            .await
            .map_err(|error| match error {
                crate::platform::auth::AuthError::Unauthorized => StateError::InvalidBinding,
                _ => StateError::Storage,
            })?;
        let (object, format) = PrivateFiles::full_evidence_in(txn, file)
            .await
            .map_err(|err| match err {
                FileError::Missing => StateError::InvalidBinding,
                _ => StateError::Storage,
            })?;
        let binding = ImageBinding {
            app: slot.app,
            subject: slot.subject,
            slot: slot.id,
            purpose: slot.purpose,
            attempt,
            version,
            generation: file.generation,
            digest: object.sha256(),
        };
        let bytes = i32::try_from(object.byte_len()).map_err(|_| StateError::InvalidBinding)?;
        let format = match format {
            DerivativeFormat::Jpeg => ImageFormat::Jpeg,
            DerivativeFormat::Png => ImageFormat::Png,
        };
        Ok(
            stage_in(txn, binding, format, bytes, scene, session.row_id())
                .await?
                .then_some(binding),
        )
    }

    pub(crate) async fn submit_batch(&self, app_key: &str) -> Result<usize, StateError> {
        let app = self
            .sessions
            .resolve(app_key)
            .ok_or(StateError::InvalidBinding)?;
        let origin = self
            .origins
            .get(&app.id())
            .ok_or(StateError::InvalidBinding)?;
        let mut claimed = 0;
        for binding in store::pending(&self.db, app.id()).await? {
            if let Some(permit) = claim_once(&self.db, binding, origin).await? {
                claimed += 1;
                let result = self
                    .wechat
                    .submit_once(
                        app,
                        permit,
                        async || store::open_id(&self.db, binding).await.ok().flatten(),
                        tokio::time::Instant::now() + self.timeout,
                    )
                    .await;
                record_submission(&self.db, binding, result).await?;
            }
        }
        Ok(claimed)
    }

    async fn authorize(&self, ticket: &str) -> Result<Option<ReviewImage>, StateError> {
        Ok(authorize_review_fetch(&self.db, ticket, None)
            .await?
            .filter(|image| self.origins.contains_key(&image.binding.app)))
    }

    pub(crate) async fn fetch(&self, ticket: &str, range: bool) -> Fetch {
        let image = match self.authorize(ticket).await {
            Ok(Some(image)) => image,
            Ok(None) => return Fetch::Missing,
            Err(_) => return Fetch::Unavailable,
        };
        if range {
            return Fetch::Range;
        }
        let Ok(permit) = Arc::clone(&self.reads).try_acquire_owned() else {
            return Fetch::Unavailable;
        };
        let b = image.binding;
        let file = SealedFile {
            slot: Slot {
                app: b.app,
                subject: b.subject,
                id: b.slot,
                purpose: b.purpose,
            },
            generation: b.generation,
        };
        let data = tokio::time::timeout(
            std::time::Duration::from_millis(900),
            self.files
                .read_review_full(file, image.bytes as usize, b.digest),
        )
        .await;
        let data = data.ok().and_then(Result::ok);
        #[cfg(test)]
        {
            let gate = self.read_gate.lock().unwrap().take();
            if let Some((entered, resume)) = gate {
                entered.send(()).unwrap();
                resume.await.unwrap();
            }
        }
        // 读盘期间不持行锁；即使读盘失败，也必须先判断撤销和回收是否已生效。
        match self.authorize(ticket).await {
            Ok(Some(current)) if current == image => match data {
                Some(bytes) => Fetch::Image(
                    bytes,
                    match image.format {
                        ImageFormat::Jpeg => "image/jpeg",
                        ImageFormat::Png => "image/png",
                    },
                    permit,
                ),
                None => Fetch::Unavailable,
            },
            Ok(_) => Fetch::Missing,
            Err(_) => Fetch::Unavailable,
        }
    }
}
