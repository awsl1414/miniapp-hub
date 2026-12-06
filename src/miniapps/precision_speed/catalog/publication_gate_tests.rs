use super::*;
use serde_json::json;

pub(crate) const NOW: u64 = 1_796_083_200_000;
pub(crate) const APP: &str = "wx0000000000000001";
pub(crate) const HUB: &str =
    "https://hub.example.invalid/api/v1/apps/ps-a/precision-speed/speed-tests/candidates";
pub(crate) const ADAPTER: &str = "fixture-completion-v1";
const ROUND: &str = "fixture-round-a";

/// 夹具直链地址。必须在 `fixture()` 的 requestdomain 里，读侧才认为客户端能取到它。
pub(crate) const DIRECT: &str = "https://direct.example.invalid/ubuntu-26.04-live-server-amd64.iso";

/// 直链模式的下载源夹具。
pub(crate) fn direct() -> DownloadPlan {
    DownloadPlan::direct(DIRECT).expect("夹具直链地址合法")
}

pub(crate) fn fixture() -> Snapshot {
    let endpoints = Endpoints {
        socket_url: "wss://node-a.example.invalid:51090/ws".into(),
        download_url: "https://node-a.example.invalid:51090/download".into(),
        upload_url: "https://node-a.example.invalid:51090/upload".into(),
        control: Control::HttpsRequest {
            url: "https://node-a.example.invalid:51090/hello".into(),
        },
    };
    let fingerprint = endpoints.fingerprint();
    let limits = Budget {
        selection_max_ms: 1200,
        selection_max_requests: 1,
        download_max_ms: 10_000,
        upload_max_ms: 10_000,
        download_max_bytes: 10_000_000_000,
        upload_max_bytes: 1_000_000_000,
        total_max_bytes: 11_000_000_000,
    };
    Snapshot {
        version: 1,
        snapshot_version: "fixture-release-1".into(),
        app_id: APP.into(),
        catalog_revision: "fixture-catalog".into(),
        catalog_expires_at_ms: NOW + 120_000,
        publication_expires_at_ms: NOW + 180_000,
        domains: Some(DomainEvidence {
            app_id: APP.into(),
            revision: "fixture-domains".into(),
            expires_at_ms: NOW + 90_000,
            requestdomain: vec![
                "https://hub.example.invalid".into(),
                "https://node-a.example.invalid:51090".into(),
                "https://direct.example.invalid".into(),
            ],
            wsrequestdomain: vec!["wss://node-a.example.invalid".into()],
        }),
        region: None,
        ranked_nodes: vec![Node {
            id: "fixture-site-a".into(),
            label: "合成站 A".into(),
            operator: None,
            province: None,
            city: None,
            lat: None,
            lon: None,
            adapter_id: ADAPTER.into(),
            endpoints,
            endpoint_facts: Some(EndpointFacts {
                app_id: APP.into(),
                node_id: "fixture-site-a".into(),
                endpoint_revision: "fixture-endpoint-1".into(),
                adapter_id: ADAPTER.into(),
                endpoint_fingerprint: fingerprint,
                socket_port: 51090,
                expires_at_ms: NOW + 100_000,
                payload_limits: limits,
            }),
            capacity: Capacity::Available,
            health: Some(Health {
                binding: MeasurementBinding {
                    app_id: APP.into(),
                    node_id: "fixture-site-a".into(),
                    snapshot_version: "fixture-release-1".into(),
                    catalog_revision: "fixture-catalog".into(),
                    endpoint_revision: "fixture-endpoint-1".into(),
                    domain_revision: "fixture-domains".into(),
                    endpoint_fingerprint: fingerprint,
                    adapter_id: ADAPTER.into(),
                },
                completed_at_ms: NOW - 10,
                expires_at_ms: NOW + 60_000,
                current_round: ROUND.into(),
                failure_streak: 0,
                evidence: HealthEvidence::Healthy {
                    completion: Completion {
                        round: ROUND.into(),
                        download_end: Some(DownloadEnd {
                            round: ROUND.into(),
                            effective_bytes: 65536,
                            elapsed_ms: 1024,
                        }),
                        upload_end_receipt: Some(UploadReceipt {
                            ack_round: ROUND.into(),
                            server_received_bytes: 65536,
                            elapsed_ms: 512,
                        }),
                        consumed_payload: ConsumedPayload {
                            download_bytes: 65536,
                            upload_bytes: 65536,
                        },
                    },
                },
            }),
        }],
    }
}

fn project_with(
    snapshot: &Snapshot,
    now: u64,
    download: &DownloadPlan,
) -> Result<CandidatePublication, Unavailable> {
    snapshot.project_fixture(APP, HUB, now, download)
}

fn project(snapshot: &Snapshot, now: u64) -> Result<CandidatePublication, Unavailable> {
    project_with(snapshot, now, &direct())
}

fn rejects(snapshot: &Snapshot) {
    assert_eq!(project(snapshot, NOW), Err(Unavailable));
}

