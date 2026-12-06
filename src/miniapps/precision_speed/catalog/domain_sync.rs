//! 微信 `getDomainInfo` 双栏读取与 domains 发布事实写入。
//!
//! 自有 AppID 使用 `access_token` 读取服务器域名配置，只把
//! `requestdomain` / `wsrequestdomain` 两栏原文推进为 domains 流。读取失败
//! （无凭证、微信错误码、畸形响应、超时）一律不写发布事实，既有有效证据
//! 保持到自身截止时间，不会被空栏或伪造数据覆盖。
//!
//! 凭证经平台缓存获取，优先稳定端点（`stable_token`），该 AppID 明确不支持
//! 稳定端点时回退普通端点（`GET /cgi-bin/token`）。部分早期或特殊主体的
//! AppID 对稳定端点返回 `40125`，但同一 AppID + AppSecret 走普通端点可用。
//! 缓存只在应用声明 `wechat.stable_token` 时建立，因此该声明仍是读取双栏的
//! 前置；它不再等同于「必须走稳定端点」，`NoToken` 只在没有缓存或两种方式
//! 都拿不到凭证时出现。
//!
//! 写入走组合层的 `publish_confirmed_domains`：同一次提交里锁定目录代次、
//! 写双栏、按当前端点事实重建缺失事件。没有当前目录时没有可对账的覆盖键，
//! 本轮直接跳过而不是先写一份孤立双栏。
//!
//! 这里不推断生效范围：`getDomainInfo` 返回的是公众平台配置，接口文档未
//! 说明其与已发布客户端版本的对应关系。真实启用仍需按
//! `docs/miniapps/precision-speed/wechat-domain-monitoring-research.md`
//! 核验目标 AppID 的读取权限与配置。

use sea_orm::{DatabaseConnection, DatabaseTransaction};
use tokio::time::{Duration, Instant};

use super::{
    CATALOG_SOURCE, DOMAIN_SOURCE,
    health::endpoint_facts,
    publication_gate::{
        EndpointFacts, MAX_SAFE_INTEGER,
        publication_facts::{
            Authority, Batch, ConfirmedInput, CurrentFacts, DomainColumns, Publication, StoreError,
            Stream, current_catalog,
            domain_missing::{ExpectedHeads, publish_confirmed_domains},
            stream_snapshot,
        },
    },
};
use crate::{
    integrations::wechat::domain_info::{DomainInfo, DomainInfoError, WechatDomainInfo},
    platform::applications::Binding,
    platform::auth::EnabledApp,
};

/// 双栏事实的有效期。
///
/// 推导（与目录、健康同口径）：有效期必须大于「覆盖全部成员的轮数 × 作业周期 +
/// 续期余量」。双栏一次读取就是全量，周期 30 分钟；余量 10 分钟要能盖住一轮四段
/// 作业的最坏耗时（实测约 40 秒，单段最慢是健康测量）加调度抖动。下限因此是 40
/// 分钟，取 60 与目录、健康同值：一轮凭证或读取失败时，下一轮成功写入前双栏仍然
/// 有效，等于允许连续漏掉一轮。
///
/// 续期不改修订号：内容完全相同时只推进有效期，因此不会作废已写下的健康证据。
pub(crate) const DOMAIN_TTL_MS: u64 = 60 * 60 * 1000;

const TOKEN_BUDGET: Duration = Duration::from_secs(2);
const FETCH_BUDGET: Duration = Duration::from_secs(4);

/// 单轮同步的结论。错误只描述本应用本轮未能推进 domains，不改变既有事实。
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Synced {
    /// 读到完整双栏，内容与已发布的不同，推进了修订号。
    Applied { generation: i64 },
    /// 内容与已发布的双栏相同（或更新的代次已存在）：本轮只续期有效期，
    /// 修订号不变，已写下的健康证据继续有效。
    Unchanged,
    /// 当前没有目录发布事实，缺少对账基准，本轮不写双栏。
    NoCatalog,
    /// 没有可用凭证：应用未建立凭证缓存，或缓存两种发证方式都失败。
    NoToken,
    /// 读取端失败：微信错误码、畸形响应、超时或传输错误。
    FetchFailed(DomainInfoError),
    /// 发布写入被更新的代次或冲突取代。
    Publication(Publication),
    /// 读取结果或发布前提不满足（栏无法解析、目录在事务内已过期等），
    /// 事务回滚，既有域名证据保持不变。
    Rejected,
}

impl Synced {
    pub(crate) fn outcome(&self) -> &'static str {
        match self {
            Self::Applied { .. } => "applied",
            Self::Unchanged => "unchanged",
            Self::NoCatalog => "no_catalog",
            Self::NoToken => "no_token",
            Self::FetchFailed(_) => "fetch_failed",
            Self::Publication(_) => "publication_not_applied",
            Self::Rejected => "rejected",
        }
    }
}

