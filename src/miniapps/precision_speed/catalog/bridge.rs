//! 采集结果到发布事实的桥接。
//!
//! 网页采集作业与发布事实是两套账本：前者按来源代记录每批采集和探测，
//! 后者按应用与域名记录候选投影读取的当前目录。这个模块只做一件事：
//! 在采集得到完整批次后，把成员映射为发布事实的目录批次并推进当前代。
//!
//! 它不产出健康或计量。真实双向健康协议未逆向，桥接不会伪造完成证据；
//! 因此桥接成功只意味着候选能读到目录，健康缺失时投影仍按设计返回 503。

use super::{
    CATALOG_SOURCE,
    publication_gate::{
        Budget,
        publication_facts::{
            Authority, Batch, ConfirmedInput, ControlFact, Member as FactMember, Publication,
            StoreError, Stream, catalog_revision, current_catalog_snapshot, observed_generation,
            publish,
        },
        publication_snapshot::{EndpointFactRecord, prune_stale_evidence, write_endpoint_fact},
    },
    web_job::{
        node::Member as WebMember,
        source::SOURCE,
        store::{Current, current},
    },
};
use crate::platform::applications::Binding;
use sea_orm::DatabaseConnection;

use crate::telemetry::LogDomain;

/// 目录有效期。
///
/// 推导（与健康、双栏同口径）：有效期必须大于「覆盖全部成员的轮数 × 作业周期 +
/// 续期余量」，否则上一轮证据在下一轮写入前就到期，候选在每个周期空窗一段。
/// 这里覆盖只需要一轮（采集就是全量），周期 30 分钟；余量 10 分钟要能盖住一轮四段
/// 作业的最坏耗时（实测约 40 秒，单段最慢是 15 个节点的健康测量）加调度抖动。
/// 下限因此是 40 分钟，取 60 与健康证据同值：某一轮采集或桥接失败时，下一轮写入前
/// 目录仍然有效，等于允许连续漏掉一轮。
pub(crate) const CATALOG_TTL_MS: u64 = 60 * 60 * 1000;

/// 网页池节点的协议族标签，对应 T5 实测的 ver=2 协议：
/// 延迟走 `wss://…/ws` 文本回显，吞吐走同主机 `GET /download` 与 `POST /upload`。
///
/// `-v3` 是采集口径版本，不是节点协议版本：客户端把延迟从「三次取中位数」改成「三次取
/// 最小值」、下行从单连接改成多连接合计，读数与 v2 不是同一个量。Hub 用
/// `(nodeId, methodId)` 给比较与榜单分组，两类读数混在一组会让比较失真，因此随客户端一起升级。
pub(crate) const WEB_JOB_ADAPTER: &str = "speedtest-cn-v3";

fn fact_member(member: &WebMember, adapter_id: &str) -> FactMember {
    FactMember {
        id: member.id.clone(),
        label: member.host.clone(),
        operator: member.operator.clone(),
        province: member.province.clone(),
        city: member.city.clone(),
        lat: member.lat,
        lon: member.lon,
        adapter_id: adapter_id.to_owned(),
        socket_url: member.socket_url.clone(),
        download_url: member.download_url.clone(),
        upload_url: member.upload_url.clone(),
        control: ControlFact::Socket,
    }
}

/// 把当前采集结果推进为发布事实。已有同级或更新代时保持幂等，不重复推进。
///
/// 返回 `Ok(None)` 表示采集端尚无完整批次，不写发布事实。
pub(crate) async fn advance(
    db: &DatabaseConnection,
    binding: &Binding,
    adapter_id: &str,
    now: impl Fn() -> u64,
) -> Result<Option<Publication>, StoreError> {
    let Some(Current {
        generation,
        batch_id,
        observed_at_ms,
        members,
    }) = current(db, SOURCE).await.map_err(StoreError::Database)?
    else {
        return Ok(None);
    };
    let authority = Authority {
        binding,
        catalog_source: CATALOG_SOURCE,
        domain_source: super::DOMAIN_SOURCE,
    };
    // 采集批次序号本身单调且每个完整批次递增，可以直接作为发布事实的代次：
    // 重放同一批不会推进目录，新一轮采集不会被旧代覆盖。
    let expected = observed_generation(db, &authority, Stream::Catalog).await?;
    // 采集批次序号从 1 起，非正数只可能是采集端把库写坏了：需要人工看采集账本。
    if generation <= 0 {
        return Err(StoreError::Inconsistent("observed_generation_not_positive"));
    }
    let observed_at_ms = u64::try_from(observed_at_ms)
        .map_err(|_| StoreError::Inconsistent("observed_batch_timestamp_negative"))?;
    let expires_at_ms = observed_at_ms
        .checked_add(CATALOG_TTL_MS)
        .filter(|deadline| *deadline <= super::publication_gate::MAX_SAFE_INTEGER)
        .ok_or(StoreError::InvalidInput)?;
    let batch = Batch {
        generation,
        batch_id,
        observed_at_ms,
        expires_at_ms: Some(expires_at_ms),
    };
    let members = members
        .iter()
        .map(|member| fact_member(member, adapter_id))
        .collect::<Vec<_>>();
    publish(
        db,
        &authority,
        expected,
        &batch,
        ConfirmedInput::Catalog(&members),
        || Ok(now()),
    )
    .await
    .map(Some)
}