fn rebind_endpoint(node: &mut Node) {
    let fingerprint = node.endpoints.fingerprint();
    node.endpoint_facts.as_mut().unwrap().endpoint_fingerprint = fingerprint;
    node.health.as_mut().unwrap().binding.endpoint_fingerprint = fingerprint;
}

#[test]
fn n02_fixture_projection_matches_v1_and_default_path_accepts_no_fixture_adapter() {
    let snapshot = fixture();
    assert_eq!(snapshot.project(APP, HUB, NOW, &direct()), Err(Unavailable));
    let actual = serde_json::to_value(project(&snapshot, NOW).unwrap()).unwrap();
    let expected = json!({
        "version": 1,
        "snapshotVersion": "fixture-release-1",
        "asOfMs": NOW,
        "expiresAtMs": NOW + 60_000,
        "download": {"url": DIRECT, "source": "direct"},
        "candidates": [{
            "id": "fixture-site-a",
            "label": "合成站 A",
            "operator": null,
            "province": null,
            "city": null,
            "adapterId": "fixture-completion-v1",
            "expiresAtMs": NOW + 60_000,
            "socketUrl": "wss://node-a.example.invalid:51090/ws",
            "uploadUrl": "https://node-a.example.invalid:51090/upload",
            "control": {"kind": "https-request", "url": "https://node-a.example.invalid:51090/hello"},
            "budget": {"selectionMaxMs": 1200, "selectionMaxRequests": 1,
                       "downloadMaxMs": 10000, "uploadMaxMs": 10000,
                       "downloadMaxBytes": 10_000_000_000_u64, "uploadMaxBytes": 1_000_000_000,
                       "totalMaxBytes": 11_000_000_000_u64}
        }]
    });
    assert_eq!(actual, expected);
}

#[test]
fn n02_rejects_wrong_version_identity_endpoint_shape_and_unknown_adapter() {
    let mut snapshot = fixture();
    snapshot.version = 2;
    rejects(&snapshot);
    for id in ["", "source:123", &"x".repeat(129)] {
        let mut snapshot = fixture();
        snapshot.ranked_nodes[0].id = id.into();
        snapshot.ranked_nodes[0]
            .endpoint_facts
            .as_mut()
            .unwrap()
            .node_id = id.into();
        snapshot.ranked_nodes[0]
            .health
            .as_mut()
            .unwrap()
            .binding
            .node_id = id.into();
        rejects(&snapshot);
    }
    let mut snapshot = fixture();
    snapshot.ranked_nodes[0].adapter_id = "fixture-unrecognized".into();
    snapshot.ranked_nodes[0]
        .endpoint_facts
        .as_mut()
        .unwrap()
        .adapter_id = "fixture-unrecognized".into();
    snapshot.ranked_nodes[0]
        .health
        .as_mut()
        .unwrap()
        .binding
        .adapter_id = "fixture-unrecognized".into();
    rejects(&snapshot);
    for raw in [
        &fixture().ranked_nodes[0]
            .endpoints
            .socket_url
            .replacen("wss", "ws", 1),
        "wss:///node-a.example.invalid:51090/ws",
        "wss://node-a.example.invalid.:51090/ws",
        "wss://*.example.invalid:51090/ws",
        "wss://-a.example.invalid:51090/ws",
        "wss://a..example.invalid:51090/ws",
        "wss://127.0.0.1:51090/ws",
        "wss://[::1]:51090/ws",
        "wss://localhost:51090/ws",
        "wss://n%6fde-a.example.invalid:51090/ws",
        "wss://@node-a.example.invalid:51090/ws",
        "wss://node-a.example.invalid:0/ws",
        "wss://node-a.example.invalid:65536/ws",
        "wss://node-a.example.invalid:/ws",
        "wss://node-a.example.invalid:51090/ws#",
        "wss://node-a.example.invalid:51090/ws?fixture=%q0",
        "wss://node-a.example.invalid:51090/w\ns",
        "wss://node-a.example.invalid:51090\\ws",
    ] {
        assert!(Endpoint::parse(raw, "wss").is_none(), "{raw:?}");
    }
    let mut snapshot = fixture();
    let node = &mut snapshot.ranked_nodes[0];
    node.endpoints.control = Control::HttpsRequest {
        url: "https://other.example.invalid:51090/hello".into(),
    };
    rebind_endpoint(node);
    snapshot
        .domains
        .as_mut()
        .unwrap()
        .requestdomain
        .push("https://other.example.invalid:51090".into());
    rejects(&snapshot);
}