/// 读取一个应用的双栏并写入 domains 发布事实。
///
/// `now_ms` 在每次取值时读取可信毫秒。外呼之前先记录目录与域名头，避免把
/// 读取期间并发推进的代次当作本轮期望代次；目录缺失时不建立任何外部请求，
/// 凭证由缓存按需获取，不与域名读取共用预算。
pub(crate) async fn sync_app(
    db: &DatabaseConnection,
    app: &EnabledApp,
    binding: &Binding,
    client: &WechatDomainInfo,
    now_ms: impl Fn() -> u64 + Sync,
) -> Result<Synced, StoreError> {
    if app.id() != binding.id() {
        return Err(StoreError::InvalidInput);
    }
    let authority = Authority {
        binding,
        catalog_source: CATALOG_SOURCE,
        domain_source: DOMAIN_SOURCE,
    };
    let catalog = current_catalog(db, &authority, now_ms()).await?;
    let Some(catalog) = catalog else {
        return Ok(Synced::NoCatalog);
    };
    // 先取域名头再外呼：外呼期间的并发推进由发布事务的期望代次兜底，
    // 这里读到的是「本轮开始时」的当前代次与修订号。
    let domains_head = stream_snapshot(db, &authority, Stream::Domains, now_ms()).await?;
    // 凭证由平台缓存统一获取：优先稳定端点，该 AppID 明确不支持时在同一
    // 缓存内回退普通端点。没有缓存或两条路径都拿不到才算 `NoToken`。
    // 具体原因不在这里留：令牌层已按端点与代次记过哪一步失败，本作业只表达
    // 「本轮没有凭据可写双栏」这一个结论，再记一遍只会重复且会带上票据细节。
    let lease = match app.access_token(Instant::now() + TOKEN_BUDGET).await {
        Ok(lease) => lease,
        Err(_) => return Ok(Synced::NoToken),
    };
    let Ok(token) = app.token_for_request(&lease) else {
        return Ok(Synced::NoToken);
    };
    let domains = match client.fetch(token, Instant::now() + FETCH_BUDGET).await {
        Ok(domains) => domains,
        Err(error) => {
            // 只有端点明确拒绝所用票据才反馈；超时和畸形响应不能证明凭证失效。
            if error == DomainInfoError::RejectedToken {
                app.reject_access_token(&lease);
            }
            return Ok(Synced::FetchFailed(error));
        }
    };
    publish_domains(
        db,
        &authority,
        ExpectedHeads {
            catalog,
            domains: domains_head.generation,
        },
        domains_head.revision,
        domains,
        now_ms,
    )
    .await
}

async fn publish_domains(
    db: &DatabaseConnection,
    authority: &Authority<'_>,
    expected: ExpectedHeads,
    published_revision: Option<String>,
    domains: DomainInfo,
    now_ms: impl Fn() -> u64 + Sync,
) -> Result<Synced, StoreError> {
    let columns = DomainColumns {
        requestdomain: domains.requestdomain,
        wsrequestdomain: domains.wsrequestdomain,
    };
    // 本轮内容对应的修订号：与已发布的相同就说明这次写入只是续期，不换身份。
    // 输入不合法时不预先比较，交给发布层统一拒绝（`Rejected`）。
    let unchanged = ConfirmedInput::Domains(&columns)
        .revision()
        .is_ok_and(|revision| Some(revision) == published_revision);
    let generation = expected
        .domains
        .unwrap_or(0)
        .checked_add(1)
        .filter(|generation| *generation > 0)
        .ok_or(StoreError::InvalidInput)?;
    let observed_at_ms = now_ms();
    if observed_at_ms > MAX_SAFE_INTEGER {
        return Err(StoreError::ClockUnavailable);
    }
    let expires_at_ms = observed_at_ms
        .checked_add(DOMAIN_TTL_MS)
        .filter(|deadline| *deadline <= MAX_SAFE_INTEGER)
        .ok_or(StoreError::InvalidInput)?;
    let batch = Batch {
        generation,
        batch_id: format!("wechat-domains-{generation}"),
        observed_at_ms,
        expires_at_ms: Some(expires_at_ms),
    };
    // 端点事实在发布事务内按当前目录代读取；没有登记时不构造缺失事件，
    // 但双栏本身仍然发布。这里不能外呼或另起事务。
    let fact_reader = async |txn: &DatabaseTransaction,
                             facts: &CurrentFacts|
           -> Result<Vec<EndpointFacts>, StoreError> {
        let revision = facts.catalog.revision();
        let records = endpoint_facts(txn, authority.binding.id().as_uuid(), &revision).await?;
        Ok(records
            .into_values()
            .map(|record| EndpointFacts {
                app_id: authority.binding.wechat_app_id().to_owned(),
                node_id: record.node_id,
                endpoint_revision: record.endpoint_revision,
                adapter_id: record.adapter_id,
                endpoint_fingerprint: record.endpoint_fingerprint,
                socket_port: record.socket_port,
                expires_at_ms: record.expires_at_ms,
                payload_limits: record.payload_limits,
            })
            .collect())
    };
    let outcome = match publish_confirmed_domains(
        db,
        authority,
        expected,
        &batch,
        &columns,
        || Ok(now_ms()),
        fact_reader,
    )
    .await
    {
        Ok(outcome) => outcome,
        // 栏无法解析或目录在事务内已过期：事务已回滚，不把单应用失败升级为
        // 整个任务失败，也不会覆盖既有证据。
        Err(StoreError::InvalidInput) => return Ok(Synced::Rejected),
        Err(error) => return Err(error),
    };
    Ok(match outcome {
        // 内容没变时这次写只续期：修订号不变，已写下的健康证据继续有效。
        Publication::Applied if unchanged => Synced::Unchanged,
        Publication::Applied => Synced::Applied { generation },
        Publication::Replay | Publication::Superseded => Synced::Unchanged,
        other => Synced::Publication(other),
    })
}

#[cfg(test)]
#[path = "domain_sync_tests.rs"]
mod tests;
