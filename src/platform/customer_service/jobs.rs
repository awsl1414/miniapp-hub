use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use async_trait::async_trait;
use loco_rs::{Error, Result, app::AppContext};
use tokio::time::{Instant, timeout_at};

use super::{
    ProgramApps,
    inbox::{self, InboxEntry},
};
use crate::{integrations::wechat::callback::now_seconds, platform::applications::AppId};

const JOB_BUDGET: Duration = Duration::from_secs(5);
const CLEANUP_BATCH: u32 = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Read,
    Clean,
}

/// 部署方在验证作业身份后按单次调用注入；不得由配置、CLI、普通会话或请求创建。
#[async_trait]
pub trait TrustedInboxJob: Send + Sync {
    fn app(&self) -> AppId;
    fn read_id(&self) -> Option<i64>;

    /// 必须读取当前授权，并匹配已验证身份、应用和动作。
    async fn authorized(&self, app: AppId, action: Action) -> bool;

    /// 仅可交付到该作业隔离的限时通道。到达截止时间、撤权或取消时不得交付。
    async fn deliver(&self, entry: InboxEntry, deadline: Instant) -> bool;
}

pub struct JobBinding {
    job: Arc<dyn TrustedInboxJob>,
    claimed: AtomicBool,
}

impl JobBinding {
    pub fn new(job: Arc<dyn TrustedInboxJob>) -> Self {
        Self {
            job,
            claimed: AtomicBool::new(false),
        }
    }
}

pub(crate) async fn run(ctx: &AppContext, action: Action) -> Result<()> {
    let deadline = Instant::now() + JOB_BUDGET;
    timeout_at(deadline, execute(ctx, action, deadline))
        .await
        .map_err(|_| Error::string("客服作业超时"))?
}

async fn execute(ctx: &AppContext, action: Action, deadline: Instant) -> Result<()> {
    let binding = ctx
        .shared_store
        .get::<Arc<JobBinding>>()
        .ok_or_else(denied)?;
    if binding.claimed.swap(true, Ordering::AcqRel) {
        return Err(denied());
    }
    let job = &binding.job;
    let app = job.app();
    if !ProgramApps::enabled(ctx, app) || !job.authorized(app, action).await {
        return Err(denied());
    }
    let now = server_time()?;
    match action {
        Action::Read => {
            let id = job.read_id().filter(|&id| id > 0).ok_or_else(denied)?;
            let entry = inbox::read_unexpired(&ctx.db, app, id, now)
                .await
                .map_err(|_| Error::string("客服收件查询未确认"))?
                .ok_or_else(denied)?;
            if !job.authorized(app, action).await {
                return Err(denied());
            }
            let delivery_started = Instant::now();
            let wall_now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| Error::string("客服作业时钟无效"))?;
            let remaining = u64::try_from(entry.expires_seconds())
                .ok()
                .map(Duration::from_secs)
                .and_then(|expires| expires.checked_sub(wall_now))
                .filter(|remaining| !remaining.is_zero())
                .ok_or_else(denied)?;
            if i64::try_from(wall_now.as_secs()).map_or(true, |now| now < entry.received_seconds())
            {
                return Err(denied());
            }
            let deadline = deadline.min(delivery_started + remaining.min(JOB_BUDGET));
            if Instant::now() >= deadline
                || !timeout_at(deadline, job.deliver(entry, deadline))
                    .await
                    .unwrap_or(false)
            {
                return Err(Error::string("客服收件未交付"));
            }
        }
        Action::Clean => {
            inbox::clean_expired(&ctx.db, app, now, CLEANUP_BATCH)
                .await
                .map_err(|_| Error::string("客服收件清理未确认"))?;
        }
    }
    Ok(())
}

fn denied() -> Error {
    Error::string("客服作业未授权或收件不可用")
}

fn server_time() -> Result<u64> {
    now_seconds().map_err(|_| Error::string("客服作业时钟无效"))
}