#[test]
fn n02_filters_in_order_deduplicates_wss_and_rejects_identity_conflict() {
    let mut snapshot = fixture();
    let original = snapshot.ranked_nodes[0].clone();
    snapshot.ranked_nodes.push(original.clone());
    rejects(&snapshot);
    snapshot.ranked_nodes.pop();
    for (id, path, expires_offset) in [
        ("fixture-duplicate", "/ws", 2_000),
        ("fixture-two", "/ws2", 20_000),
        ("fixture-three", "/ws3", 30_000),
        ("fixture-four", "/ws4", 1_000),
    ] {
        let mut node = original.clone();
        node.id = id.into();
        node.endpoints.socket_url = format!("wss://NODE-A.example.invalid:51090{path}");
        rebind_endpoint(&mut node);
        node.endpoint_facts.as_mut().unwrap().node_id = id.into();
        let health = node.health.as_mut().unwrap();
        health.expires_at_ms = NOW + expires_offset;
        health.binding.node_id = id.into();
        snapshot.ranked_nodes.push(node);
    }
    let publication = project(&snapshot, NOW).unwrap();
    // 截止取全部入选节点的最早一到：`fixture-four` 最短，不再被条数上限截掉。
    assert_eq!(publication.expires_at_ms, NOW + 1_000);
    // 去重与身份冲突只看「留下哪些节点」；具体先后由打分决定，这里按 ID 对照集合。
    let mut ids = publication
        .candidates
        .iter()
        .map(|c| c.id.as_str())
        .collect::<Vec<_>>();
    ids.sort_unstable();
    assert_eq!(
        ids,
        [
            "fixture-four",
            "fixture-site-a",
            "fixture-three",
            "fixture-two"
        ]
    );
}

/// 造一个合格节点：延续 `fixture()` 的端点与证据，只换身份、主机和 WSS 路径。
fn site(index: usize) -> Node {
    let mut node = fixture().ranked_nodes[0].clone();
    let id = format!("fixture-site-{index:02}");
    node.id = id.clone();
    node.endpoint_facts.as_mut().unwrap().node_id = id.clone();
    node.endpoints.socket_url = format!("wss://node-{index:02}.example.invalid:51090/ws");
    node.endpoints.download_url = format!("https://node-{index:02}.example.invalid:51090/download");
    node.endpoints.upload_url = format!("https://node-{index:02}.example.invalid:51090/upload");
    node.endpoints.control = Control::HttpsRequest {
        url: format!("https://node-{index:02}.example.invalid:51090/hello"),
    };
    rebind_endpoint(&mut node);
    let health = node.health.as_mut().unwrap();
    health.binding.node_id = id;
    node
}

/// 把目录换成 `count` 个独立合格节点，并把每台主机写进双栏证据。
fn catalog_with(count: usize) -> Snapshot {
    let mut snapshot = fixture();
    let domains = snapshot.domains.as_mut().unwrap();
    for index in 1..=count {
        domains
            .requestdomain
            .push(format!("https://node-{index:02}.example.invalid:51090"));
        domains
            .wsrequestdomain
            .push(format!("wss://node-{index:02}.example.invalid"));
    }
    snapshot.ranked_nodes = (1..=count).map(site).collect();
    snapshot
}

#[test]
fn n02_publishes_every_qualified_node_below_the_bound() {
    // 目录里的合格节点全出，不按名次裁剪：选站排序在客户端完成。
    let expected: Vec<String> = (1..=5)
        .map(|index| format!("fixture-site-{index:02}"))
        .collect();
    let publication = project(&catalog_with(5), NOW).unwrap();
    assert_eq!(
        publication
            .candidates
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        expected
    );
}

#[test]
fn n02_caps_at_the_bound_and_drops_the_rest_in_catalog_order() {
    // 上界前面一个、正好到界、以及上游目录的 15 个成员都只按目录成员顺序取前
    // `MAX_PUBLISHED_CANDIDATES` 个：不重排、不挑选。剩下的一次响应仍须在
    // `MAX_RESPONSE_BYTES` 以内，否则整条响应会退化成 503。
    for count in [
        MAX_PUBLISHED_CANDIDATES + 1,
        MAX_PUBLISHED_CANDIDATES + 2,
        15,
    ] {
        let publication = project(&catalog_with(count), NOW).unwrap();
        let ids: Vec<&str> = publication
            .candidates
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        assert_eq!(ids.len(), MAX_PUBLISHED_CANDIDATES, "{count}");
        assert_eq!(ids[0], "fixture-site-01");
        assert_eq!(
            ids[MAX_PUBLISHED_CANDIDATES - 1],
            format!("fixture-site-{MAX_PUBLISHED_CANDIDATES:02}")
        );
        assert!(serde_json::to_vec(&publication).unwrap().len() <= MAX_RESPONSE_BYTES);
    }
}

#[test]
fn n03_upload_endpoint_must_share_the_socket_authority() {
    // 客户端要求 socket 与 upload 同主机同端口；Hub 放行不同端口会让候选表面 200、
    // 客户端整条丢弃。
    let mut snapshot = fixture();
    let node = &mut snapshot.ranked_nodes[0];
    node.endpoints.upload_url = "https://node-a.example.invalid:443/upload".into();
    rebind_endpoint(node);
    snapshot
        .domains
        .as_mut()
        .unwrap()
        .requestdomain
        .push("https://node-a.example.invalid:443".into());
    rejects(&snapshot);

    // 省略端口等价于 :443；socket 在 :443 时，隐式与显式端口的端点都应放行。
    let mut same_default_port = fixture();
    let node = &mut same_default_port.ranked_nodes[0];
    node.endpoints.socket_url = "wss://node-a.example.invalid/ws".into();
    node.endpoints.upload_url = "https://node-a.example.invalid:443/upload".into();
    node.endpoints.control = Control::Socket;
    rebind_endpoint(node);
    node.endpoint_facts.as_mut().unwrap().socket_port = 443;
    same_default_port.domains.as_mut().unwrap().requestdomain = vec![
        "https://hub.example.invalid".into(),
        "https://node-a.example.invalid".into(),
        "https://node-a.example.invalid:443".into(),
        "https://direct.example.invalid".into(),
    ];
    assert!(project(&same_default_port, NOW).is_ok());
}

