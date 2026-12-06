//! 覆盖键归集的单元测试。
//!
//! 真实回归在 `tests/precision_speed_domain_missing.rs`：吞吐端点纳入
//! `requestdomain` 对账后，事件计数按覆盖键而非端点条数增长。这里锁定
//! 「同一节点的下载与上传同主机同端口时只计一次影响」这一条。

use super::super::super::{Budget, DomainEvidence, EndpointFacts};
use super::super::{Batch, ControlFact, CurrentFacts, Member, RecordedBatch};
use super::{Coverage, coverage};
use crate::platform::applications::{AppId, Binding};
use sea_orm::prelude::Uuid;

const NOW: u64 = 500;

fn binding() -> Binding {
    Binding::new(
        AppId::new(Uuid::from_u128(1)).unwrap(),
        "coverage-a".into(),
        "wx-coverage-a".into(),
    )
    .unwrap()
}

fn member(id: &str, port: u16, request: bool) -> Member {
    Member {
        id: id.into(),
        label: "合成站点".into(),
        operator: None,
        province: None,
        city: None,
        lat: None,
        lon: None,
        adapter_id: "fixture-adapter".into(),
        socket_url: format!("wss://NODE.example.invalid:{port}/socket"),
        download_url: format!("https://node.example.invalid:{port}/download"),
        upload_url: format!("https://node.example.invalid:{port}/upload"),
        control: if request {
            ControlFact::HttpsRequest {
                url: "https://node.example.invalid:443/select".into(),
            }
        } else {
            ControlFact::Socket
        },
    }
}

fn endpoint_facts(binding: &Binding, member: &Member, port: u16) -> EndpointFacts {
    EndpointFacts {
        app_id: binding.wechat_app_id().into(),
        node_id: member.id.clone(),
        endpoint_revision: "endpoint-1".into(),
        adapter_id: member.adapter_id.clone(),
        endpoint_fingerprint: member.endpoints().fingerprint(),
        socket_port: port,
        expires_at_ms: NOW + 100,
        payload_limits: Budget {
            selection_max_ms: 1,
            selection_max_requests: 1,
            download_max_ms: 1,
            upload_max_ms: 1,
            download_max_bytes: 1,
            upload_max_bytes: 1,
            total_max_bytes: 2,
        },
    }
}

fn recorded() -> RecordedBatch {
    RecordedBatch {
        batch: Batch {
            generation: 1,
            batch_id: "fixture-1".into(),
            observed_at_ms: 100,
            expires_at_ms: Some(NOW + 100),
        },
        recorded_at_ms: 100,
        fingerprint: [0; 32],
    }
}

fn facts(binding: &Binding, members: Vec<Member>, requestdomain: Vec<String>) -> CurrentFacts {
    CurrentFacts {
        catalog: recorded(),
        members,
        domains: recorded(),
        domain_evidence: DomainEvidence {
            app_id: binding.wechat_app_id().into(),
            revision: "1-00".into(),
            expires_at_ms: NOW + 100,
            requestdomain,
            wsrequestdomain: vec!["wss://node.example.invalid".into()],
        },
    }
}

fn keys(coverage: &[Coverage]) -> Vec<(String, u16, u16)> {
    let mut keys = coverage
        .iter()
        .map(|entry| (format!("{:?}", entry.column), entry.port, entry.impact))
        .collect::<Vec<_>>();
    keys.sort_unstable();
    keys
}

#[test]
fn download_and_upload_on_the_same_host_port_count_one_node() {
    // 下载与上传同主机同端口：request 覆盖键只出现一次，影响面为 1。
    let binding = binding();
    let node = member("node-a", 8443, false);
    let current = facts(&binding, vec![node.clone()], vec![]);
    let observed = coverage(
        &binding,
        &current,
        vec![endpoint_facts(&binding, &node, 8443)],
        NOW,
    )
    .unwrap();
    assert_eq!(
        keys(&observed),
        [
            ("Request".to_owned(), 8443, 1),
            ("Socket".to_owned(), 8443, 1)
        ]
    );
}

#[test]
fn impact_counts_distinct_nodes_not_endpoints() {
    // 两个节点、同一 HTTPS 端口：影响面是 2，不是 4（下载与上传各算一次）。
    let binding = binding();
    let first = member("node-a", 8443, false);
    let second = member("node-b", 8443, false);
    let current = facts(&binding, vec![first.clone(), second.clone()], vec![]);
    let observed = coverage(
        &binding,
        &current,
        vec![
            endpoint_facts(&binding, &first, 8443),
            endpoint_facts(&binding, &second, 8443),
        ],
        NOW,
    )
    .unwrap();
    assert_eq!(
        keys(&observed),
        [
            ("Request".to_owned(), 8443, 2),
            ("Socket".to_owned(), 8443, 2)
        ]
    );
}

#[test]
fn control_endpoint_and_throughput_endpoints_are_separate_keys() {
    // 控制入口显式 :443，与吞吐端点的 :8443 是两条 request 覆盖键。
    let binding = binding();
    let node = member("node-a", 8443, true);
    let current = facts(&binding, vec![node.clone()], vec![]);
    let observed = coverage(
        &binding,
        &current,
        vec![endpoint_facts(&binding, &node, 8443)],
        NOW,
    )
    .unwrap();
    assert_eq!(
        keys(&observed),
        [
            ("Request".to_owned(), 443, 1),
            ("Request".to_owned(), 8443, 1),
            ("Socket".to_owned(), 8443, 1),
        ]
    );
}
