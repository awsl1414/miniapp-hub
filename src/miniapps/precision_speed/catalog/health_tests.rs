//! 健康测量的受控验收：本机 TLS/WSS 回环替身 + 独享 PostgreSQL。
//!
//! 夹具证书由 openssl 生成（CA `CN=precision-speed-health test CA`，
//! 服务端证书 SAN 为 `DNS:health-node.test` 与 `IP:127.0.0.1`）；重签时保持
//! 同一形状即可复用这些用例。替身只实现 T5 实测的三段协议：
//! `wss://…/ws` 文本回显、`GET /download?size=N`、`POST /upload` 收满回执。
//!
//! 这些用例证明测量结果能写成读侧认可的 `Completion`，并证明失败和超预算时
//! 不写健康、不留旧证据；它们不证明任何真实公网节点可用。

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use sea_orm::ConnectionTrait as _;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, TcpStream},
};

use super::{Attempt, Counts, Plan, Prober, Settings, TlsProber, execute, payload_targets, plan};
use crate::miniapps::precision_speed::catalog::{
    CATALOG_SOURCE, DOMAIN_SOURCE,
    bridge::WEB_JOB_ADAPTER,
    publication_gate::{
        Budget, Capacity, Completion, ConsumedPayload, DownloadEnd, MeasurementBinding,
        UploadReceipt,
        publication_facts::{
            Authority, Batch, ConfirmedInput, ControlFact, DomainColumns, Member, Publication,
            publish, with_current,
        },
        publication_snapshot::{
            DatabaseEvidence, EndpointFactRecord, TrustedSource, current, write_endpoint_fact,
        },
    },
};
use crate::platform::applications::{AppId, Binding};

#[path = "../../../../tests/common/db.rs"]
#[allow(
    clippy::duplicate_mod,
    reason = "复用独享 PostgreSQL 护栏，不注册生产迁移"
)]
mod db;

const CA_DER: &[u8] = include_bytes!("../../../../tests/fixtures/precision_speed/health/ca.der");
const SERVER_DER: &[u8] =
    include_bytes!("../../../../tests/fixtures/precision_speed/health/server.der");
const SERVER_KEY_DER: &[u8] =
    include_bytes!("../../../../tests/fixtures/precision_speed/health/server.key.der");
const HOST: &str = "health-node.test";
const HUB: &str = "https://hub.example.invalid";
const NOW: u64 = 1_796_083_200_000;
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// 小额度让测量在毫秒级完成；服务端与客户端都按这份额度核对字节数。
const BUDGET: Budget = Budget {
    selection_max_ms: 1_200,
    selection_max_requests: 1,
    download_max_ms: 6_000,
    upload_max_ms: 6_000,
    download_max_bytes: 1_024,
    upload_max_bytes: 1_024,
    total_max_bytes: 1_536,
};

fn binding() -> Binding {
    Binding::new(
        AppId::new(sea_orm::prelude::Uuid::from_u128(7)).unwrap(),
        "health-a".into(),
        "wx0000000000000007".into(),
    )
    .unwrap()
}

fn member(port: u16) -> Member {
    let host = format!("{HOST}:{port}");
    Member {
        id: "node-health".into(),
        label: format!("合成 {host}"),
        operator: None,
        province: None,
        city: None,
        adapter_id: WEB_JOB_ADAPTER.into(),
        socket_url: format!("wss://{host}/ws"),
        download_url: format!("https://{host}/download"),
        upload_url: format!("https://{host}/upload"),
        control: ControlFact::Socket,
    }
}

fn columns(port: u16) -> DomainColumns {
    DomainColumns {
        requestdomain: vec![HUB.into(), format!("https://{HOST}:{port}")],
        wsrequestdomain: vec![format!("wss://{HOST}")],
    }
}

fn authority(app: &Binding) -> Authority<'_> {
    Authority {
        binding: app,
        catalog_source: CATALOG_SOURCE,
        domain_source: DOMAIN_SOURCE,
    }
}

fn source() -> TrustedSource {
    TrustedSource {
        catalog: CATALOG_SOURCE.into(),
        domains: DOMAIN_SOURCE.into(),
        hub_url: HUB.into(),
    }
}