#[test]
fn n03_node_download_is_not_an_endpoint_fact_but_is_a_candidate_field() {
    // 节点自带的 `/download` 不参与同主机同端口校验，也不进入端点指纹：换下行地址
    // 只是换测速目标，不该让既有健康证据整体失效。直链模式下它完全不出现，
    // 候选不带 `downloadUrl`，下行只由响应级 `download.url` 指定。
    let mut snapshot = fixture();
    let node = &mut snapshot.ranked_nodes[0];
    let before = node.endpoints.fingerprint();
    node.endpoints.download_url = "https://unrelated.example.invalid/download".into();
    assert_eq!(before, node.endpoints.fingerprint());
    let output = serde_json::to_value(project(&snapshot, NOW).unwrap()).unwrap();
    assert_eq!(output["download"]["url"], DIRECT);
    // 下载方式显式标出，客户端按它走 Range 分段而不是节点的大小参数。
    assert_eq!(output["download"]["source"], "direct");
    assert!(output["candidates"][0].get("downloadUrl").is_none());
}

#[test]
fn n03_node_plan_publishes_every_candidate_with_its_own_download() {
    // 节点模式下每条候选自带自己节点的 `/download`：行下与上行因此永远落在同一个
    // 节点上，榜单不会把一个节点的下行记到另一个节点名下。候选照旧出满上限，
    // 客户端才对多条候选探测选优。
    let publication = project_with(&catalog_with(6), NOW, &DownloadPlan::Node).unwrap();
    assert_eq!(publication.candidates.len(), MAX_PUBLISHED_CANDIDATES);
    let output = serde_json::to_value(&publication).unwrap();
    // 响应级只有来源标签，没有地址：地址跟着候选走。
    assert_eq!(output["download"]["source"], "node");
    assert!(output["download"].get("url").is_none());
    for index in 1..=MAX_PUBLISHED_CANDIDATES {
        let candidate = &output["candidates"][index - 1];
        assert_eq!(candidate["id"], format!("fixture-site-{index:02}"));
        assert_eq!(
            candidate["downloadUrl"],
            format!("https://node-{index:02}.example.invalid:51090/download")
        );
    }
    // 直链模式下同一目录也出满 6 条，但候选不带下载地址，地址只有响应级一个。
    let direct_publication = project(&catalog_with(6), NOW).unwrap();
    assert_eq!(
        direct_publication.candidates.len(),
        MAX_PUBLISHED_CANDIDATES
    );
    let direct_output = serde_json::to_value(&direct_publication).unwrap();
    assert_eq!(direct_output["download"]["url"], DIRECT);
    assert_eq!(direct_output["download"]["source"], "direct");
    for candidate in direct_output["candidates"].as_array().unwrap() {
        assert!(candidate.get("downloadUrl").is_none());
    }
}

#[test]
fn n03_node_download_must_be_permitted_by_the_request_column() {
    // 节点模式的下载地址逐条核对 requestdomain：没登记的那条不下发（客户端一定取不到），
    // 而不是让整条响应 503 或下发一个必然失败的地址。
    let mut snapshot = catalog_with(2);
    snapshot.ranked_nodes[1].endpoints.download_url =
        "https://unregistered.example.invalid:51090/download".into();
    let publication = project_with(&snapshot, NOW, &DownloadPlan::Node).unwrap();
    assert_eq!(
        publication
            .candidates
            .iter()
            .map(|candidate| candidate.id.as_str())
            .collect::<Vec<_>>(),
        ["fixture-site-01"]
    );
    // 没有任何候选的下载地址登记时整条响应不可用：没有可下发的下行来源。
    let mut none_registered = catalog_with(1);
    none_registered.ranked_nodes[0].endpoints.download_url =
        "https://unregistered.example.invalid:51090/download".into();
    assert_eq!(
        project_with(&none_registered, NOW, &DownloadPlan::Node),
        Err(Unavailable)
    );
    // 直链模式不看节点的 `/download`：那个地址不是客户端的下载目标。
    assert!(project_with(&none_registered, NOW, &direct()).is_ok());
}

