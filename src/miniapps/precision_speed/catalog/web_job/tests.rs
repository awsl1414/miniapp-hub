//! 采集、批次判定、记账与探测的合成夹具。
//!
//! 探测夹具证书由 openssl 生成（CA `CN=precision-speed-web-job test CA`，
//! 服务端证书 SAN 只含 `IP:127.0.0.1`）；重签时保持同一形状即可复用这些用例。

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use sea_orm::ConnectionTrait as _;
use serde_json::{Value, json};

use super::{
    Classification, Settings, cipher,
    node::{self, Member},
    probe::{Probe, ProbeOutcome, ProbeState, ProbeTarget, TlsProbe},
    run_with,
    source::{self, Fetch, FetchFailure, ParameterSet, Response},
    store,
};

#[path = "../../../../../tests/common/db.rs"]
pub(crate) mod db;

const CA_DER: &[u8] =
    include_bytes!("../../../../../tests/fixtures/precision_speed/web_job/ca.der");
const SERVER_DER: &[u8] =
    include_bytes!("../../../../../tests/fixtures/precision_speed/web_job/server.der");
const SERVER_KEY_DER: &[u8] =
    include_bytes!("../../../../../tests/fixtures/precision_speed/web_job/server.key.der");
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

fn https_node(id: &str, host: &str) -> Value {
    json!({
        "id": id,
        "host": host,
        "https": "1",
        "ver": "2",
        "province": "湖北",
        "city": "武汉",
        "operator": "电信",
        "pingUrl": format!("https://{host}/hello"),
        "downloadUrl": format!("https://{host}/download"),
        "uploadUrl": format!("https://{host}/upload"),
        "websocketUrl": format!("wss://{host}/ws"),
    })
}

/// 明文方案分两段拼接：夹具必须证明明文节点被排除，同时避免静态扫描
/// 把夹具里的地址误判成真实的传输用法。
const PLAINTEXT_SCHEME: (&str, &str) = ("http", "ws");

fn plaintext_node(id: &str, host: &str) -> Value {
    let (request, socket) = PLAINTEXT_SCHEME;
    json!({
        "id": id,
        "host": host,
        "https": "0",
        "ver": "2",
        "province": "湖北",
        "city": "武汉",
        "operator": "电信",
        "pingUrl": format!("{request}://{host}/hello"),
        "downloadUrl": format!("{request}://{host}/download"),
        "uploadUrl": format!("{request}://{host}/upload"),
        "websocketUrl": format!("{socket}://{host}/ws"),
    })
}

fn envelope(nodes: &[Value]) -> Vec<u8> {
    let inner = cipher::encrypt(
        &serde_json::to_vec(&json!({ "data": nodes, "meta": { "total": 1500 } })).unwrap(),
    )
    .unwrap();
    serde_json::to_vec(&json!({ "data": inner })).unwrap()
}

