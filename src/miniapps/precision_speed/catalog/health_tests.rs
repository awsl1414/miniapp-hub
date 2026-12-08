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

use super::{
    Attempt, Counts, HEALTH_PERIOD_MS, MAX_FAILED_ROUNDS, Plan, Prober, RENEWAL_MARGIN_MS,
    Settings, TlsProber, evidence_state, execute, payload_targets, plan,
};
use crate::miniapps::precision_speed::catalog::{
    CATALOG_SOURCE, DOMAIN_SOURCE,
    bridge::WEB_JOB_ADAPTER,
    publication_gate::{
        Budget, Capacity, Completion, ConsumedPayload, DownloadEnd, DownloadPlan, Health,
        HealthEvidence, HealthTier, MeasurementBinding, UploadReceipt,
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
/// 同一张 CA 的 PEM 形式，用来模拟系统 CA 包；DER 只用于 `with_fixture_roots` 路径。
const CA_PEM: &[u8] = include_bytes!("../../../../tests/fixtures/precision_speed/health/ca.pem");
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
    member_named("node-health", port)
}

/// 命名节点共用同一服务端口与主机，只有节点 ID 不同。
/// 轮换用例靠 ID 区分成员，端口连接仍指向同一个回环替身。
fn member_named(id: &str, port: u16) -> Member {
    let host = format!("{HOST}:{port}");
    Member {
        id: id.into(),
        label: format!("合成 {id} {host}"),
        operator: None,
        province: None,
        city: None,
        lat: None,
        lon: None,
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
    seed_members(scope, app, &[member(port)], port).await
}

/// 发布一份目录：目录与双栏各一批，再为每个成员写一条当前代端点事实。
///
/// 所有成员共用 `port` 指向的回环服务；节点 ID 取自 `members`，因此轮换用例
/// 可以用同一替身观察到底选中了哪个节点。端点事实的代次按成员 ID 区分，
/// 失败关闭删除证据时不会互相影响。
async fn seed_members(
    scope: &db::Scope,
    app: &Binding,
    members: &[Member],
    port: u16,
) -> Result<(), sea_orm::DbErr> {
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
            ConfirmedInput::Catalog(members),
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
    for member in members {
        let fingerprint = member.endpoints().fingerprint();
        write_endpoint_fact(
            scope.db(),
            app.id(),
            &revision,
            &EndpointFactRecord {
                node_id: member.id.clone(),
                endpoint_revision: format!("endpoint-{}", member.id),
                adapter_id: WEB_JOB_ADAPTER.into(),
                endpoint_fingerprint: fingerprint,
                socket_port: port,
                payload_limits: BUDGET,
                expires_at_ms: NOW + 240_000,
            },
        )
        .await
        .map_err(|error| sea_orm::DbErr::Custom(error.to_string()))?;
    }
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
    /// 真实节点常见的整块发送：响应长度大于 `size`，末块超出本轮目标。
    Oversized,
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

#[derive(Clone, Copy)]
enum Ws {
    /// 正常升级并按原字节回显。
    Echo,
    /// 对升级请求回 200 而不是 101。
    Refused,
    /// 107 升级但 `Sec-WebSocket-Accept` 与请求 key 不符。
    WrongAccept,
    /// 正常升级，但回显不是原字节。
    WrongEcho,
    /// 收下升级请求后不再回应，用来触发升级阶段的超时。
    Stalled,
}

#[derive(Clone)]
struct Service {
    download: Download,
    upload: Upload,
    ws: Ws,
    /// 摆完 TCP 连接后、开始 TLS 握手前的等待，用来模拟本机代理链慢。
    handshake: Duration,
    /// 收到 `PING` 后、回显前的等待，用来把 PING 往返推出选择预算。
    echo: Duration,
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
            ws: Ws::Echo,
            handshake: Duration::ZERO,
            echo: Duration::ZERO,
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
                tokio::time::sleep(service.handshake).await;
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
        match service.ws {
            Ws::Refused => {
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await
                    .ok()?;
                let _ = stream.shutdown().await;
                return Some(());
            }
            Ws::Stalled => {
                tokio::time::sleep(Duration::from_secs(30)).await;
                return None;
            }
            Ws::Echo | Ws::WrongAccept | Ws::WrongEcho => {}
        }
        let key = header(&headers, "sec-websocket-key")?;
        let accept = match service.ws {
            Ws::WrongAccept => super::expected_accept("another-key"),
            _ => super::expected_accept(key),
        };
        let response = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        stream.write_all(response.as_bytes()).await.ok()?;
        loop {
            let (opcode, payload) = read_client_frame(&mut stream).await?;
            match opcode {
                0x1 => {
                    service.observed.ws_frames.fetch_add(1, Ordering::Relaxed);
                    tokio::time::sleep(service.echo).await;
                    // 服务端帧不掩码，载荷原样回显；错误回显模式故意改字节。
                    let echoed: &[u8] = match service.ws {
                        Ws::WrongEcho => b"PONG 0\n",
                        _ => &payload,
                    };
                    stream.write_all(&server_frame(0x1, echoed)).await.ok()?;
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
            (Download::Sized | Download::Oversized, Some(size)) => {
                // `Oversized` 把响应长度放大到目标之外，用来验证客户端只计本轮目标。
                let size = match service.download {
                    Download::Oversized => size.saturating_mul(2).saturating_add(1),
                    _ => size,
                };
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

async fn read_evidence(scope: &db::Scope, app: &Binding) -> (Health, Capacity, u64) {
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
    (health.into_health(), metering.state, metering.expires_at_ms)
}

/// 只读健康行：退场时计量行会被清掉，这时不能要求计量记录存在。
async fn read_health(scope: &db::Scope, app: &Binding) -> Health {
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
    health.into_health()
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
    fixture_prober_with(PROBE_TIMEOUT, port)
}

fn fixture_prober_with(connect_timeout: Duration, port: u16) -> TlsProber {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    TlsProber::with_fixture_roots(connect_timeout, CA_DER, HOST, address).unwrap()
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

        let (health, capacity, expires_at_ms) = read_evidence(scope, &app).await;
        assert_eq!(capacity, Capacity::Available);
        assert_eq!(expires_at_ms, NOW + 240_000);
        assert_eq!(health.tier(), HealthTier::Healthy);
        assert_eq!(health.failure_streak, 0);
        let HealthEvidence::Healthy { completion } = &health.evidence else {
            panic!("全段通过应写入 healthy 证据")
        };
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
        let publication = current(scope.db(), &source(), &DatabaseEvidence, &app, None, NOW)
            .await
            .map_err(|_| loco_rs::Error::string("证据读取失败"))?
            .expect("应读到当前发布");
        let value = publication
            .snapshot
            .project_supported(
                &publication.snapshot.app_id.clone(),
                &publication.hub_url,
                NOW,
                &DownloadPlan::Node,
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

/// 下行取不到有效字节只是「业务段不通」：TLS 已经通，因此保留降档证据并降权下发，
/// 同时覆盖同一端点代次的旧证据。Hub 从一个出口测不到不等于本地用户也用不了。
#[tokio::test]
async fn download_failure_keeps_degraded_evidence_and_replaces_stale_rows() {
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
        // 降档也写入可发布证据，因此计入 `measured`；`failed` 只记退场。
        assert_eq!(counts.measured, 1);
        assert_eq!(counts.failed, 0);
        // 8 字节标记不可能是有效下载，客户端在读完前就失败，不会发出上传。
        assert_eq!(observed.upload_bytes.load(Ordering::Relaxed), 0);
        let (health, capacity, _) = read_evidence(scope, &app).await;
        assert_eq!(health.tier(), HealthTier::Degraded);
        assert_eq!(health.failure_streak, 1);
        assert_eq!(capacity, Capacity::Available);
        assert_eq!(evidence_rows(scope, &app).await, 2);
        Ok(())
    })
    .await
    .unwrap();
}

/// 上传回执与发送字节不一致同样只是业务段不通：不构造 `Completion`，
/// 写入降档证据而不是删光证据。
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
            assert_eq!(counts.measured, 1);
            assert_eq!(counts.failed, 0);
            let (health, capacity, _) = read_evidence(scope, &app).await;
            assert_eq!(health.tier(), HealthTier::Degraded);
            assert_eq!(capacity, Capacity::Available);
            assert!(
                !matches!(health.evidence, HealthEvidence::Healthy { .. }),
                "回执不一致不得构造双向完成证据"
            );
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

fn node_ids(plan: &Plan) -> Vec<&str> {
    plan.nodes
        .iter()
        .map(|node| node.binding.node_id.as_str())
        .collect()
}

/// 固定失败替身：只验证轮换与尝试账本，不连接任何地址。
struct AlwaysFails;

#[async_trait::async_trait]
impl Prober for AlwaysFails {
    async fn measure(&self, _: &super::Target, _: Budget, _: &str) -> Attempt {
        Attempt::Failed("synthetic")
    }
}

/// 五个可测节点、每轮两个名额。旧实现每轮都选 ID 最小的 `node-a`、`node-b`，
/// 一旦它们失败就永远占满名额。轮换后第二轮必须让位给未尝试的节点。
#[tokio::test]
async fn failing_nodes_yield_their_slots_to_unattempted_nodes() {
    db::Scope::run(async |scope| {
        let app = binding();
        let members =
            ["node-a", "node-b", "node-c", "node-d", "node-e"].map(|id| member_named(id, 1));
        seed_members(scope, &app, &members, 1).await?;
        let settings = Settings {
            max_nodes: 2,
            ..settings()
        };

        let first = plan(scope.db(), &app, &settings, NOW)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
        assert_eq!(node_ids(&first), ["node-a", "node-b"]);
        let counts = execute(scope.db(), &AlwaysFails, &first, &clock())
            .await
            .map_err(|_| loco_rs::Error::string("健康测量执行失败"))?;
        // 软失败（`synthetic` 不在硬失败集合里）写成降档证据，因此计入 `measured`。
        assert_eq!((counts.measured, counts.failed), (2, 0));

        let second = plan(scope.db(), &app, &settings, NOW)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
        assert_eq!(node_ids(&second), ["node-c", "node-d"]);
        Ok(())
    })
    .await
    .unwrap();
}

/// 三个节点、每轮一个名额：失败节点按最近尝试时间排在后面，轮完一圈后
/// 最早失败的那个重新获得名额，证明一次失败不会永久排除节点。
#[tokio::test]
async fn failed_nodes_return_after_a_full_rotation() {
    db::Scope::run(async |scope| {
        let app = binding();
        let members = ["node-a", "node-b", "node-c"].map(|id| member_named(id, 1));
        seed_members(scope, &app, &members, 1).await?;
        let settings = Settings {
            max_nodes: 1,
            ..settings()
        };

        let mut planned = Vec::new();
        for step in 0..=3 {
            let now = NOW + step;
            let plan = plan(scope.db(), &app, &settings, now)
                .await
                .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
            planned.push(node_ids(&plan).concat());
            execute(scope.db(), &AlwaysFails, &plan, &|| now)
                .await
                .map_err(|_| loco_rs::Error::string("健康测量执行失败"))?;
        }
        assert_eq!(planned, ["node-a", "node-b", "node-c", "node-a"]);
        Ok(())
    })
    .await
    .unwrap();
}

/// 测量成功的节点同样占用本轮名额，因此下一轮也要让位给其它节点。
/// 否则少数好节点会一直被测，其余节点始终得不到健康证据。
#[tokio::test]
async fn measured_nodes_also_rotate_to_cover_more_nodes() {
    db::Scope::run(async |scope| {
        let app = binding();
        let service = Service::ok();
        let port = spawn(service).await;
        let members = ["node-a", "node-b"].map(|id| member_named(id, port));
        seed_members(scope, &app, &members, port).await?;
        let settings = Settings {
            max_nodes: 1,
            ..settings()
        };

        let first = plan(scope.db(), &app, &settings, NOW)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
        assert_eq!(node_ids(&first), ["node-a"]);
        let counts = execute(scope.db(), &fixture_prober(port), &first, &clock())
            .await
            .map_err(|_| loco_rs::Error::string("健康测量执行失败"))?;
        assert_eq!((counts.measured, counts.failed), (1, 0));

        let second = plan(scope.db(), &app, &settings, NOW)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
        assert_eq!(node_ids(&second), ["node-b"]);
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
        endpoint_revision: "endpoint-node-health".into(),
        domain_revision: domains,
        endpoint_fingerprint: member(1).endpoints().fingerprint(),
        adapter_id: WEB_JOB_ADAPTER.into(),
    };
    let completion = Completion {
        round: "stale-round".into(),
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
            completed_at_ms: NOW - 10,
            expires_at_ms: NOW + 240_000,
            current_round: "stale-round".into(),
            failure_streak: 0,
            evidence: HealthEvidence::Healthy { completion },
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

/// 测速预算再大，健康探测也只传固定的验证载荷：健康作业不采集速度读数，
/// 否则每轮每个节点都要传上百 MB，慢节点还会因 10 秒到点而误判失败。
#[test]
fn health_probe_payload_stays_small_under_the_client_budget() {
    let contract = Budget {
        selection_max_ms: 1_200,
        selection_max_requests: 1,
        download_max_ms: 10_000,
        upload_max_ms: 10_000,
        download_max_bytes: 10_000_000_000,
        upload_max_bytes: 1_000_000_000,
        total_max_bytes: 11_000_000_000,
    };
    assert_eq!(payload_targets(contract), Some((65_536, 65_536)));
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

/// 节点按整块缓冲发送时，末块会超过本轮目标字节。客户端必须只计本轮请求的
/// 字节数；旧实现把多收到的算进消耗，写前自检因此判定超发并丢掉真实测量。
#[tokio::test]
async fn oversized_download_chunk_still_counts_only_the_requested_bytes() {
    db::Scope::run(async |scope| {
        let app = binding();
        let service = Service {
            download: Download::Oversized,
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
        assert_eq!(counts.measured, 1);
        assert_eq!(counts.failed, 0);

        let (health, capacity, _) = read_evidence(scope, &app).await;
        assert_eq!(capacity, Capacity::Available);
        let (download_target, _) = payload_targets(BUDGET).unwrap();
        let HealthEvidence::Healthy { completion } = &health.evidence else {
            panic!("超额下载应判失败而不是写入健康证据")
        };
        assert_eq!(
            completion.download_end.as_ref().unwrap().effective_bytes,
            download_target
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 真实节点证书由 GDCA 等商业 CA 签发，不在 Mozilla 根集内。这条用例模拟
/// 系统信任库：只把夹具 CA 放进平台 CA 包，未把它写进任何内置根集。
#[tokio::test]
async fn prober_accepts_platform_ca_outside_mozilla_roots() {
    let port = spawn(Service::ok()).await;
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let prober = TlsProber::with_native_certs(PROBE_TIMEOUT, CA_PEM, HOST, address).unwrap();
    match prober.measure(&plan_for(port), BUDGET, "round-x").await {
        Attempt::Measured(evidence) => assert!(evidence.latency_ms >= 1),
        Attempt::Failed(reason) => panic!("平台信任库内的 CA 应通过校验，实际失败：{reason}"),
    }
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

/// 连接、TLS 握手与升级慢属于路径问题，不是节点不可用：握手耗掉 1.4s、
/// 远超选择预算的 1.2s，只要 PING 回显在预算内，节点仍然通过；
/// 记录下来的 `latency_ms` 也只含 PING 往返。
#[tokio::test]
async fn handshake_slower_than_the_selection_budget_still_measures() {
    let service = Service {
        handshake: Duration::from_millis(1_400),
        ..Service::ok()
    };
    let observed = Arc::clone(&service.observed);
    let port = spawn(service).await;
    let prober = fixture_prober_with(Duration::from_secs(5), port);
    match prober.measure(&plan_for(port), BUDGET, "round-x").await {
        Attempt::Measured(evidence) => assert!(
            evidence.latency_ms < BUDGET.selection_max_ms,
            "延迟只计 PING 往返，不含握手：{}",
            evidence.latency_ms
        ),
        Attempt::Failed(reason) => panic!("握手慢不得判节点失败，实际原因：{reason}"),
    }
    // 握手、下载、上传各自建连；这里只确认 PING 帧真的发出去并拿到回显。
    assert_eq!(observed.ws_frames.load(Ordering::Relaxed), 1);
}

/// PING 往返本身超预算仍然判失败：选择预算只在回显阶段生效。
#[tokio::test]
async fn echo_beyond_the_selection_budget_fails() {
    let service = Service {
        echo: Duration::from_millis(1_400),
        ..Service::ok()
    };
    let port = spawn(service).await;
    match fixture_prober(port)
        .measure(&plan_for(port), BUDGET, "round-x")
        .await
    {
        Attempt::Failed(reason) => assert_eq!(reason, "latency-echo"),
        Attempt::Measured(_) => panic!("回显超预算不得构造完成证据"),
    }
}

/// 日志里的 `reason` 必须能区分四段失败，合并成 `latency` 会掩盖真实成因。
#[tokio::test]
async fn latency_failures_name_the_failing_stage() {
    let cases = [
        (Ws::Refused, PROBE_TIMEOUT, "latency-upgrade"),
        (Ws::WrongAccept, PROBE_TIMEOUT, "latency-accept"),
        (Ws::WrongEcho, PROBE_TIMEOUT, "latency-echo"),
        // 升级请求发出后没有回应，走升级阶段的超时分支。
        (Ws::Stalled, Duration::from_millis(300), "latency-upgrade"),
    ];
    for (ws, connect_timeout, expected) in cases {
        let port = spawn(Service {
            ws,
            ..Service::ok()
        })
        .await;
        let prober = fixture_prober_with(connect_timeout, port);
        match prober.measure(&plan_for(port), BUDGET, "round-x").await {
            Attempt::Failed(reason) => assert_eq!(reason, expected),
            Attempt::Measured(_) => panic!("协议不符不得构造完成证据：{expected}"),
        }
    }

    // 端口没有监听者时失败发生在连接与握手阶段。
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    match fixture_prober(port)
        .measure(&plan_for(port), BUDGET, "round-x")
        .await
    {
        Attempt::Failed(reason) => assert_eq!(reason, "latency-tls"),
        Attempt::Measured(_) => panic!("连接失败不得构造完成证据"),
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

/// 写一份降档证据，用来构造「上一轮已经降档」的起点。
async fn seed_degraded(
    scope: &db::Scope,
    app: &Binding,
    streak: u32,
) -> Result<(), loco_rs::Error> {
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
        endpoint_revision: "endpoint-node-health".into(),
        domain_revision: domains,
        endpoint_fingerprint: member(1).endpoints().fingerprint(),
        adapter_id: WEB_JOB_ADAPTER.into(),
    };
    super::write_health(
        scope.db(),
        app.id(),
        &super::HealthRecord {
            binding: binding.clone(),
            completed_at_ms: NOW - 10,
            expires_at_ms: NOW + 240_000,
            current_round: "previous-round".into(),
            failure_streak: streak,
            evidence: HealthEvidence::Degraded,
        },
    )
    .await
    .map_err(|_| loco_rs::Error::string("写入降档证据失败"))?;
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
    .map_err(|_| loco_rs::Error::string("写入计量失败"))?;
    Ok(())
}

/// 连 TLS 都建立不起来是硬失败：删掉证据，只留退场标记，节点不进候选。
#[tokio::test]
async fn tls_failure_retires_the_node() {
    db::Scope::run(async |scope| {
        let app = binding();
        let service = Service::ok();
        let port = spawn(service).await;
        seed(scope, &app, port).await?;
        seed_degraded(scope, &app, 1).await?;
        // 回环上没有监听的端口：连接被拒，归因 `latency-tls`。
        let plan = plan(scope.db(), &app, &settings(), NOW)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
        let counts = execute(scope.db(), &fixture_prober(1), &plan, &clock())
            .await
            .map_err(|_| loco_rs::Error::string("健康测量执行失败"))?;
        assert_eq!((counts.measured, counts.failed), (0, 1));
        let health = read_health(scope, &app).await;
        assert_eq!(health.tier(), HealthTier::Dead);
        // 计量证据被清掉：额度声明只属于还能测的节点。
        assert_eq!(evidence_rows(scope, &app).await, 1);
        // 读侧不会把退场标记当证据放行。
        assert!(
            current(scope.db(), &source(), &DatabaseEvidence, &app, None, NOW)
                .await
                .map_err(|_| loco_rs::Error::string("证据读取失败"))?
                .is_none()
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 连续 `MAX_FAILED_ROUNDS` 轮只到降档即退场：否则永久只到降档的节点会一直占着
/// 候选名额，而删除证据又把计数清零，节点会无限反弹回候选。
#[tokio::test]
async fn repeated_degradation_retires_the_node() {
    db::Scope::run(async |scope| {
        let app = binding();
        let members = [member_named("node-health", 1)];
        seed_members(scope, &app, &members, 1).await?;
        // 上一轮已经是第 2 次降档，本轮再失败一次就到顶。
        seed_degraded(scope, &app, 2).await?;

        let plan = plan(scope.db(), &app, &settings(), NOW)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
        assert_eq!(plan.nodes[0].failure_streak, 2);
        let counts = execute(scope.db(), &AlwaysFails, &plan, &clock())
            .await
            .map_err(|_| loco_rs::Error::string("健康测量执行失败"))?;
        assert_eq!((counts.measured, counts.failed), (0, 1));
        let health = read_health(scope, &app).await;
        assert_eq!(health.tier(), HealthTier::Dead);
        assert_eq!(health.failure_streak, MAX_FAILED_ROUNDS);

        // 退场标记保留连续轮数：下一轮再失败就仍在候选之外，不会反弹回候选。
        let next = super::plan(scope.db(), &app, &settings(), NOW + 1)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
        assert_eq!(next.nodes[0].failure_streak, MAX_FAILED_ROUNDS);
        execute(scope.db(), &AlwaysFails, &next, &|| NOW + 1)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量执行失败"))?;
        let health = read_health(scope, &app).await;
        assert_eq!(health.tier(), HealthTier::Dead);
        assert!(
            current(
                scope.db(),
                &source(),
                &DatabaseEvidence,
                &app,
                None,
                NOW + 1
            )
            .await
            .map_err(|_| loco_rs::Error::string("证据读取失败"))?
            .is_none()
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 一次降档不会退场：节点仍在候选里，只是排在全段通过之后。
#[tokio::test]
async fn a_single_degraded_round_stays_publishable() {
    db::Scope::run(async |scope| {
        let app = binding();
        let members = [member_named("node-health", 1)];
        seed_members(scope, &app, &members, 1).await?;
        let plan = plan(scope.db(), &app, &settings(), NOW)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
        execute(scope.db(), &AlwaysFails, &plan, &clock())
            .await
            .map_err(|_| loco_rs::Error::string("健康测量执行失败"))?;
        let (health, _, _) = read_evidence(scope, &app).await;
        assert_eq!(health.tier(), HealthTier::Degraded);
        assert_eq!(health.failure_streak, 1);
        let publication = current(scope.db(), &source(), &DatabaseEvidence, &app, None, NOW)
            .await
            .map_err(|_| loco_rs::Error::string("证据读取失败"))?
            .expect("降档节点仍应读到当前发布");
        let projected = publication
            .snapshot
            .project_supported(
                &publication.snapshot.app_id.clone(),
                &publication.hub_url,
                NOW,
                &DownloadPlan::Node,
                |key| key == WEB_JOB_ADAPTER,
            )
            .map_err(|_| loco_rs::Error::string("候选投影未通过"))?;
        let value = serde_json::to_value(projected).unwrap();
        assert_eq!(value["candidates"][0]["id"], "node-health");
        assert_eq!(
            value["candidates"][0]["downloadUrl"],
            "https://health-node.test:1/download"
        );
        assert_eq!(value["download"]["source"], "node");
        Ok(())
    })
    .await
    .unwrap();
}

/// 有效期必须大于「一个作业周期 + 续期余量」，否则拒跑而不是静默沿用。
///
/// 旧默认 30 分钟恰好等于周期：上一轮证据在下一轮开始时到期，候选每个周期都空窗。
#[test]
fn ttl_must_exceed_one_period_plus_margin() {
    let floor = HEALTH_PERIOD_MS + RENEWAL_MARGIN_MS;
    let rejected = Settings {
        ttl_ms: floor,
        ..settings()
    };
    assert!(rejected.validated().is_err(), "等于下限必须拒跑");
    let accepted = Settings {
        ttl_ms: floor + 1,
        ..settings()
    };
    assert!(accepted.validated().is_ok());
    // 默认值必须落在不变量内：默认就是「周期 + 30 分钟余量」。
    assert!(Settings::default().validated().is_ok());
    assert!(Settings::default().ttl_ms > floor);
}

/// 名额不够时计划把被挡下的节点单独列出，任务据此拒跑并点名。
#[tokio::test]
async fn plan_reports_nodes_left_out_by_max_nodes() {
    db::Scope::run(async |scope| {
        let app = binding();
        let members = ["node-a", "node-b", "node-c"].map(|id| member_named(id, 1));
        let port = spawn(Service::ok()).await;
        seed_members(scope, &app, &members, port).await?;
        let settings = Settings {
            max_nodes: 2,
            ..settings()
        };
        let plan = plan(scope.db(), &app, &settings, NOW)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
        assert_eq!(plan_nodes(&plan), 2);
        // `skipped` 只表示「没有当前代端点事实」，名额不足单独记在 `excluded`。
        assert_eq!(plan.skipped, 0);
        assert_eq!(plan.excluded, ["node-c"]);
        Ok(())
    })
    .await
    .unwrap();
}

/// 503 诊断能直接说出缺哪一步：空库缺目录、有目录无健康缺健康、测完一轮就齐全。
///
/// 同一份判据也是健康作业的前置自查：目录没推进时必须跳过，只缺健康与计量时
/// 必须放行。跳过条件与准入判据共用 `missing()`，不能各写一套。
#[tokio::test]
async fn evidence_state_names_the_first_missing_stage() {
    db::Scope::run(async |scope| {
        let app = binding();
        let empty = evidence_state(scope.db(), &app, NOW)
            .await
            .map_err(|_| loco_rs::Error::string("证据诊断失败"))?;
        assert_eq!(empty.missing(), Some("catalog"));
        // 上游还没就绪：健康作业必须跳过，不能写半套证据。
        assert_eq!(empty.measurement_gap(), Some("catalog"));

        let port = spawn(Service::ok()).await;
        seed(scope, &app, port).await?;
        let seeded = evidence_state(scope.db(), &app, NOW)
            .await
            .map_err(|_| loco_rs::Error::string("证据诊断失败"))?;
        assert_eq!(seeded.missing(), Some("health"));
        assert_eq!(seeded.endpoint_facts, 1);
        // 只缺健康与计量：上游已齐，正是本作业该测的时候。
        assert_eq!(seeded.measurement_gap(), None);

        let plan = plan(scope.db(), &app, &settings(), NOW)
            .await
            .map_err(|_| loco_rs::Error::string("健康测量计划失败"))?;
        execute(scope.db(), &fixture_prober(port), &plan, &clock())
            .await
            .map_err(|_| loco_rs::Error::string("健康测量执行失败"))?;
        let measured = evidence_state(scope.db(), &app, NOW)
            .await
            .map_err(|_| loco_rs::Error::string("证据诊断失败"))?;
        assert_eq!(measured.missing(), None);
        assert_eq!(measured.measurement_gap(), None);
        assert_eq!(measured.health, 1);
        assert_eq!(measured.metering, 1);
        assert_eq!(measured.earliest_deadline_ms, Some(NOW + 240_000));
        Ok(())
    })
    .await
    .unwrap();
}

/// 从调度配置里取一条作业的 cron。
fn schedule_of(scheduler: &str, job: &str) -> String {
    let header = format!("  {job}:");
    let lines = scheduler.lines().collect::<Vec<_>>();
    let start = lines
        .iter()
        .position(|line| *line == header)
        .unwrap_or_else(|| panic!("调度里应登记 {job}"));
    // 作业块到下一个顶层键（两空格缩进的作业名）为止。
    lines[start + 1..]
        .iter()
        .take_while(|line| !(line.starts_with("  ") && !line.starts_with("   ")))
        .find_map(|line| line.trim().strip_prefix("schedule:"))
        .unwrap_or_else(|| panic!("{job} 应有 schedule"))
        .trim()
        .trim_matches('\'')
        .to_owned()
}

/// 把「秒 0、小时/日/月/周全为 *、分钟为列表」的 cron 解成触发间隔。
fn period_ms(cron: &str) -> u64 {
    let fields = cron.split_whitespace().collect::<Vec<_>>();
    assert_eq!(fields.len(), 6, "六段 cron：秒 分 时 日 月 周");
    let [second, minutes, hour, day, month, weekday] = fields.as_slice() else {
        unreachable!("字段数已校验");
    };
    // 固定的秒偏移不改变间隔：桥接就排在 :00:30 / :30:30。
    assert!(
        second.parse::<u64>().is_ok(),
        "秒字段应是固定的单个值，实际为 {second}"
    );
    assert!(
        [*hour, *day, *month, *weekday]
            .iter()
            .all(|field| *field == "*"),
        "周期计算只支持每小时、每天、每月、每周都触发的排程"
    );
    // `*/N` 表示每 N 分钟触发一次。
    if let Some(step) = minutes.strip_prefix("*/") {
        return step.parse::<u64>().expect("步长应是数字") * 60_000;
    }
    let mut minutes = minutes
        .split(',')
        .map(|minute| minute.parse::<u64>().expect("分钟字段应是数字列表"))
        .collect::<Vec<_>>();
    minutes.sort_unstable();
    assert!(!minutes.is_empty(), "分钟列表非空");
    // 相邻两次触发的最小间隔就是周期；小时边界的间隔要跨圈：
    // :57 到下一小时 :07 是 10 分钟，不是 50 分钟。
    let mut gap = 60 + minutes[0] - minutes[minutes.len() - 1];
    for pair in minutes.windows(2) {
        gap = gap.min(pair[1] - pair[0]);
    }
    gap * 60_000
}

/// 健康作业周期是 TTL 不变量的另一半，必须与 `config/scheduler.yaml` 的实际排程一致。
///
/// 两处口径漂移时，不变量校验会用一个周期去检查另一个周期的证据，看起来「配置合法」
/// 而候选仍然空窗；这条用例读真实调度文件，排程改了而常量没改就直接失败。
#[test]
fn scheduler_matches_the_health_period_constant() {
    let scheduler = include_str!("../../../../config/scheduler.yaml");
    assert_eq!(
        period_ms(&schedule_of(scheduler, "precision_speed_health_measure")),
        HEALTH_PERIOD_MS
    );
    // 兜底必须周期性触发，年度占位等于长跑进程里永不预热。
    assert_eq!(
        period_ms(&schedule_of(scheduler, "precision_speed_evidence_chain")),
        10 * 60_000
    );
    for job in [
        "precision_speed_web_job",
        "precision_speed_catalog_bridge",
        "precision_speed_domain_sync",
    ] {
        assert_eq!(
            period_ms(&schedule_of(scheduler, job)),
            HEALTH_PERIOD_MS,
            "{job}"
        );
    }
}