#[test]
fn n03_direct_address_is_an_https_absolute_url_with_a_path_and_no_query_or_fragment() {
    assert_eq!(
        DownloadPlan::direct(DIRECT),
        Some(DownloadPlan::Direct {
            url: DIRECT.to_owned(),
        })
    );
    for raw in [
        "",
        "direct.example.invalid/ubuntu.iso",
        "/ubuntu.iso",
        "http://direct.example.invalid/ubuntu.iso",
        // 裸 origin 与根路径不构成一次下载：前端 DTO 要求斜杠后至少一个字符，
        // 会整批拒掉这种 `download.url`，所以启动预检就不同意。
        "https://direct.example.invalid",
        "https://direct.example.invalid/",
        "https://direct.example.invalid/ubuntu.iso?size=1",
        "https://direct.example.invalid/ubuntu.iso#fragment",
        "https://127.0.0.1/ubuntu.iso",
        "https://direct.example.invalid.:443/ubuntu.iso",
    ] {
        assert!(DownloadPlan::direct(raw).is_none(), "{raw:?}");
    }
}

/// 直链模式：响应级 `download.url` 就是部署配置的那一个地址，`download.source` 为
/// `direct`；直链与候选端点无关，候选仍按目录顺序出满上限。
#[test]
fn n03_direct_plan_publishes_the_configured_url_and_the_full_candidate_list() {
    let publication = project_with(&catalog_with(5), NOW, &direct()).unwrap();
    let output = serde_json::to_value(&publication).unwrap();
    assert_eq!(output["download"]["url"], DIRECT);
    assert_eq!(output["download"]["source"], "direct");
    assert_eq!(publication.candidates.len(), 5);
}

#[test]
fn n03_request_port_form_and_socket_port_are_independent() {
    let mut snapshot = fixture();
    let node = &mut snapshot.ranked_nodes[0];
    node.endpoints.control = Control::HttpsRequest {
        url: "https://NODE-A.example.invalid:443/hello".into(),
    };
    let old_fingerprint = node.endpoint_facts.as_ref().unwrap().endpoint_fingerprint;
    rebind_endpoint(node);
    assert_ne!(old_fingerprint, node.endpoints.fingerprint());
    // 控制入口用显式 :443，上传在 :51090：两条 request 栏各自精确匹配，
    // 省略端口与显式 :443 不互认；直链是响应级下行，也必须在同一栏登记。
    snapshot.domains.as_mut().unwrap().requestdomain = vec![
        "https://hub.example.invalid".into(),
        "https://direct.example.invalid".into(),
        "https://node-a.example.invalid:443".into(),
    ];
    rejects(&snapshot);
    snapshot
        .domains
        .as_mut()
        .unwrap()
        .requestdomain
        .push("https://node-a.example.invalid:51090".into());
    assert!(project(&snapshot, NOW).is_ok());
    snapshot.domains.as_mut().unwrap().requestdomain[3] = "https://node-a.example.invalid".into();
    rejects(&snapshot);
    snapshot.domains.as_mut().unwrap().requestdomain[3] =
        "https://node-a.example.invalid:51090".into();
    // 直链主机未登记时整条响应不可用：不下发一个客户端取不到的地址。
    let mut no_direct = snapshot.clone();
    no_direct
        .domains
        .as_mut()
        .unwrap()
        .requestdomain
        .retain(|entry| entry != "https://direct.example.invalid");
    rejects(&no_direct);
    let mut swapped = snapshot.clone();
    let domains = swapped.domains.as_mut().unwrap();
    std::mem::swap(&mut domains.requestdomain, &mut domains.wsrequestdomain);
    rejects(&swapped);
    let mut no_wss = snapshot.clone();
    no_wss.domains.as_mut().unwrap().wsrequestdomain.clear();
    rejects(&no_wss);
    let mut no_hub = snapshot.clone();
    no_hub.domains.as_mut().unwrap().requestdomain.remove(0);
    rejects(&no_hub);
    // 上传端点缺栏同样拒绝：候选必须能真正执行上行测量。
    for missing in [":51090", ":443"] {
        let mut missing_column = snapshot.clone();
        missing_column
            .domains
            .as_mut()
            .unwrap()
            .requestdomain
            .retain(|entry| !entry.ends_with(missing));
        rejects(&missing_column);
    }
    snapshot.ranked_nodes[0]
        .endpoint_facts
        .as_mut()
        .unwrap()
        .socket_port = 443;
    rejects(&snapshot);
}

#[test]
fn n03_socket_control_does_not_require_node_in_request_and_query_is_exactly_bound() {
    let mut snapshot = fixture();
    let node = &mut snapshot.ranked_nodes[0];
    node.endpoints.control = Control::Socket;
    node.endpoints.socket_url.push_str("?fixture=one");
    rebind_endpoint(node);
    // 控制入口走 WS，不需要额外 request 栏；上传仍须登记 :51090。
    let output = serde_json::to_value(project(&snapshot, NOW).unwrap()).unwrap();
    assert_eq!(output["candidates"][0]["control"], json!({"kind":"socket"}));
    assert_eq!(
        output["candidates"][0]["socketUrl"],
        "wss://node-a.example.invalid:51090/ws?fixture=one"
    );
    assert_eq!(output["download"]["url"], DIRECT);
    assert_eq!(output["download"]["source"], "direct");
    assert_eq!(
        output["candidates"][0]["uploadUrl"],
        "https://node-a.example.invalid:51090/upload"
    );
    snapshot.ranked_nodes[0]
        .endpoints
        .socket_url
        .push_str("&unapproved=two");
    rejects(&snapshot);
    snapshot.ranked_nodes[0]
        .endpoints
        .socket_url
        .truncate("wss://node-a.example.invalid:51090/ws?fixture=one".len());
    // 缺下载或上传任一端点即不可发布。
    snapshot.ranked_nodes[0].endpoints.upload_url.clear();
    rebind_endpoint(&mut snapshot.ranked_nodes[0]);
    rejects(&snapshot);
}