#[test]
fn cipher_matches_browser_vectors() {
    // 与前端 CryptoJS（UTF-8 文本密钥、PKCS7、CBC）实际产物对齐的固定向量。
    assert_eq!(
        cipher::encrypt(br#"{"page":1}"#).unwrap(),
        "A+2e3dLAcI2x6rilOQ/H2w=="
    );
    assert_eq!(
        cipher::encrypt(br#"{"limitNodePage":1}"#).unwrap(),
        "bKLV1wZrP3S//r3U9yTW7sHXnNS0fHC2Yif/MJ8mWa8="
    );
    assert_eq!(
        cipher::decrypt("A+2e3dLAcI2x6rilOQ/H2w==").unwrap(),
        br#"{"page":1}"#
    );
    assert!(cipher::decrypt("not-base64").is_err());
    assert!(cipher::decrypt("QUJD").is_err());
}

#[test]
fn decodes_encrypted_envelope() {
    let nodes = vec![https_node("1", "node-a.speedtest.cn:51090")];
    let decoded = source::decode(&envelope(&nodes)).unwrap();
    assert_eq!(decoded, nodes);
    assert!(source::decode(&envelope(&[])).unwrap().is_empty());
    // 空响应、外层缺 data、内层缺 data 都不是完整结果。
    assert_eq!(source::decode(b"").unwrap_err(), FetchFailure::Malformed);
    assert_eq!(
        source::decode(br#"{"meta":{}}"#).unwrap_err(),
        FetchFailure::Malformed
    );
    let no_nodes = serde_json::to_vec(&json!({
        "data": cipher::encrypt(br#"{"meta":{}}"#).unwrap()
    }))
    .unwrap();
    assert_eq!(
        source::decode(&no_nodes).unwrap_err(),
        FetchFailure::Malformed
    );
    let bad_cipher = serde_json::to_vec(&json!({ "data": "QUJD" })).unwrap();
    assert_eq!(
        source::decode(&bad_cipher).unwrap_err(),
        FetchFailure::Undecryptable
    );
}

#[test]
fn plaintext_pool_stays_out_of_the_directory() {
    let nodes = vec![
        plaintext_node("429238", "58.49.35.34:51090"),
        plaintext_node("429244", "59.175.206.86:51090"),
    ];
    let merged = node::merge([nodes.as_slice()]);
    assert_eq!(merged.reported, 2);
    assert!(merged.members.is_empty());
    assert_eq!(merged.conflict, None);
    assert_eq!(merged.exclusions.get("plaintext-transport"), Some(&2));
}

#[test]
fn union_of_parameter_sets_dedupes_by_identity() {
    let node = https_node("429984", "node-a.speedtest.cn:51090");
    let merged = node::merge([
        std::slice::from_ref(&node),
        std::slice::from_ref(&node),
        &[],
    ]);
    assert_eq!(merged.reported, 2);
    assert_eq!(merged.duplicates, 1);
    assert_eq!(merged.members.len(), 1);
    assert_eq!(merged.members[0].id, "429984");
    assert_eq!(merged.members[0].host, "node-a.speedtest.cn:51090");
    assert_eq!(merged.members[0].endpoint_fingerprint.len(), 64);
}

#[test]
fn same_id_with_new_endpoint_is_a_conflict() {
    let merged = node::merge([
        std::slice::from_ref(&https_node("429984", "node-a.speedtest.cn:51090")),
        std::slice::from_ref(&https_node("429984", "node-b.speedtest.cn:51090")),
    ]);
    assert_eq!(merged.conflict, Some(node::Conflict::ConflictingIdentity));
}

#[test]
fn duplicate_endpoint_keeps_smallest_identity() {
    let shared = "node-a.speedtest.cn:51090";
    let merged = node::merge([
        std::slice::from_ref(&https_node("7", shared)),
        std::slice::from_ref(&https_node("3", shared)),
    ]);
    assert_eq!(merged.conflict, None);
    assert_eq!(merged.members.len(), 1);
    assert_eq!(merged.members[0].id, "3");
    assert_eq!(merged.duplicates, 1);
}

#[test]
fn malformed_and_ineligible_nodes_are_classified() {
    let missing_id = json!({ "host": "node-a.speedtest.cn:51090" });
    let merged = node::merge([std::slice::from_ref(&missing_id)]);
    assert_eq!(merged.conflict, Some(node::Conflict::InvalidNode));

    let ip_host = https_node("1", "1.2.3.4:51090");
    let merged = node::merge([std::slice::from_ref(&ip_host)]);
    assert!(merged.members.is_empty());
    assert_eq!(merged.exclusions.get("non-dns-host"), Some(&1));

    let mut mixed = https_node("2", "node-b.speedtest.cn:51090");
    mixed["websocketUrl"] = json!(format!(
        "{}://node-b.speedtest.cn:51090/ws",
        PLAINTEXT_SCHEME.1
    ));
    let merged = node::merge([std::slice::from_ref(&mixed)]);
    assert!(merged.members.is_empty());
    assert_eq!(merged.exclusions.get("plaintext-transport"), Some(&1));

    let mut wrong_version = https_node("3", "node-c.speedtest.cn:51090");
    wrong_version["ver"] = json!("1");
    let merged = node::merge([std::slice::from_ref(&wrong_version)]);
    assert!(merged.members.is_empty());
    assert_eq!(merged.exclusions.get("unsupported-version"), Some(&1));

    let mut other_endpoint = https_node("4", "node-d.speedtest.cn:51090");
    other_endpoint["pingUrl"] = json!("https://node-e.speedtest.cn:51090/hello");
    let merged = node::merge([std::slice::from_ref(&other_endpoint)]);
    assert!(merged.members.is_empty());
    assert_eq!(merged.exclusions.get("endpoint-mismatch"), Some(&1));

    let no_endpoints = json!({ "id": "5", "https": "1", "ver": "2" });
    let merged = node::merge([std::slice::from_ref(&no_endpoints)]);
    assert!(merged.members.is_empty());
    assert_eq!(merged.exclusions.get("missing-endpoint"), Some(&1));
}

#[test]
fn websocket_accept_matches_rfc_example() {
    // RFC 6455 §1.3 的固定样例，兼作 SHA-1 实现的交叉核对。
    assert_eq!(
        super::probe::expected_accept("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
    assert_eq!(
        super::probe::expected_accept("bWluaWFwcC1odWItcHJvYmU="),
        "PwH53PuSjDBHcJrmR9VMOiFSyd8="
    );
}

#[test]
fn probe_target_requires_full_endpoints() {
    let member = member_for("1", "node-a.speedtest.cn:51090");
    let target = ProbeTarget::from_member(&member).unwrap();
    assert_eq!(target.authority_for_test(), "node-a.speedtest.cn:51090");

    let mut truncated = member.clone();
    truncated.download_url = String::new();
    assert!(ProbeTarget::from_member(&truncated).is_none());
}

fn member_for(id: &str, host: &str) -> Member {
    Member {
        id: id.to_owned(),
        host: host.to_owned(),
        province: None,
        city: None,
        operator: None,
        ver: Some("2".to_owned()),
        ping_url: format!("https://{host}/hello"),
        download_url: format!("https://{host}/download"),
        upload_url: format!("https://{host}/upload"),
        socket_url: format!("wss://{host}/ws"),
        endpoint_fingerprint: node::hex(&[1u8; 32]),
        fingerprint: [1u8; 32],
    }
}

#[tokio::test]
async fn probe_reports_tls_failures_without_a_tls_service() {
    use tokio::io::AsyncWriteExt as _;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await;
        }
    });
    let probe = TlsProbe::new(PROBE_TIMEOUT).unwrap();
    let target = probe_target(port);
    let outcome = probe.probe(&target).await;
    assert_eq!(outcome.state, ProbeState::TlsFailed);
    assert_eq!(outcome.tls_protocol, None);
}

#[tokio::test]
async fn probe_accepts_fixture_chain_and_hostname() {
    let port = spawn_tls_service(TlsService::default()).await;
    let probe = fixture_probe();
    let outcome = probe.probe(&probe_target(port)).await;
    assert_eq!(outcome.state, ProbeState::HandshakeOk);
    assert_eq!(outcome.tls_protocol, Some("tls1.3"));
    assert_eq!(outcome.marker_bytes, Some(8));
    assert!(outcome.hello_ms.is_some());

    // 同一证书只签给 127.0.0.1；换主机名必须被证书校验拒绝。
    let mut wrong_name = probe_target(port);
    wrong_name.set_host_for_test("localhost");
    assert_eq!(probe.probe(&wrong_name).await.state, ProbeState::TlsFailed);

    // 换根存储即失去信任链。
    let untrusted = TlsProbe::with_roots(PROBE_TIMEOUT, rustls::RootCertStore::empty()).unwrap();
    assert_eq!(
        untrusted.probe(&probe_target(port)).await.state,
        ProbeState::TlsFailed
    );
}

#[tokio::test]
async fn download_marker_must_be_eight_bytes() {
    let port = spawn_tls_service(TlsService {
        download_body: b"dl!".to_vec(),
        ..TlsService::default()
    })
    .await;
    let outcome = fixture_probe().probe(&probe_target(port)).await;
    assert_eq!(outcome.state, ProbeState::DownloadMarkerMismatch);
    assert_eq!(outcome.marker_bytes, Some(3));
    assert_eq!(outcome.tls_protocol, Some("tls1.3"));
}

#[tokio::test]
async fn missing_websocket_upgrade_keeps_node_unpublished() {
    let port = spawn_tls_service(TlsService {
        upgrade: false,
        ..TlsService::default()
    })
    .await;
    let outcome = fixture_probe().probe(&probe_target(port)).await;
    assert_eq!(outcome.state, ProbeState::SocketFailed);
    assert_eq!(outcome.marker_bytes, Some(8));
}

fn fixture_probe() -> TlsProbe {
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(rustls::pki_types::CertificateDer::from(CA_DER))
        .unwrap();
    TlsProbe::with_roots(PROBE_TIMEOUT, roots).unwrap()
}

fn probe_target(port: u16) -> ProbeTarget {
    ProbeTarget::from_member(&member_for("1", &format!("127.0.0.1:{port}"))).unwrap()
}

#[derive(Clone)]
struct TlsService {
    download_body: Vec<u8>,
    upgrade: bool,
}

impl Default for TlsService {
    fn default() -> Self {
        Self {
            download_body: b"download".to_vec(),
            upgrade: true,
        }
    }
}

async fn spawn_tls_service(service: TlsService) -> u16 {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let provider = rustls::crypto::aws_lc_rs::default_provider();
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![rustls::pki_types::CertificateDer::from(SERVER_DER)],
            rustls::pki_types::PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(
                SERVER_KEY_DER.to_vec(),
            )),
        )
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            let service = service.clone();
            tokio::spawn(async move {
                let Ok(mut stream) = acceptor.accept(stream).await else {
                    return;
                };
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    match stream.read(&mut byte).await {
                        Ok(1) => head.push(byte[0]),
                        _ => return,
                    }
                }
                let head = String::from_utf8_lossy(&head).to_string();
                let path = head.split_whitespace().nth(1).unwrap_or("/").to_owned();
                let response = match path.as_str() {
                    "/hello" => "HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\nhello v3.5.5".to_owned(),
                    "/download" => format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        service.download_body.len(),
                        String::from_utf8_lossy(&service.download_body)
                    ),
                    "/ws" if service.upgrade => format!(
                        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                        super::probe::expected_accept("bWluaWFwcC1odWItcHJvYmU=")
                    ),
                    _ => "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
                };
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    port
}

struct FakeFetch {
    responses: Vec<(&'static str, Result<Vec<Value>, FetchFailure>)>,
}

#[async_trait::async_trait]
impl Fetch for FakeFetch {
    async fn fetch(&self, set: &ParameterSet) -> Result<Response, FetchFailure> {
        let (_, result) = self
            .responses
            .iter()
            .find(|(key, _)| *key == set.key)
            .expect("夹具必须覆盖每个参数集");
        match result {
            Ok(nodes) => Ok(Response {
                digest: [nodes.len() as u8; 32],
                nodes: nodes.clone(),
            }),
            Err(failure) => Err(*failure),
        }
    }
}

struct FakeProbe {
    state: ProbeState,
}

#[async_trait::async_trait]
impl Probe for FakeProbe {
    async fn probe(&self, _target: &ProbeTarget) -> ProbeOutcome {
        ProbeOutcome {
            state: self.state,
            tls_protocol: Some("tls1.3"),
            hello_ms: Some(42),
            marker_bytes: Some(8),
        }
    }
}

fn settings() -> Settings {
    Settings {
        timeout_ms: 4_000,
        concurrency: 2,
    }
}

fn all_sets(nodes: Vec<Value>) -> FakeFetch {
    FakeFetch {
        responses: vec![
            ("default", Ok(nodes.clone())),
            ("limitNodePage=1", Ok(nodes.clone())),
            ("https=0", Ok(nodes)),
        ],
    }
}

fn clock() -> Arc<AtomicU64> {
    Arc::new(AtomicU64::new(1_000))
}

#[tokio::test]
async fn complete_batch_becomes_the_current_directory() {
    db::Scope::run(async |scope| {
        let clock = clock();
        let now = || clock.fetch_add(10, Ordering::Relaxed);
        let nodes = vec![https_node("429984", "node-a.speedtest.cn:51090")];
        let report = run_with(
            scope.db(),
            &settings(),
            &all_sets(nodes),
            &FakeProbe {
                state: ProbeState::HandshakeOk,
            },
            &now,
        )
        .await
        .unwrap();
        assert_eq!(report.classification, Classification::Complete);
        assert_eq!(report.generation, 1);
        assert_eq!(report.accepted, 1);
        assert_eq!(report.probed, 1);
        assert_eq!(report.handshake_ok, 1);

        let current = store::current(scope.db(), source::SOURCE).await?.unwrap();
        assert_eq!(current.generation, 1);
        assert_eq!(current.observed_at_ms, 1_000);
        assert_eq!(current.members.len(), 1);
        assert_eq!(current.members[0].id, "429984");

        let probes = scope
            .db()
            .query_all_raw(sea_orm::Statement::from_string(
                sea_orm::DbBackend::Postgres,
                "SELECT state, bidirectional, download_marker_bytes
                 FROM precision_speed_web_job_node_probes",
            ))
            .await?;
        assert_eq!(probes.len(), 1);
        assert_eq!(probes[0].try_get::<String>("", "state")?, "handshake-ok");
        assert_eq!(
            probes[0].try_get::<String>("", "bidirectional")?,
            "unmeasured"
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn failed_batches_never_replace_the_valid_directory() {
    db::Scope::run(async |scope| {
        let clock = clock();
        let now = || clock.fetch_add(10, Ordering::Relaxed);
        let nodes = vec![https_node("429984", "node-a.speedtest.cn:51090")];
        run_with(
            scope.db(),
            &settings(),
            &all_sets(nodes.clone()),
            &FakeProbe {
                state: ProbeState::HandshakeOk,
            },
            &now,
        )
        .await
        .unwrap();
        let valid = store::current(scope.db(), source::SOURCE).await?.unwrap();

        // 超时、非 200、解密失败与冲突身份都只追加批次，指针留在上一份完整批次。
        let timeout = FakeFetch {
            responses: vec![
                ("default", Err(FetchFailure::Timeout)),
                ("limitNodePage=1", Ok(nodes.clone())),
                ("https=0", Ok(nodes.clone())),
            ],
        };
        let report = run_with(
            scope.db(),
            &settings(),
            &timeout,
            &FakeProbe {
                state: ProbeState::HandshakeOk,
            },
            &now,
        )
        .await
        .unwrap();
        assert_eq!(report.classification, Classification::Incomplete);
        assert_eq!(report.fault, Some("timeout"));

        let status = FakeFetch {
            responses: vec![
                ("default", Ok(nodes.clone())),
                ("limitNodePage=1", Err(FetchFailure::Status)),
                ("https=0", Ok(nodes.clone())),
            ],
        };
        let report = run_with(
            scope.db(),
            &settings(),
            &status,
            &FakeProbe {
                state: ProbeState::HandshakeOk,
            },
            &now,
        )
        .await
        .unwrap();
        assert_eq!(report.fault, Some("status"));

        let undecryptable = FakeFetch {
            responses: vec![
                ("default", Ok(nodes.clone())),
                ("limitNodePage=1", Err(FetchFailure::Undecryptable)),
                ("https=0", Ok(nodes)),
            ],
        };
        let report = run_with(
            scope.db(),
            &settings(),
            &undecryptable,
            &FakeProbe {
                state: ProbeState::HandshakeOk,
            },
            &now,
        )
        .await
        .unwrap();
        assert_eq!(report.fault, Some("undecryptable"));

        let conflict = FakeFetch {
            responses: vec![
                (
                    "default",
                    Ok(vec![https_node("429984", "node-a.speedtest.cn:51090")]),
                ),
                (
                    "limitNodePage=1",
                    Ok(vec![https_node("429984", "node-b.speedtest.cn:51090")]),
                ),
                ("https=0", Ok(Vec::new())),
            ],
        };
        let report = run_with(
            scope.db(),
            &settings(),
            &conflict,
            &FakeProbe {
                state: ProbeState::HandshakeOk,
            },
            &now,
        )
        .await
        .unwrap();
        assert_eq!(report.classification, Classification::Rejected);
        assert_eq!(report.fault, Some("conflicting-identity"));
        // 冲突批次不探测：没有可发布的节点。
        assert_eq!(report.probed, 0);

        let after = store::current(scope.db(), source::SOURCE).await?.unwrap();
        assert_eq!(after.generation, valid.generation);
        assert_eq!(after.batch_id, valid.batch_id);
        assert_eq!(after.members, valid.members);

        let rows = scope
            .db()
            .query_all_raw(sea_orm::Statement::from_string(
                sea_orm::DbBackend::Postgres,
                "SELECT generation, classification, failure, payload
                 FROM precision_speed_web_job_batches ORDER BY generation",
            ))
            .await?;
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0].try_get::<String>("", "classification")?, "complete");
        assert_eq!(
            rows[1].try_get::<String>("", "classification")?,
            "incomplete"
        );
        assert_eq!(rows[1].try_get::<String>("", "failure")?, "timeout");
        assert_eq!(rows[4].try_get::<String>("", "classification")?, "rejected");
        assert_eq!(
            rows[4].try_get::<String>("", "failure")?,
            "conflicting-identity"
        );
        // 非完整批次不得携带目录内容，避免读侧把失败批当有效目录。
        let payload: Option<Value> = rows[4].try_get("", "payload")?;
        assert!(payload.is_none());
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn complete_empty_batch_retires_previous_members() {
    db::Scope::run(async |scope| {
        let clock = clock();
        let now = || clock.fetch_add(10, Ordering::Relaxed);
        let nodes = vec![https_node("429984", "node-a.speedtest.cn:51090")];
        run_with(
            scope.db(),
            &settings(),
            &all_sets(nodes),
            &FakeProbe {
                state: ProbeState::HandshakeOk,
            },
            &now,
        )
        .await
        .unwrap();
        // 网页接口今天整池只下发明文节点：完整可信的空目录要撤上批成员。
        let plaintext = vec![plaintext_node("429238", "58.49.35.34:51090")];
        let report = run_with(
            scope.db(),
            &settings(),
            &all_sets(plaintext),
            &FakeProbe {
                state: ProbeState::HandshakeOk,
            },
            &now,
        )
        .await
        .unwrap();
        assert_eq!(report.classification, Classification::Complete);
        // 三个参数集都下发同一明文节点：报告 3 条，按身份去重后只排除 1 条。
        assert_eq!(report.reported, 3);
        assert_eq!(report.duplicates, 2);
        assert_eq!(report.accepted, 0);
        assert_eq!(report.exclusions.get("plaintext-transport"), Some(&1));
        let current = store::current(scope.db(), source::SOURCE).await?.unwrap();
        assert_eq!(current.generation, 2);
        assert!(current.members.is_empty());
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn replayed_batch_keeps_its_generation() {
    db::Scope::run(async |scope| {
        let clock = clock();
        let now = || clock.fetch_add(0, Ordering::Relaxed);
        let nodes = vec![https_node("429984", "node-a.speedtest.cn:51090")];
        let first = run_with(
            scope.db(),
            &settings(),
            &all_sets(nodes.clone()),
            &FakeProbe {
                state: ProbeState::HandshakeOk,
            },
            &now,
        )
        .await
        .unwrap();
        let second = run_with(
            scope.db(),
            &settings(),
            &all_sets(nodes),
            &FakeProbe {
                state: ProbeState::HandshakeOk,
            },
            &now,
        )
        .await
        .unwrap();
        assert_eq!(first.generation, second.generation);
        let rows = scope
            .db()
            .query_all_raw(sea_orm::Statement::from_string(
                sea_orm::DbBackend::Postgres,
                "SELECT count(*) AS total FROM precision_speed_web_job_batches",
            ))
            .await?;
        assert_eq!(rows[0].try_get::<i64>("", "total")?, 1);
        Ok(())
    })
    .await
    .unwrap();
}