/// 一轮桥接的结果。`NotReady` 表示采集端还没有完整批次，不写发布事实。
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Bridged {
    NotReady,
    /// 推进了一个内容不同的新代。
    Applied {
        generation: i64,
        members: usize,
    },
    /// 内容未变：批次与有效期已续上，但修订号不变，已写下的健康证据继续有效。
    Unchanged,
}

/// 把采集目录推进为发布事实，并为当前代写端点技术事实。
///
/// `budget` 是启动预检通过的测速预算（`settings.products.precision_speed.budget`），
/// 原样写进每个节点的端点事实：上行、下行各自「时长或流量先到先停」，客户端
/// 拿到的就是这份额度，测速字节由客户端直连节点收发，Hub 不代理也不计量。
///
/// 健康与计量不在这里写入：真实双向协议未逆向，任何 `Completion` 都只能是
/// 伪造的吞吐证据。缺少健康时投影按设计返回 503，直到适配器与健康作业交付。
///
/// 端点事实按「当前目录代」独立补齐，不随 `advance` 的推进结果早退：目录
/// 已经推进、端点上一次却没写成功（迁移晚于桥接、写口曾失败）时，重跑仍须
/// 把缺失的当前代事实补上，否则该代永远读不到端点证据。
pub(crate) async fn publish_catalog(
    db: &DatabaseConnection,
    binding: &Binding,
    adapter_id: &str,
    budget: Budget,
    now: impl Fn() -> u64,
) -> Result<Bridged, StoreError> {
    let authority = Authority {
        binding,
        catalog_source: CATALOG_SOURCE,
        domain_source: super::DOMAIN_SOURCE,
    };
    // 推进前的修订号：修订号只由内容决定，因此推进后相同就说明本轮只是续期。
    let before = catalog_revision(db, &authority).await?;
    let Some(publication) = advance(db, binding, adapter_id, &now).await? else {
        return Ok(Bridged::NotReady);
    };
    // 以当前已提交的目录为唯一依据：`Applied` 刚推进成功，`Unchanged` 表示
    // 该代更早已提交。两条路径读同一份修订号与成员，端点事实因此总是绑定
    // 当前代，而不是本轮输入里的旧成员。
    let Some((generation, revision, members)) = current_catalog_snapshot(db, &authority).await?
    else {
        // 目录已被撤销：没有当前代就没有可登记的成员，也没有端点事实可写。
        return Ok(Bridged::Unchanged);
    };
    // 端点事实绑定当前目录代；双栏未写入不影响登记，投影读取时再单独对账。
    for member in &members {
        // 采集成员与发布事实成员字段一一对应，端点事实必须绑定同一原文端点。
        let endpoints = member.endpoints();
        let Some((socket, _)) = endpoints.validated() else {
            return Err(StoreError::InvalidInput);
        };
        let fingerprint = endpoints.fingerprint();
        write_endpoint_fact(
            db,
            binding.id(),
            &revision,
            &EndpointFactRecord {
                node_id: member.id.clone(),
                endpoint_revision: endpoint_revision(&fingerprint),
                adapter_id: adapter_id.to_owned(),
                endpoint_fingerprint: fingerprint,
                socket_port: socket.effective_port(),
                payload_limits: budget,
                // 端点事实属于当前目录代：截止跟随本轮桥接时间而非采集时间。
                // 补写陈旧代的缺失事实同样按「现在」续期，因为投影与该代目录
                // 的有效期一起约束它；目录过期后修订号不再被读取。
                expires_at_ms: now().saturating_add(CATALOG_TTL_MS),
            },
        )
        .await?;
    }
    // 证据表按「当前目录成员」对齐：不属于当前目录的旧行（节点下架、目录换代）
    // 否则会永久残留，既占空间，也会让「有多少有效证据」这类排查结论失真。
    // 清理实现属于读侧证据模块，桥接只负责在目录推进后调用它。
    let member_keys = members
        .iter()
        .map(|member| member.id.clone())
        .collect::<Vec<_>>();
    let removed = prune_stale_evidence(db, binding.id(), &member_keys).await?;
    if removed > 0 {
        crate::log_info!(
            LogDomain::MINIAPP_PRECISION_SPEED,
            app_id = %binding.id().as_uuid(),
            removed,
            catalog_revision = %revision,
            "precision_speed_stale_evidence_pruned"
        );
    }
    if publication == Publication::Applied && before.as_deref() != Some(revision.as_str()) {
        return Ok(Bridged::Applied {
            generation,
            members: members.len(),
        });
    }
    Ok(Bridged::Unchanged)
}

/// 端点代次只由端点指纹派生：同一地址换版得到新代次，旧健康证据随之失效。
fn endpoint_revision(fingerprint: &[u8; 32]) -> String {
    use std::fmt::Write as _;
    let mut revision = String::with_capacity(32);
    for byte in &fingerprint[..12] {
        let _ = write!(revision, "{byte:02x}");
    }
    revision
}