#[test]
fn n04_min_of_all_deadlines_and_equal_is_expired() {
    type Deadline = fn(&mut Snapshot) -> &mut u64;
    for deadline in [
        (|s: &mut Snapshot| &mut s.catalog_expires_at_ms) as Deadline,
        |s| &mut s.publication_expires_at_ms,
        |s| &mut s.domains.as_mut().unwrap().expires_at_ms,
        |s| {
            &mut s.ranked_nodes[0]
                .endpoint_facts
                .as_mut()
                .unwrap()
                .expires_at_ms
        },
        |s| &mut s.ranked_nodes[0].health.as_mut().unwrap().expires_at_ms,
    ] {
        let mut snapshot = fixture();
        *deadline(&mut snapshot) = NOW + 1;
        let result = project(&snapshot, NOW).unwrap();
        assert_eq!(result.expires_at_ms, NOW + 1);
        assert_eq!(result.candidates[0].expires_at_ms, NOW + 1);
        assert_eq!(project(&snapshot, NOW + 1), Err(Unavailable));
        *deadline(&mut snapshot) = MAX_SAFE_INTEGER + 1;
        rejects(&snapshot);
    }
}

#[test]
fn n04_current_scope_revocation_empty_directory_and_capacity_are_closed() {
    let snapshot = fixture();
    assert_eq!(
        snapshot.project_with("wx0000000000000002", HUB, NOW, &direct(), |_| true),
        Err(Unavailable)
    );
    let changes: [fn(&mut Snapshot); 8] = [
        |s| s.ranked_nodes.clear(),
        |s| s.domains = None,
        |s| s.ranked_nodes[0].endpoint_facts = None,
        |s| s.ranked_nodes[0].health = None,
        |s| s.ranked_nodes[0].capacity = Capacity::Exhausted,
        |s| s.ranked_nodes[0].capacity = Capacity::Unknown,
        |s| s.domains.as_mut().unwrap().app_id = "wx0000000000000002".into(),
        |s| s.ranked_nodes[0].endpoint_facts.as_mut().unwrap().app_id = "wx0000000000000002".into(),
    ];
    for change in changes {
        let mut snapshot = snapshot.clone();
        change(&mut snapshot);
        rejects(&snapshot);
    }
}

#[test]
fn n04_endpoint_budget_is_published_as_stored() {
    // 额度由配置预检保证在契约上界内，读侧原样下发，不再按产品上限二次裁剪。
    let configured = Budget {
        selection_max_ms: 1_200,
        selection_max_requests: 1,
        download_max_ms: 10_000,
        upload_max_ms: 10_000,
        download_max_bytes: 10_000_000_000,
        upload_max_bytes: 1_000_000_000,
        total_max_bytes: 11_000_000_000,
    };
    let mut snapshot = fixture();
    snapshot.ranked_nodes[0]
        .endpoint_facts
        .as_mut()
        .unwrap()
        .payload_limits = configured;
    assert_eq!(
        project(&snapshot, NOW).unwrap().candidates[0].budget,
        configured
    );
    // 总额小于双向已用字节时证据作废：不靠裁剪额度让超发证据变得合法。
    snapshot.ranked_nodes[0]
        .endpoint_facts
        .as_mut()
        .unwrap()
        .payload_limits
        .total_max_bytes = 131_071;
    rejects(&snapshot);
}

#[test]
fn n04_schema_maxima_match_budget_contract() {
    // `maximum` 在 utoipa 里只能写字面量，这里把它们钉在契约常量上，避免两处漂移。
    // 选择预算不随吞吐预算可配，两个上限仍写在 `Budget` 的 schema 属性上。
    let schema = serde_json::to_value(<Budget as utoipa::PartialSchema>::schema()).unwrap();
    let properties = &schema["properties"];
    let maxima = [
        ("selectionMaxMs", 2_000),
        ("selectionMaxRequests", 1),
        ("downloadMaxMs", DIRECTION_MAX_MS),
        ("uploadMaxMs", DIRECTION_MAX_MS),
        ("downloadMaxBytes", DOWNLOAD_MAX_BYTES),
        ("uploadMaxBytes", UPLOAD_MAX_BYTES),
        ("totalMaxBytes", DOWNLOAD_MAX_BYTES + UPLOAD_MAX_BYTES),
    ];
    for (field, expected) in maxima {
        assert_eq!(
            properties[field]["maximum"].as_u64(),
            Some(expected),
            "{field}"
        );
    }
}

