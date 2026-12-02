//! 帖子附件：把本人一条私存成绩固化成不可变的读数快照。
//!
//! 社区不读成绩表，只经成绩域的狭接口取事实：拿到的是三个读数，不含 `resultId`、
//! 节点、方法、`roundId` 或原报告。快照写进帖子版本行后就固化——成绩撤榜、私存到期
//! 或删除都不回写，帖子附件是独立公开的内容，也不再能反查到那条成绩。

use sea_orm::ConnectionTrait;
use sea_orm::prelude::Uuid;

use super::super::policy::{Author, Error, Field, Issue, Result};

use crate::miniapps::precision_speed::results::production::{
    Attachment as Fact, AttachmentRequest, Failure, Results,
};
use crate::platform::auth::{AuthError, Authenticated};

/// 附件读数快照。只有公开投影需要的三个数：节点、网络制式与身份一律不在其中。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub(crate) download_bps: u64,
    pub(crate) upload_bps: u64,
    pub(crate) latency_ms: u64,
}

impl Snapshot {
    /// 从帖子行的三列还原快照；三列同生同灭，部分有值是存储不变量被破坏。
    pub(crate) fn of(
        download_bps: Option<i64>,
        upload_bps: Option<i64>,
        latency_ms: Option<i64>,
    ) -> Result<Option<Self>> {
        match (download_bps, upload_bps, latency_ms) {
            (None, None, None) => Ok(None),
            (Some(download), Some(upload), Some(latency)) => {
                let reading = |value: i64| u64::try_from(value).map_err(|_| Error::Storage);
                Ok(Some(Self {
                    download_bps: reading(download)?,
                    upload_bps: reading(upload)?,
                    latency_ms: reading(latency)?,
                }))
            }
            _ => Err(Error::Storage),
        }
    }
}

/// 请求里引用的成绩；`expected_revision` 是成绩的 `resultRevision`，不透明，不解析为数字。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reference {
    pub(crate) result_id: Uuid,
    pub(crate) expected_revision: String,
}

/// 本版附件的变化意图。首提没有当前版，`Inherit` 因此等价于无附件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Change {
    /// 修订省略 `scoreReport`：沿用当前版附件。
    Inherit,
    /// 首提省略，或修订显式 `null`：本版没有附件。
    Clear,
    /// 用请求里引用的成绩替换本版附件。
    Set(Reference),
}

impl Change {
    /// 是否是一次显式修改：省略以外都算，因此只改附件也能单独成版。
    pub(crate) const fn requested(&self) -> bool {
        !matches!(self, Self::Inherit)
    }

    /// 回执指纹里的稳定表示：省略、清空与具体引用必须区分，
    /// 否则换一个引用重发同一个幂等键会被当成同一次动作。
    pub(crate) fn fingerprint(&self) -> (&'static str, Option<String>, Option<String>) {
        match self {
            Self::Inherit => ("inherit", None, None),
            Self::Clear => ("clear", None, None),
            Self::Set(reference) => (
                "reference",
                Some(reference.result_id.to_string()),
                Some(reference.expected_revision.clone()),
            ),
        }
    }
}

/// 本版要写进版本行的附件动作。
///
/// 「继承」不是「把当前值再写一遍」，而是**不动这三列**：读出来重写一遍既多一次
/// 读取，也会在过期或并发变化时把旧快照重新固化。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Write {
    /// 本版沿用当前版附件，三列保持原值。
    Keep,
    /// 本版没有附件；显式写成 NULL，让「清空」与「继承」在库里可区分。
    Clear,
    Set(Snapshot),
}

/// 取得本版应固化的附件动作。
///
/// 只有同应用、当前登录本人、未删除未过期的私存记录才给事实；其余一律按字段非法
/// 处理，让「不存在」与「不是你的」对客户端不可区分。版本不符只对有权本人出现，
/// 因此可以如实回 `409`。
pub(crate) async fn resolve(
    db: &impl ConnectionTrait,
    results: Option<&Results>,
    author: Author,
    session: &Authenticated,
    change: &Change,
) -> Result<Write> {
    let reference = match change {
        Change::Inherit => return Ok(Write::Keep),
        Change::Clear => return Ok(Write::Clear),
        Change::Set(reference) => reference,
    };
    // 没装配成绩域就没有可核对的事实：这是部署缺口，不能当成「没有这条成绩」。
    let results = results.ok_or(Error::Storage)?;
    // 只有引用成绩才需要原会话行：省略与清空不读会话，也不碰成绩域。
    let session_row = session
        .session_reference(db)
        .await
        .map_err(|error| match error {
            AuthError::Unauthorized => Error::Unauthorized,
            _ => Error::Storage,
        })?
        .row_id();
    let fact = results
        .attachment(
            db,
            AttachmentRequest {
                app: author.app,
                user: author.user,
                session_row,
                result_id: reference.result_id,
                expected_revision: &reference.expected_revision,
            },
        )
        .await
        .map_err(|failure| match failure {
            // 会话可能在提交前一刻失效：如实回 401，不冒充服务故障。
            Failure::Unauthenticated => Error::Unauthorized,
            // 引用形状已由请求解析与成绩域各自校验，其余失败只剩存储或装配缺口。
            _ => Error::Storage,
        })?;
    match fact {
        Fact::Readings(readings) => Ok(Write::Set(Snapshot {
            download_bps: readings.download_bps,
            upload_bps: readings.upload_bps,
            latency_ms: readings.latency_ms,
        })),
        Fact::NotAllowed => Err(Issue::invalid(Field::ScoreReport)),
        Fact::RevisionMismatch => Err(Error::Conflict),
    }
}
