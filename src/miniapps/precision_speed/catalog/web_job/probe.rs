//! 节点传输探测：TLS、`/hello` 延迟、`/download` 存活标记与 WSS 101 握手。
//!
//! 这些证据只说明节点端口可用和证书可信。真实上下行吞吐走未逆向的
//! WebSocket 协议，`/download` 恒回八字节存活标记，因此本模块不产出
//! 吞吐样本，也不构造双向完成证据。

use std::time::Duration;

use rustls::{RootCertStore, pki_types::ServerName};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::TcpStream,
    time::{Instant, timeout},
};
use tokio_rustls::TlsConnector;

use super::node::Member;

const MAX_HEAD_BYTES: usize = 4 * 1024;
const MAX_BODY_BYTES: usize = 1024;
const DOWNLOAD_MARKER_BYTES: usize = 8;
const WEBSOCKET_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProbeState {
    TlsFailed,
    HelloFailed,
    DownloadMarkerMismatch,
    SocketFailed,
    HandshakeOk,
}

impl ProbeState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::TlsFailed => "tls-failed",
            Self::HelloFailed => "hello-failed",
            Self::DownloadMarkerMismatch => "download-marker-mismatch",
            Self::SocketFailed => "socket-failed",
            Self::HandshakeOk => "handshake-ok",
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct ProbeOutcome {
    pub state: ProbeState,
    pub tls_protocol: Option<&'static str>,
    pub hello_ms: Option<u64>,
    pub marker_bytes: Option<i32>,
}

impl ProbeOutcome {
    fn failed(state: ProbeState, tls_protocol: Option<&'static str>) -> Self {
        Self {
            state,
            tls_protocol,
            hello_ms: None,
            marker_bytes: None,
        }
    }
}

/// 只接受目录里已经符合 HTTPS/WSS 形状的节点端点。
pub(crate) struct ProbeTarget {
    host: String,
    port: u16,
    hello_path: String,
    download_path: String,
    socket_path: String,
}

impl ProbeTarget {
    pub(crate) fn from_member(member: &Member) -> Option<Self> {
        let host = member.host.rsplit_once(':')?.0.to_owned();
        let port: u16 = member.host.rsplit_once(':')?.1.parse().ok()?;
        let path = |raw: &str| {
            let url = url::Url::parse(raw).ok()?;
            Some(match url.query() {
                Some(query) => format!("{}?{query}", url.path()),
                None => url.path().to_owned(),
            })
        };
        Some(Self {
            hello_path: path(&member.ping_url)?,
            download_path: path(&member.download_url)?,
            socket_path: path(&member.socket_url)?,
            host,
            port,
        })
    }

    fn authority(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    #[cfg(test)]
    pub(super) fn authority_for_test(&self) -> String {
        self.authority()
    }

    #[cfg(test)]
    pub(super) fn set_host_for_test(&mut self, host: &str) {
        host.clone_into(&mut self.host);
    }
}

/// 探测传输口。测试用本机 TLS 服务与合成实现覆盖各失败分支。
#[async_trait::async_trait]
pub(crate) trait Probe: Send + Sync {
    async fn probe(&self, target: &ProbeTarget) -> ProbeOutcome;
}

pub(crate) struct TlsProbe {
    connector: TlsConnector,
    timeout: Duration,
}

impl TlsProbe {
    pub(crate) fn new(timeout: Duration) -> Result<Self, ClientError> {
        // 节点证书由系统信任库内的商业 CA 签发，内置 Mozilla 根集不含这些 CA。
        let roots = super::super::tls_roots::system_roots().map_err(|_| ClientError)?;
        Self::build(timeout, roots)
    }

    /// 受控验证用固定夹具 CA 替换系统根，其余握手与校验路径相同。
    #[cfg(test)]
    pub(crate) fn with_roots(timeout: Duration, roots: RootCertStore) -> Result<Self, ClientError> {
        Self::build(timeout, roots)
    }

    /// 用一段平台信任库内容构造探测端：PEM 格式与系统 CA 包相同，
    /// 用来证明「不在 Mozilla 根集内的 CA 只要进入信任库就能被接受」。
    #[cfg(test)]
    pub(crate) fn with_native_certs(timeout: Duration, ca_pem: &[u8]) -> Result<Self, ClientError> {
        let roots =
            super::super::tls_roots::root_store_from_pem(ca_pem).map_err(|_| ClientError)?;
        Self::build(timeout, roots)
    }