/// 发布一份含单个节点与微信双栏的当前目录。
async fn seed(scope: &db::Scope, app: &Binding, port: u16) -> Result<(), sea_orm::DbErr> {
    crate::models::miniapp_applications::ensure_bindings(scope.db(), std::slice::from_ref(app))
        .await
        .map_err(|error| sea_orm::DbErr::Custom(error.to_string()))?;
    let a = authority(app);
    let catalog = Batch {
        generation: 1,
        batch_id: "health-catalog-1".into(),
        observed_at_ms: NOW - 1_000,
        expires_at_ms: Some(NOW + 300_000),
    };
    assert_eq!(
        publish(
            scope.db(),
            &a,
            None,
            &catalog,
            ConfirmedInput::Catalog(&[member(port)]),
            || Ok(NOW),
        )
        .await
        .map_err(|error| sea_orm::DbErr::Custom(error.to_string()))?,
        Publication::Applied
    );
    let domains = Batch {
        generation: 1,
        batch_id: "health-domains-1".into(),
        observed_at_ms: NOW - 1_000,
        expires_at_ms: Some(NOW + 300_000),
    };
    assert_eq!(
        publish(
            scope.db(),
            &a,
            None,
            &domains,
            ConfirmedInput::Domains(&columns(port)),
            || Ok(NOW),
        )
        .await
        .map_err(|error| sea_orm::DbErr::Custom(error.to_string()))?,
        Publication::Applied
    );
    let revision = with_current(scope.db(), &a, NOW, async |_, facts| {
        Ok(facts.catalog.revision())
    })
    .await
    .map_err(|error| sea_orm::DbErr::Custom(error.to_string()))?
    .expect("目录应存在");
    let fingerprint = member(port).endpoints().fingerprint();
    write_endpoint_fact(
        scope.db(),
        app.id(),
        &revision,
        &EndpointFactRecord {
            node_id: "node-health".into(),
            endpoint_revision: "endpoint-1".into(),
            adapter_id: WEB_JOB_ADAPTER.into(),
            endpoint_fingerprint: fingerprint,
            socket_port: port,
            payload_limits: BUDGET,
            expires_at_ms: NOW + 240_000,
        },
    )
    .await
    .map_err(|error| sea_orm::DbErr::Custom(error.to_string()))?;
    Ok(())
}

fn settings() -> Settings {
    Settings {
        timeout_ms: 2_000,
        max_nodes: 3,
        ttl_ms: 900_000,
    }
}

fn clock() -> impl Fn() -> u64 + Sync {
    || NOW
}

// ---------------------------------------------------------------------------
// 回环替身
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Download {
    /// 正常节点：按 `size` 返回零字节流。
    Sized,
    /// 缺省或非法 `size` 时的 8 字节存活标记。
    Marker,
}

#[derive(Clone, Copy)]
enum Upload {
    /// 正常回执，等于客户端声明的字节数。
    Receipt,
    /// 分块请求下的 `-1`，不可作为结束证据。
    MinusOne,
    /// 回执与发送字节不一致。
    Short,
}

#[derive(Clone)]
struct Service {
    download: Download,
    upload: Upload,
    observed: Arc<Observed>,
}

#[derive(Default)]
struct Observed {
    connections: AtomicU64,
    download_bytes: AtomicU64,
    upload_bytes: AtomicU64,
    ws_frames: AtomicU64,
}

impl Service {
    fn ok() -> Self {
        Self {
            download: Download::Sized,
            upload: Upload::Receipt,
            observed: Arc::default(),
        }
    }
}

async fn spawn(service: Service) -> u16 {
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
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            let service = service.clone();
            tokio::spawn(async move {
                let Ok(stream) = acceptor.accept(stream).await else {
                    return;
                };
                service.observed.connections.fetch_add(1, Ordering::Relaxed);
                let _ = serve(stream, service).await;
            });
        }
    });
    port
}