#[test]
fn n02_schema_candidate_count_bound_matches_the_catalog_bound() {
    // `max_items` 同样只能写字面量，写在这里的 6 必须等于 `MAX_PUBLISHED_CANDIDATES`。
    let schema =
        serde_json::to_value(<CandidatePublication as utoipa::PartialSchema>::schema()).unwrap();
    let candidates = &schema["properties"]["candidates"];
    assert_eq!(
        candidates["maxItems"].as_u64(),
        Some(MAX_PUBLISHED_CANDIDATES as u64)
    );
    assert_eq!(candidates["minItems"].as_u64(), Some(1));
}

#[test]
fn n05_same_round_requires_both_effective_ends_and_stays_within_budget() {
    let changes: [fn(&mut Completion); 10] = [
        |c| c.download_end = None,
        |c| c.upload_end_receipt = None,
        |c| c.download_end.as_mut().unwrap().effective_bytes = 0,
        |c| c.upload_end_receipt.as_mut().unwrap().server_received_bytes = 0,
        |c| c.upload_end_receipt.as_mut().unwrap().ack_round = "other-round".into(),
        |c| c.download_end.as_mut().unwrap().round = "other-round".into(),
        |c| c.round = "other-round".into(),
        |c| c.download_end.as_mut().unwrap().elapsed_ms = 0,
        |c| c.upload_end_receipt.as_mut().unwrap().elapsed_ms = 10_001,
        |c| c.consumed_payload.upload_bytes = UPLOAD_MAX_BYTES + 1,
    ];
    for change in changes {
        let mut snapshot = fixture();
        let HealthEvidence::Healthy { completion } =
            &mut snapshot.ranked_nodes[0].health.as_mut().unwrap().evidence
        else {
            panic!("夹具证据应为 healthy")
        };
        change(completion);
        rejects(&snapshot);
    }
    // 证据声明晚于当前时刻（本地时钟回拨）同样不可用。
    let mut snapshot = fixture();
    snapshot.ranked_nodes[0]
        .health
        .as_mut()
        .unwrap()
        .completed_at_ms = NOW + 1;
    rejects(&snapshot);
    // 截止正好等于当前时刻即视为过期；轮次换成新一轮则双向证据不再对应当前轮。
    let mut snapshot = fixture();
    let node = &mut snapshot.ranked_nodes[0];
    let health = node.health.as_mut().unwrap();
    let binding = health.binding.clone();
    let budget = node.endpoint_facts.as_ref().unwrap().payload_limits;
    assert!(!health.valid_for(&binding, budget, NOW, NOW));
    assert!(health.valid_for(&binding, budget, NOW, NOW + 1));
    health.current_round = "new-round".into();
    assert!(!health.valid_for(&binding, budget, NOW, NOW + 1));
    rejects(&snapshot);
}

#[test]
fn n05_endpoint_identity_changes_need_new_evidence() {
    // 只有测量目标真的变了（端点代次、端点地址、适配器、应用）才作废旧测量：
    // 这些字段一变，上一轮测的就不是现在要下发的那个端点。
    let changes: [fn(&mut Snapshot); 3] = [
        |s| {
            s.ranked_nodes[0]
                .endpoint_facts
                .as_mut()
                .unwrap()
                .endpoint_revision = "fixture-endpoint-2".into()
        },
        |s| s.ranked_nodes[0].health.as_mut().unwrap().binding.app_id = "other-app".into(),
        |s| {
            let node = &mut s.ranked_nodes[0];
            node.endpoints.socket_url.push_str("-changed");
            node.endpoint_facts.as_mut().unwrap().endpoint_fingerprint =
                node.endpoints.fingerprint();
        },
    ];
    for change in changes {
        let mut snapshot = fixture();
        change(&mut snapshot);
        rejects(&snapshot);
    }
}

#[test]
fn n05_generation_change_keeps_measured_node_available() {
    // 目录或双栏换了内容时修订号会变，但本节点端点没变：上一轮的测量仍然描述
    // 现在要下发的端点，候选不得因此空窗。实测真机正是死在这一点上——
    // `catalog` 换版把全部健康证据一起作废，健康测量要到下一个错峰相位才重写。
    let changes: [fn(&mut Snapshot); 3] = [
        |s| s.snapshot_version = "fixture-release-2".into(),
        |s| s.catalog_revision = "fixture-catalog-2".into(),
        |s| s.domains.as_mut().unwrap().revision = "fixture-domains-2".into(),
    ];
    for change in changes {
        let mut snapshot = fixture();
        change(&mut snapshot);
        let publication = project(&snapshot, NOW).expect("端点没变的证据不得因换版失效");
        assert_eq!(publication.candidates.len(), 1);
    }
}

