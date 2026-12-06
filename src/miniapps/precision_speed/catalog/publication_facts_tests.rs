use super::*;

const DEADLINE: u64 = 2000;

fn member(path: &str) -> Member {
    Member {
        id: "fixture-node".into(),
        label: "合成站点".into(),
        operator: None,
        province: None,
        city: None,
        lat: None,
        lon: None,
        adapter_id: "fixture-adapter".into(),
        socket_url: format!("wss://node.example.invalid:8443/{path}"),
        download_url: "https://node.example.invalid:8443/download".into(),
        upload_url: "https://node.example.invalid:8443/upload".into(),
        control: ControlFact::HttpsRequest {
            url: "https://node.example.invalid:443/select".into(),
        },
    }
}

fn columns() -> DomainColumns {
    DomainColumns {
        requestdomain: vec![
            "https://node.example.invalid:443".into(),
            "https://node.example.invalid:8443".into(),
        ],
        wsrequestdomain: vec!["wss://node.example.invalid".into()],
    }
}

#[test]
fn complete_columns_preserve_explicit_port_and_do_not_cross() {
    for bad in [
        r#"{}"#,
        r#"{"requestdomain":[]}"#,
        r#"{"requestdomain":[],"wsrequestdomain":null}"#,
        r#"{"requestdomain":"","wsrequestdomain":[]}"#,
    ] {
        assert!(serde_json::from_str::<DomainColumns>(bad).is_err());
    }
    let facts = columns();
    let domains = Domains::parse(&facts.evidence("fixture", "v1".into(), DEADLINE)).unwrap();
    let endpoints = member("old").endpoints();
    let (socket, https) = endpoints.validated().unwrap();
    // 上传端点同属节点主机；控制入口用显式 :443 恰好命中 request 栏。下行已提升到
    // 响应级，不再出现在这条校验里。
    assert_eq!(https.len(), 2);
    assert!(
        https
            .iter()
            .all(|endpoint| domains.allows_request(endpoint))
    );
    let implicit =
        super::super::Endpoint::parse("https://node.example.invalid/select", "https").unwrap();
    assert!(!domains.allows_request(&implicit));
    assert!(domains.sockets.contains(&socket.host));
    let swapped = DomainColumns {
        requestdomain: facts.wsrequestdomain,
        wsrequestdomain: facts.requestdomain,
    };
    assert!(matches!(
        ConfirmedInput::Domains(&swapped).encode(),
        Err(StoreError::InvalidInput)
    ));
}

#[allow(dead_code, reason = "仅专库集成测试需要暂停提交前的事务")]
pub(crate) async fn stage_catalog_for_test(
    txn: &DatabaseTransaction,
    authority: &Authority<'_>,
    expected_generation: Option<i64>,
    batch: &Batch,
    members: &[Member],
    now_ms: u64,
) -> Result<Publication, StoreError> {
    let (stream, payload) = ConfirmedInput::Catalog(members).encode()?;
    stage(
        txn,
        authority,
        stream,
        expected_generation,
        batch,
        payload,
        &mut super::WriteClock::new(|| Ok(now_ms)),
    )
    .await
}

fn batch(generation: i64, payload: &serde_json::Value) -> RecordedBatch {
    RecordedBatch {
        batch: Batch {
            generation,
            batch_id: format!("fixture-batch-{generation}"),
            observed_at_ms: generation.unsigned_abs().max(1) * 1_000,
            expires_at_ms: Some(DEADLINE),
        },
        recorded_at_ms: 1,
        fingerprint: fingerprint(&Some(payload.clone())).unwrap(),
    }
}

/// 修订号只由内容决定：换批次代次不等于换身份。
///
/// 它是健康证据的归属之一。若修订号里带 `generation`，每轮例行续期都会把刚写完的
/// 健康证据整体作废，候选在每个周期固定空窗一段——这正是本次修复要消除的缺陷。
#[test]
fn revision_is_content_addressed_across_generations() {
    let payload = serde_json::to_value(vec![member("ws")]).unwrap();
    assert_eq!(batch(1, &payload).revision(), batch(2, &payload).revision());
    assert_eq!(batch(1, &payload).revision().len(), 64);
    // 写口判断「本轮内容与已发布是否同一身份」用的也是这一个口径。
    let members = vec![member("ws")];
    assert_eq!(
        ConfirmedInput::Catalog(&members).revision().unwrap(),
        batch(1, &payload).revision()
    );
}

/// 内容变化必须换修订号：旧健康证据不能继承到新端点。
#[test]
fn revision_changes_with_content() {
    let before = serde_json::to_value(vec![member("ws")]).unwrap();
    let after = serde_json::to_value(vec![member("ws-v2")]).unwrap();
    assert_ne!(batch(3, &before).revision(), batch(3, &after).revision());
}

/// 双栏与目录共用同一口径：内容相同的续期不换修订号。
#[test]
fn domain_revision_is_content_addressed() {
    let columns = columns();
    let first = ConfirmedInput::Domains(&columns).revision().unwrap();
    let again = ConfirmedInput::Domains(&columns).revision().unwrap();
    assert_eq!(first, again);
    let changed = DomainColumns {
        requestdomain: vec!["https://node.example.invalid:8443".into()],
        wsrequestdomain: vec!["wss://node.example.invalid".into()],
    };
    assert_ne!(first, ConfirmedInput::Domains(&changed).revision().unwrap());
}