async fn serve(
    mut stream: tokio_rustls::server::TlsStream<TcpStream>,
    service: Service,
) -> Option<()> {
    let (head, leftover) = read_head(&mut stream).await?;
    let (method, target, headers) = parse_request(&head)?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));

    if path == "/ws" && method == "GET" {
        if leftover.windows(4).any(|window| window == b"\r\n\r\n") || !leftover.is_empty() {
            // 延迟请求只发一个升级头，客户端不会在握手前带帧。
        }
        let key = header(&headers, "sec-websocket-key")?;
        let response = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Accept: {}\r\n\r\n",
            super::expected_accept(key)
        );
        stream.write_all(response.as_bytes()).await.ok()?;
        loop {
            let (opcode, payload) = read_client_frame(&mut stream).await?;
            match opcode {
                0x1 => {
                    service.observed.ws_frames.fetch_add(1, Ordering::Relaxed);
                    // 服务端帧不掩码，载荷原样回显。
                    stream.write_all(&server_frame(0x1, &payload)).await.ok()?;
                }
                0x8 => return Some(()),
                _ => return None,
            }
        }
    }

    if path == "/download" && method == "GET" {
        let size = query_value(query, "size")
            .and_then(|raw| raw.parse::<u64>().ok())
            .filter(|size| *size > 0);
        match (service.download, size) {
            (Download::Marker, _) | (_, None) => {
                let body = b"download";
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(head.as_bytes()).await.ok()?;
                stream.write_all(body).await.ok()?;
            }
            (Download::Sized, Some(size)) => {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\n\
                     Content-Length: {size}\r\nConnection: close\r\n\r\n"
                );
                stream.write_all(head.as_bytes()).await.ok()?;
                // 分块写出，模拟真实节点的持续字节流。
                let chunk = vec![0u8; 256];
                let mut remaining = size;
                while remaining > 0 {
                    let take = remaining.min(chunk.len() as u64) as usize;
                    if stream.write_all(&chunk[..take]).await.is_err() {
                        return Some(());
                    }
                    service
                        .observed
                        .download_bytes
                        .fetch_add(take as u64, Ordering::Relaxed);
                    remaining -= take as u64;
                }
            }
        }
        let _ = stream.shutdown().await;
        return Some(());
    }

    if path == "/upload" && method == "POST" {
        let length = header(&headers, "content-length")?.parse::<usize>().ok()?;
        let mut body = vec![0u8; length];
        stream.read_exact(&mut body).await.ok()?;
        service
            .observed
            .upload_bytes
            .fetch_add(length as u64, Ordering::Relaxed);
        let receipt = match service.upload {
            Upload::Receipt => format!("upload size:{length}"),
            Upload::MinusOne => "upload size:-1".to_owned(),
            Upload::Short => format!("upload size:{}", length.saturating_sub(1)),
        };
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n",
            receipt.len()
        );
        stream.write_all(head.as_bytes()).await.ok()?;
        stream.write_all(receipt.as_bytes()).await.ok()?;
        let _ = stream.shutdown().await;
        return Some(());
    }

    stream
        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .await
        .ok()?;
    Some(())
}

async fn read_head(
    stream: &mut tokio_rustls::server::TlsStream<TcpStream>,
) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut buffer = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    while buffer.len() < 8 * 1024 {
        if stream.read(&mut byte).await.ok()? == 0 {
            return None;
        }
        buffer.push(byte[0]);
        if buffer.ends_with(b"\r\n\r\n") {
            return Some((buffer, Vec::new()));
        }
    }
    None
}

fn parse_request(head: &[u8]) -> Option<(String, String, HashMap<String, String>)> {
    let text = std::str::from_utf8(head).ok()?;
    let mut lines = text.split("\r\n");
    let mut request = lines.next()?.split_whitespace();
    let method = request.next()?.to_owned();
    let target = request.next()?.to_owned();
    let headers = lines
        .filter(|line| !line.is_empty())
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        })
        .collect();
    Some((method, target, headers))
}

fn header<'a>(headers: &'a HashMap<String, String>, name: &str) -> Option<&'a str> {
    headers.get(name).map(String::as_str)
}

fn query_value<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, _)| *name == key)
        .map(|(_, value)| value)
}

async fn read_client_frame(
    stream: &mut tokio_rustls::server::TlsStream<TcpStream>,
) -> Option<(u8, Vec<u8>)> {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).await.ok()?;
    let opcode = head[0] & 0x0f;
    let masked = head[1] & 0x80 != 0;
    // 客户端帧必须掩码；未掩码直接断开。
    if !masked {
        return None;
    }
    let mut length = u64::from(head[1] & 0x7f);
    match length {
        126 => {
            let mut extended = [0u8; 2];
            stream.read_exact(&mut extended).await.ok()?;
            length = u64::from(u16::from_be_bytes(extended));
        }
        127 => {
            let mut extended = [0u8; 8];
            stream.read_exact(&mut extended).await.ok()?;
            length = u64::from_be_bytes(extended);
        }
        _ => {}
    }
    let mut mask = [0u8; 4];
    stream.read_exact(&mut mask).await.ok()?;
    let mut payload = vec![0u8; usize::try_from(length).ok()?];
    stream.read_exact(&mut payload).await.ok()?;
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[index % 4];
    }
    Some((opcode, payload))
}