#[test]
fn n06_healthy_node_publishes_without_any_permit_or_approval_record() {
    // 用户已取消运营许可与批准书：发布前提只剩目录在册、双栏对账、当前健康、
    // 额度和截止。端点事实里没有可填的许可字段，快照也没有可给的批准输入。
    let publication = project(&fixture(), NOW).unwrap();
    assert_eq!(publication.candidates.len(), 1);
    let output = serde_json::to_value(&publication).unwrap();
    let candidate = output["candidates"][0].as_object().unwrap();
    let mut keys = candidate.keys().map(String::as_str).collect::<Vec<_>>();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "adapterId",
            "budget",
            "city",
            "control",
            "expiresAtMs",
            "id",
            "label",
            "operator",
            "province",
            "socketUrl",
            "uploadUrl",
        ]
    );
    for forbidden in [
        "permit",
        "permitRevision",
        "approval",
        "approvalRevision",
        "revoked",
    ] {
        assert!(!candidate.contains_key(forbidden), "{forbidden}");
        assert!(
            !output.as_object().unwrap().contains_key(forbidden),
            "{forbidden}"
        );
    }
    // 缺端点技术事实仍不可发布：拒绝依据是当前目录事实，而不是缺少许可记录。
    let mut snapshot = fixture();
    snapshot.ranked_nodes[0].endpoint_facts = None;
    rejects(&snapshot);
    // 健康失效即摘除，不需要任何撤销批准或签核动作。
    let mut snapshot = fixture();
    snapshot.ranked_nodes[0]
        .health
        .as_mut()
        .unwrap()
        .expires_at_ms = NOW;
    rejects(&snapshot);
}

/// 把节点放到指定省市，并把健康证据改成指定档位。
fn place(node: &mut Node, province: &str, city: &str, tier: HealthTier) {
    node.province = Some(province.into());
    node.city = Some(city.into());
    let health = node.health.as_mut().unwrap();
    match tier {
        HealthTier::Healthy => {}
        HealthTier::Degraded => {
            health.evidence = HealthEvidence::Degraded;
            health.failure_streak = 1;
        }
        HealthTier::Dead => {
            health.evidence = HealthEvidence::Dead;
            health.failure_streak = 3;
        }
    }
}

fn candidate_ids(publication: &CandidatePublication) -> Vec<&str> {
    publication
        .candidates
        .iter()
        .map(|candidate| candidate.id.as_str())
        .collect()
}

#[test]
fn n07_candidates_are_ordered_by_region_and_the_order_is_reproducible() {
    // 用户提示查出来是广东深圳：同城节点在前，同省次之，外省最后；同分按 ID 字典序。
    let mut snapshot = catalog_with(4);
    snapshot.region = Some(RegionHint {
        province: Some("广东省".into()),
        city: Some("深圳市".into()),
        operator: None,
    });
    place(
        &mut snapshot.ranked_nodes[0],
        "新疆",
        "乌鲁木齐",
        HealthTier::Healthy,
    );
    place(
        &mut snapshot.ranked_nodes[1],
        "广东",
        "广州市",
        HealthTier::Healthy,
    );
    place(
        &mut snapshot.ranked_nodes[2],
        "广东省",
        "深圳",
        HealthTier::Healthy,
    );
    place(
        &mut snapshot.ranked_nodes[3],
        "新疆",
        "乌鲁木齐",
        HealthTier::Healthy,
    );
    let publication = project_with(&snapshot, NOW, &direct()).unwrap();
    assert_eq!(
        candidate_ids(&publication),
        [
            "fixture-site-03",
            "fixture-site-02",
            "fixture-site-01",
            "fixture-site-04"
        ]
    );
    // 同一输入重复投影得到同一顺序：排序稳定，不依赖目录顺序或哈希序。
    for _ in 0..4 {
        assert_eq!(
            candidate_ids(&project_with(&snapshot, NOW, &direct()).unwrap()),
            candidate_ids(&publication)
        );
    }
    // 没有地域提示时只剩健康档位与新鲜度，同分按 ID 字典序：顺序依旧可复现。
    let mut blind = snapshot.clone();
    blind.region = None;
    assert_eq!(
        candidate_ids(&project_with(&blind, NOW, &direct()).unwrap()),
        [
            "fixture-site-01",
            "fixture-site-02",
            "fixture-site-03",
            "fixture-site-04"
        ]
    );
}

#[test]
fn n07_degraded_candidates_stay_published_and_dead_ones_never_do() {
    // 降档节点（TLS 通、业务段没通）仍要下发：Hub 单一出口测不到不等于用户用不了。
    // 退场节点连证据都只留标记，任何输入下都不能成为候选。
    let mut snapshot = catalog_with(3);
    place(
        &mut snapshot.ranked_nodes[0],
        "广东",
        "深圳",
        HealthTier::Degraded,
    );
    place(
        &mut snapshot.ranked_nodes[1],
        "广东",
        "深圳",
        HealthTier::Dead,
    );
    place(
        &mut snapshot.ranked_nodes[2],
        "广东",
        "深圳",
        HealthTier::Healthy,
    );
    let publication = project_with(&snapshot, NOW, &DownloadPlan::Node).unwrap();
    // 健康档位优先：healthy 在降档之前，退场节点完全不在候选里。
    assert_eq!(
        candidate_ids(&publication),
        ["fixture-site-03", "fixture-site-01"]
    );
    let output = serde_json::to_value(&publication).unwrap();
    // 降档候选同样带自己的下载地址：客户端能对它有完整的一条测量路径。
    assert_eq!(
        output["candidates"][1]["downloadUrl"],
        "https://node-01.example.invalid:51090/download"
    );
}
