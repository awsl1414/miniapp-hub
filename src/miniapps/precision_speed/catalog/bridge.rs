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
            StoreError, Stream, catalog_revision, observed_generation, publish,
        },
        publication_snapshot::{EndpointFactRecord, write_endpoint_fact},
    },
    web_job::{
        node::Member as WebMember,
        source::SOURCE,
        store::{Current, current},
    },
};
use crate::platform::applications::Binding;
use sea_orm::DatabaseConnection;

/// 目录有效期。网页池本身没有截止时间，发布事实需要一个有限的读取窗口，
/// 由采集周期与下一轮成功采集共同约束；这里取保守值，过期即要求重新采集。
pub(crate) const CATALOG_TTL_MS: u64 = 30 * 60 * 1000;

/// 网页池节点的协议族标签，对应 T5 实测的 ver=2 协议：
/// 延迟走 `wss://…/ws` 文本回显，吞吐走同主机 `GET /download` 与 `POST /upload`。
pub(crate) const WEB_JOB_ADAPTER: &str = "speedtest-cn-v2";

fn fact_member(member: &WebMember, adapter_id: &str) -> FactMember {
    FactMember {
        id: member.id.clone(),
        label: member.host.clone(),
        operator: member.operator.clone(),
        province: member.province.clone(),
        city: member.city.clone(),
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
    if generation <= 0 {
        return Err(StoreError::Inconsistent);
    }
    let observed_at_ms = u64::try_from(observed_at_ms).map_err(|_| StoreError::Inconsistent)?;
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

/// 目录节点的默认载荷边界。真实测量适配器尚未实现，这些值只用于投影预算裁剪，
/// 不是测量结果；客户端拿到预算后由未来适配器按协议执行。
const DEFAULT_BUDGET: Budget = Budget {
    selection_max_ms: 1_200,
    selection_max_requests: 1,
    download_max_ms: 6_000,
    upload_max_ms: 6_000,
    download_max_bytes: 65_536,
    upload_max_bytes: 65_536,
    total_max_bytes: 131_072,
};

/// 一轮桥接的结果。`NotReady` 表示采集端还没有完整批次，不写发布事实。
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Bridged {
    NotReady,
    Applied { generation: i64, members: usize },
    Unchanged,
}

/// 把采集目录推进为发布事实，并为当前代写端点技术事实。
///
/// 健康与计量不在这里写入：真实双向协议未逆向，任何 `Completion` 都只能是
/// 伪造的吞吐证据。缺少健康时投影按设计返回 503，直到适配器与健康作业交付。
pub(crate) async fn publish_catalog(
    db: &DatabaseConnection,
    binding: &Binding,
    adapter_id: &str,
    now: impl Fn() -> u64,
) -> Result<Bridged, StoreError> {
    let Some(publication) = advance(db, binding, adapter_id, &now).await? else {
        return Ok(Bridged::NotReady);
    };
    if publication != Publication::Applied {
        return Ok(Bridged::Unchanged);
    }
    let Some(Current {
        generation,
        members,
        ..
    }) = current(db, SOURCE).await.map_err(StoreError::Database)?
    else {
        return Err(StoreError::Inconsistent);
    };
    let authority = Authority {
        binding,
        catalog_source: CATALOG_SOURCE,
        domain_source: super::DOMAIN_SOURCE,
    };
    // 端点事实绑定当前目录代；双栏未写入不影响登记，投影读取时再单独对账。
    let revision = catalog_revision(db, &authority)
        .await?
        .ok_or(StoreError::Inconsistent)?;
    for member in &members {
        // 采集成员与发布事实成员字段一一对应，端点事实必须绑定同一原文端点。
        let endpoints = fact_member(member, adapter_id).endpoints();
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
                payload_limits: DEFAULT_BUDGET,
                // 端点事实的截止跟随目录代，下一轮采集会以新代整体替换。
                expires_at_ms: now().saturating_add(CATALOG_TTL_MS),
            },
        )
        .await?;
    }
    Ok(Bridged::Applied {
        generation,
        members: members.len(),
    })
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