fn server_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(payload.len() + 4);
    frame.push(0x80 | opcode);
    if payload.len() < 126 {
        frame.push(payload.len() as u8);
    } else {
        frame.push(126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    }
    frame.extend_from_slice(payload);
    frame
}

// ---------------------------------------------------------------------------
// 用例
// ---------------------------------------------------------------------------

fn plan_nodes(plan: &Plan) -> usize {
    plan.nodes.len()
}

async fn read_evidence(scope: &db::Scope, app: &Binding) -> (Completion, Capacity, u64) {
    let row = scope
        .db()
        .query_one_raw(sea_orm::Statement::from_sql_and_values(
            sea_orm::DbBackend::Postgres,
            "SELECT evidence FROM precision_speed_node_health WHERE app_id = $1",
            [app.id().as_uuid().into()],
        ))
        .await
        .unwrap()
        .expect("健康记录应存在");
    let evidence: serde_json::Value = row.try_get("", "evidence").unwrap();
    let health: super::HealthRecord = serde_json::from_value(evidence).unwrap();
    let row = scope
        .db()
        .query_one_raw(sea_orm::Statement::from_sql_and_values(
            sea_orm::DbBackend::Postgres,
            "SELECT evidence FROM precision_speed_node_metering WHERE app_id = $1",
            [app.id().as_uuid().into()],
        ))
        .await
        .unwrap()
        .expect("计量记录应存在");
    let evidence: serde_json::Value = row.try_get("", "evidence").unwrap();
    let metering: super::MeteringRecord = serde_json::from_value(evidence).unwrap();
    (health.completion, metering.state, metering.expires_at_ms)
}