    fn build(timeout: Duration, roots: RootCertStore) -> Result<Self, ClientError> {
        let provider = rustls::crypto::aws_lc_rs::default_provider();
        let config = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(provider))
            .with_safe_default_protocol_versions()
            .map_err(|_| ClientError)?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Self {
            connector: TlsConnector::from(std::sync::Arc::new(config)),
            timeout,
        })
    }

    async fn dial(
        &self,
        target: &ProbeTarget,
    ) -> Option<tokio_rustls::client::TlsStream<TcpStream>> {
        let stream = timeout(
            self.timeout,
            TcpStream::connect((target.host.as_str(), target.port)),
        )
        .await
        .ok()?
        .ok()?;
        let _ = stream.set_nodelay(true);
        let name = ServerName::try_from(target.host.clone()).ok()?;
        timeout(self.timeout, self.connector.connect(name, stream))
            .await
            .ok()?
            .ok()
    }

    /// 建立连接后读一次响应；计时只覆盖请求往返，不含 TCP 与 TLS 握手。
    async fn round_trip(
        &self,
        stream: &mut tokio_rustls::client::TlsStream<TcpStream>,
        target: &ProbeTarget,
        path: &str,
        extra: &str,
    ) -> Option<(u16, Vec<(String, String)>, Vec<u8>, u64)> {
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {}\r\nUser-Agent: miniapp-hub-node-probe\r\n\
             Connection: close\r\nAccept: */*\r\n{extra}\r\n",
            target.authority()
        );
        let started = Instant::now();
        timeout(self.timeout, stream.write_all(request.as_bytes()))
            .await
            .ok()?
            .ok()?;
        let head = timeout(self.timeout, read_head(stream)).await.ok()??;
        let elapsed = u64::try_from(started.elapsed().as_millis()).ok()?;
        let (status, headers) = parse_head(&head)?;
        let body = timeout(self.timeout, read_body(stream, &headers))
            .await
            .ok()??;
        Some((status, headers, body, elapsed))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("精确测速节点探测客户端初始化失败")]
pub(crate) struct ClientError;

#[async_trait::async_trait]
impl Probe for TlsProbe {
    async fn probe(&self, target: &ProbeTarget) -> ProbeOutcome {
        let Some(mut stream) = self.dial(target).await else {
            return ProbeOutcome::failed(ProbeState::TlsFailed, None);
        };
        let protocol = stream
            .get_ref()
            .1
            .protocol_version()
            .and_then(protocol_name);
        // rustls 只会协商 TLS 1.2 及以上；显式记录版本，缺版本无法证明遂判 TLS 失败。
        let Some(protocol) = protocol else {
            return ProbeOutcome::failed(ProbeState::TlsFailed, None);
        };
        let Some((status, _headers, _body, hello_ms)) = self
            .round_trip(&mut stream, target, &target.hello_path, "")
            .await
        else {
            return ProbeOutcome::failed(ProbeState::HelloFailed, Some(protocol));
        };
        if !(200..300).contains(&status) {
            return ProbeOutcome::failed(ProbeState::HelloFailed, Some(protocol));
        }
        drop(stream);
        let Some(mut stream) = self.dial(target).await else {
            return ProbeOutcome::failed(ProbeState::TlsFailed, Some(protocol));
        };
        let Some((status, _headers, body, _elapsed)) = self
            .round_trip(&mut stream, target, &target.download_path, "")
            .await
        else {
            return ProbeOutcome::failed(ProbeState::DownloadMarkerMismatch, Some(protocol));
        };
        let marker_bytes = i32::try_from(body.len()).unwrap_or(i32::MAX);
        if !(200..300).contains(&status) || body.len() != DOWNLOAD_MARKER_BYTES {
            return ProbeOutcome {
                state: ProbeState::DownloadMarkerMismatch,
                tls_protocol: Some(protocol),
                hello_ms: Some(hello_ms),
                marker_bytes: Some(marker_bytes),
            };
        }
        drop(stream);
        let socket_ok = self.socket_upgrade(target).await;
        ProbeOutcome {
            state: if socket_ok {
                ProbeState::HandshakeOk
            } else {
                ProbeState::SocketFailed
            },
            tls_protocol: Some(protocol),
            hello_ms: Some(hello_ms),
            marker_bytes: Some(marker_bytes),
        }
    }
}

impl TlsProbe {
    /// 只核对 101 与 `Sec-WebSocket-Accept`：升级成功不代表上下行可测。
    async fn socket_upgrade(&self, target: &ProbeTarget) -> bool {
        let Some(mut stream) = self.dial(target).await else {
            return false;
        };
        let key = "bWluaWFwcC1odWItcHJvYmU=";
        let extra = format!(
            "Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
             Sec-WebSocket-Key: {key}\r\n"
        );
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: miniapp-hub-node-probe\r\n{extra}\r\n",
            target.socket_path,
            target.authority()
        );
        if timeout(self.timeout, stream.write_all(request.as_bytes()))
            .await
            .ok()
            .and_then(Result::ok)
            .is_none()
        {
            return false;
        }
        let Some(head) = timeout(self.timeout, read_head(&mut stream))
            .await
            .ok()
            .flatten()
        else {
            return false;
        };
        let Some((status, headers)) = parse_head(&head) else {
            return false;
        };
        status == 101
            && headers.iter().any(|(name, value)| {
                name == "sec-websocket-accept" && value.trim() == expected_accept(key)
            })
    }
}

fn protocol_name(version: rustls::ProtocolVersion) -> Option<&'static str> {
    match version {
        rustls::ProtocolVersion::TLSv1_2 => Some("tls1.2"),
        rustls::ProtocolVersion::TLSv1_3 => Some("tls1.3"),
        _ => None,
    }
}

async fn read_head(stream: &mut tokio_rustls::client::TlsStream<TcpStream>) -> Option<Vec<u8>> {
    let mut buffer = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    while buffer.len() < MAX_HEAD_BYTES {
        let read = stream.read(&mut byte).await.ok()?;
        if read == 0 {
            return None;
        }
        buffer.push(byte[0]);
        if buffer.ends_with(b"\r\n\r\n") {
            return Some(buffer);
        }
    }
    None
}

async fn read_body(
    stream: &mut tokio_rustls::client::TlsStream<TcpStream>,
    headers: &[(String, String)],
) -> Option<Vec<u8>> {
    let length = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .map(|(_, value)| value.trim().parse::<usize>())
        .transpose()
        .ok()?
        .unwrap_or(0);
    if length > MAX_BODY_BYTES {
        return None;
    }
    let mut body = vec![0u8; length];
    let mut filled = 0;
    while filled < length {
        let read = stream.read(&mut body[filled..]).await.ok()?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    body.truncate(filled);
    Some(body)
}

fn parse_head(head: &[u8]) -> Option<(u16, Vec<(String, String)>)> {
    let text = std::str::from_utf8(head).ok()?;
    let mut lines = text.split("\r\n");
    let status = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
    let headers = lines
        .filter(|line| !line.is_empty())
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        })
        .collect();
    Some((status, headers))
}

pub(super) fn expected_accept(key: &str) -> String {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    STANDARD.encode(sha1(format!("{key}{WEBSOCKET_GUID}").as_bytes()))
}

/// RFC 6455 的接受值只用到 SHA-1；为一个固定用途引入摘要依赖不划算。
fn sha1(message: &[u8]) -> [u8; 20] {
    let mut state: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let mut data = message.to_vec();
    let bit_len = (message.len() as u64) * 8;
    data.push(0x80);
    while data.len() % 64 != 56 {
        data.push(0);
    }
    data.extend_from_slice(&bit_len.to_be_bytes());
    for block in data.as_chunks::<64>().0 {
        let mut words = [0u32; 80];
        for (index, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            words[index] = u32::from_be_bytes(*chunk);
        }
        for index in 16..80 {
            words[index] =
                (words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16])
                    .rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) =
            (state[0], state[1], state[2], state[3], state[4]);
        for (index, word) in words.iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (index, value) in state.iter().enumerate() {
        out[index * 4..index * 4 + 4].copy_from_slice(&value.to_be_bytes());
    }
    out
}
