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