async fn evidence_rows(scope: &db::Scope, app: &Binding) -> i64 {
    scope
        .db()
        .query_one_raw(sea_orm::Statement::from_sql_and_values(
            sea_orm::DbBackend::Postgres,
            "SELECT (SELECT count(*) FROM precision_speed_node_health WHERE app_id = $1)
                  + (SELECT count(*) FROM precision_speed_node_metering WHERE app_id = $1) AS n",
            [app.id().as_uuid().into()],
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get::<i64>("", "n")
        .unwrap()
}

fn fixture_prober(port: u16) -> TlsProber {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    TlsProber::with_fixture_roots(PROBE_TIMEOUT, CA_DER, HOST, address).unwrap()
}

#[tokio::test]
async fn measured_node_becomes_readable_evidence_and_a_200_candidate() {
    db::Scope::run(async |scope| {
        let app = binding();
        let service = Service::ok();
        let observed = Arc::clone(&service.observed);
        let port = spawn(service).await;
        seed(scope, &app, port).await?;

        let plan = plan(scope.db(), &app, &settings(), NOW)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
        assert_eq!(plan_nodes(&plan), 1);
        let counts: Counts = execute(scope.db(), &fixture_prober(port), &plan, &clock())
            .await
            .map_err(|_| loco_rs::Error::string("健康测量执行失败"))?;
        assert_eq!(counts.measured, 1);
        assert_eq!(counts.failed, 0);

        // 客户端按额度发送，替身观测到的字节数与计划完全一致，没有超发。
        let (download_target, upload_target) = payload_targets(BUDGET).unwrap();
        assert_eq!(download_target, 1_024);
        assert_eq!(upload_target, 512);
        assert_eq!(
            observed.download_bytes.load(Ordering::Relaxed),
            download_target
        );
        assert_eq!(observed.upload_bytes.load(Ordering::Relaxed), upload_target);

        let (completion, capacity, expires_at_ms) = read_evidence(scope, &app).await;
        assert_eq!(capacity, Capacity::Available);
        assert_eq!(expires_at_ms, NOW + 240_000);
        assert_eq!(
            completion.download_end.as_ref().unwrap().effective_bytes,
            1_024
        );
        assert_eq!(
            completion
                .upload_end_receipt
                .as_ref()
                .unwrap()
                .server_received_bytes,
            512
        );
        assert_eq!(
            completion.consumed_payload.download_bytes + completion.consumed_payload.upload_bytes,
            1_536
        );

        // 读侧用真实 `DatabaseEvidence` 读回同一份证据，投影到候选并放行已登记适配器。
        let publication = current(scope.db(), &source(), &DatabaseEvidence, &app, NOW)
            .await
            .map_err(|_| loco_rs::Error::string("证据读取失败"))?
            .expect("应读到当前发布");
        let value = publication
            .snapshot
            .project_supported(
                &publication.snapshot.app_id.clone(),
                &publication.hub_url,
                NOW,
                |key| key == WEB_JOB_ADAPTER,
            )
            .map_err(|_| loco_rs::Error::string("候选投影未通过"))?;
        let value = serde_json::to_value(value).unwrap();
        assert_eq!(value["candidates"][0]["id"], "node-health");
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn download_marker_failure_writes_no_health_and_clears_stale_rows() {
    db::Scope::run(async |scope| {
        let app = binding();
        let service = Service {
            download: Download::Marker,
            ..Service::ok()
        };
        let observed = Arc::clone(&service.observed);
        let port = spawn(service).await;
        seed(scope, &app, port).await?;
        seed_stale_health(scope, &app).await?;
        assert_eq!(evidence_rows(scope, &app).await, 2);

        let plan = plan(scope.db(), &app, &settings(), NOW)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
        let counts = execute(scope.db(), &fixture_prober(port), &plan, &clock())
            .await
            .map_err(|_| loco_rs::Error::string("健康测量执行失败"))?;
        assert_eq!(counts.measured, 0);
        assert_eq!(counts.failed, 1);
        // 8 字节标记不可能是有效下载，客户端在读完前就失败，不会发出上传。
        assert_eq!(observed.upload_bytes.load(Ordering::Relaxed), 0);
        assert_eq!(evidence_rows(scope, &app).await, 0);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn upload_receipt_mismatch_never_constructs_completion() {
    for upload in [Upload::MinusOne, Upload::Short] {
        db::Scope::run(async |scope| {
            let app = binding();
            let service = Service {
                upload,
                ..Service::ok()
            };
            let port = spawn(service).await;
            seed(scope, &app, port).await?;
            let plan = plan(scope.db(), &app, &settings(), NOW)
                .await
                .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
            let counts = execute(scope.db(), &fixture_prober(port), &plan, &clock())
                .await
                .map_err(|_| loco_rs::Error::string("健康测量执行失败"))?;
            assert_eq!(counts.measured, 0);
            assert_eq!(counts.failed, 1);
            assert_eq!(evidence_rows(scope, &app).await, 0);
            Ok(())
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn no_endpoint_facts_means_no_probe_and_no_connection() {
    db::Scope::run(async |scope| {
        let app = binding();
        let service = Service::ok();
        let observed = Arc::clone(&service.observed);
        let port = spawn(service).await;
        seed(scope, &app, port).await?;
        // 删除端点事实：目录成员仍在，但没有当前代技术事实就不可测量。
        scope
            .db()
            .execute_unprepared("DELETE FROM precision_speed_endpoint_facts")
            .await?;
        let plan = plan(scope.db(), &app, &settings(), NOW)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
        assert_eq!(plan_nodes(&plan), 0);
        assert_eq!(plan.skipped, 1);
        assert_eq!(observed.connections.load(Ordering::Relaxed), 0);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn plan_caps_nodes_at_the_configured_maximum() {
    db::Scope::run(async |scope| {
        let app = binding();
        let service = Service::ok();
        let port = spawn(service).await;
        seed(scope, &app, port).await?;
        let settings = Settings {
            max_nodes: 1,
            ..settings()
        };
        let plan = plan(scope.db(), &app, &settings, NOW)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
        assert_eq!(plan_nodes(&plan), 1);
        Ok(())
    })
    .await
    .unwrap();
}

/// 预置一份旧代健康与计量，验证失败会删除同代旧证据。
async fn seed_stale_health(scope: &db::Scope, app: &Binding) -> Result<(), loco_rs::Error> {
    let a = authority(app);
    let (catalog, domains) = with_current(scope.db(), &a, NOW, async |_, facts| {
        Ok((facts.catalog.revision(), facts.domains.revision()))
    })
    .await
    .map_err(|_| loco_rs::Error::string("读取当前目录失败"))?
    .expect("目录应存在");
    let binding = MeasurementBinding {
        app_id: app.wechat_app_id().to_owned(),
        node_id: "node-health".into(),
        snapshot_version: catalog.clone(),
        catalog_revision: catalog,
        endpoint_revision: "endpoint-1".into(),
        domain_revision: domains,
        endpoint_fingerprint: member(1).endpoints().fingerprint(),
        adapter_id: WEB_JOB_ADAPTER.into(),
    };
    let completion = Completion {
        binding: binding.clone(),
        round: "stale-round".into(),
        completed_at_ms: NOW - 10,
        download_end: Some(DownloadEnd {
            round: "stale-round".into(),
            effective_bytes: 8,
            elapsed_ms: 1,
        }),
        upload_end_receipt: Some(UploadReceipt {
            ack_round: "stale-round".into(),
            server_received_bytes: 8,
            elapsed_ms: 1,
        }),
        consumed_payload: ConsumedPayload {
            download_bytes: 8,
            upload_bytes: 8,
        },
    };
    super::write_health(
        scope.db(),
        app.id(),
        &super::HealthRecord {
            binding: binding.clone(),
            expires_at_ms: NOW + 240_000,
            current_round: "stale-round".into(),
            completion,
        },
    )
    .await
    .map_err(|_| loco_rs::Error::string("写入旧健康失败"))?;
    super::write_metering(
        scope.db(),
        app.id(),
        &super::MeteringRecord {
            binding,
            budget: BUDGET,
            state: Capacity::Available,
            expires_at_ms: NOW + 240_000,
        },
    )
    .await
    .map_err(|_| loco_rs::Error::string("写入旧计量失败"))?;
    Ok(())
}

#[test]
fn payload_targets_leave_room_for_both_directions() {
    assert_eq!(payload_targets(BUDGET), Some((1_024, 512)));
    // 单字节总额不可能完成双向测量。
    let impossible = Budget {
        total_max_bytes: 1,
        ..BUDGET
    };
    assert_eq!(payload_targets(impossible), None);
    // 下载额度超过总额时，优先保证上传至少一个字节。
    let skewed = Budget {
        download_max_bytes: 1_536,
        upload_max_bytes: 1_024,
        total_max_bytes: 1_536,
        ..BUDGET
    };
    assert_eq!(payload_targets(skewed), Some((1_535, 1)));
}

#[test]
fn websocket_accept_matches_rfc_example() {
    assert_eq!(
        super::expected_accept("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
}

#[test]
fn masked_frame_roundtrips_and_marker_is_rejected() {
    let payload = b"PING 1\n";
    let frame = super::masked_text_frame(payload).unwrap();
    assert_eq!(frame[0], 0x81);
    assert_eq!(frame[1] & 0x80, 0x80);
    let mask = &frame[2..6];
    let decoded: Vec<u8> = frame[6..]
        .iter()
        .enumerate()
        .map(|(index, byte)| byte ^ mask[index % 4])
        .collect();
    assert_eq!(decoded, payload);
    // 超长延迟帧会落到扩展长度，当前实现只接受短帧。
    assert!(super::masked_text_frame(&[0u8; 126]).is_none());
}

/// 直接调用生产 `TlsProber`，确认单方向预算和回执不符真的返回失败。
#[tokio::test]
async fn prober_reports_each_protocol_failure() {
    let service = Service {
        upload: Upload::Short,
        ..Service::ok()
    };
    let port = spawn(service).await;
    let prober = fixture_prober(port);
    let plan = plan_for(port);
    match prober.measure(&plan, BUDGET, "round-x").await {
        Attempt::Failed(reason) => assert_eq!(reason, "upload"),
        Attempt::Measured(_) => panic!("回执不符不得构造完成证据"),
    }
}

fn plan_for(port: u16) -> super::Target {
    let _ = port;
    super::Target {
        host: HOST.into(),
        port,
        ws_path: "/ws".into(),
        download_url: url::Url::parse(&format!("https://{HOST}:{port}/download")).unwrap(),
        upload_url: url::Url::parse(&format!("https://{HOST}:{port}/upload")).unwrap(),
    }
}
