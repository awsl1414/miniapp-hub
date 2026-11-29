use std::{
    fmt,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use reqwest::{
    Client, StatusCode, Url,
    header::{ACCEPT_ENCODING, CONTENT_ENCODING},
};
use sea_orm::{
    DatabaseConnection,
    prelude::{DateTimeUtc, DateTimeWithTimeZone as Timestamp},
};
use serde::Deserialize;
use tokio::sync::{Semaphore, oneshot};

use super::{Catalog, CatalogError, CatalogHead, SnapshotVersion, SyncSnapshot, parse_csv};

const REPOSITORY: &str = "spiritLHLS/speedtest.cn-CN-ID";
const FILENAME: &str = "CN.csv";
const API_HOST: &str = "api.github.com";
const RAW_HOST: &str = "raw.githubusercontent.com";
const MAIN_REF: &str = "refs/heads/main";
const MAX_REF_BYTES: usize = 8 * 1024;
pub(super) const MAX_BYTES: usize = 256 * 1024;
const FETCH_TIMEOUT: Duration = Duration::from_secs(8);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const IMPORT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub enum SyncError {
    InvalidSourceRef,
    InvalidRefResponse,
    ContentEncoding,
    InvalidFile,
    File(io::Error),
    Client,
    Transport,
    Timeout,
    Status(StatusCode),
    TooLarge,
    InvalidCsv,
    Catalog(CatalogError),
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSourceRef => f.write_str("上游引用须为完整的小写 Git 提交 SHA"),
            Self::InvalidRefResponse => f.write_str("上游 main 引用未返回有效提交"),
            Self::ContentEncoding => f.write_str("目录来源返回了非原始字节编码"),
            Self::InvalidFile => f.write_str("补导须读取本地常规文件"),
            Self::File(_) => f.write_str("读取补导文件失败"),
            Self::Client => f.write_str("无法初始化目录下载客户端"),
            Self::Transport => f.write_str("目录下载连接或响应中断"),
            Self::Timeout => f.write_str("目录获取超时"),
            Self::Status(status) => write!(f, "目录下载返回非预期状态：{status}"),
            Self::TooLarge => f.write_str("目录超过字节数或记录数上限"),
            Self::InvalidCsv => f.write_str("目录 CSV 格式无效"),
            Self::Catalog(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SyncError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::File(error) => Some(error),
            Self::Catalog(error) => Some(error),
            _ => None,
        }
    }
}

impl From<CatalogError> for SyncError {
    fn from(error: CatalogError) -> Self {
        Self::Catalog(error)
    }
}

pub struct UpstreamRevision(String);

impl std::str::FromStr for UpstreamRevision {
    type Err = SyncError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.len() == 40
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && value.bytes().any(|b| b != b'0')
        {
            Ok(Self(value.to_owned()))
        } else {
            Err(SyncError::InvalidSourceRef)
        }
    }
}

impl UpstreamRevision {
    fn url(&self) -> Result<Url, SyncError> {
        Url::parse(&format!(
            "https://{RAW_HOST}/{REPOSITORY}/{}/{FILENAME}",
            self.0
        ))
        .map_err(|_| SyncError::InvalidSourceRef)
    }

    fn source_ref(&self) -> String {
        format!("{REPOSITORY}@{}:{FILENAME}", self.0)
    }
}

#[derive(Deserialize)]
struct RefResponse {
    #[serde(rename = "ref")]
    name: String,
    object: serde_json::Map<String, serde_json::Value>,
}

pub async fn sync(db: &DatabaseConnection) -> Result<CatalogHead, SyncError> {
    let api = http_client(API_HOST, true, CONNECT_TIMEOUT)?;
    let raw = http_client(RAW_HOST, true, CONNECT_TIMEOUT)?;
    let ref_url = Url::parse(&format!(
        "https://{API_HOST}/repos/{REPOSITORY}/git/ref/heads/main"
    ))
    .map_err(|_| SyncError::InvalidSourceRef)?;
    publish_from(
        db,
        fetch_main(&api, &raw, ref_url, UpstreamRevision::url, FETCH_TIMEOUT),
        now,
    )
    .await
}

async fn fetch_main(
    api: &Client,
    raw: &Client,
    ref_url: Url,
    raw_url: impl FnOnce(&UpstreamRevision) -> Result<Url, SyncError>,
    budget: Duration,
) -> Result<(UpstreamRevision, Vec<u8>), SyncError> {
    tokio::time::timeout(budget, async {
        let bytes = fetch(api, ref_url, MAX_REF_BYTES).await?;
        if !bytes.trim_ascii_start().starts_with(b"{") {
            return Err(SyncError::InvalidRefResponse);
        }
        let reference: RefResponse =
            serde_json::from_slice(&bytes).map_err(|_| SyncError::InvalidRefResponse)?;
        let property = |key| {
            reference
                .object
                .get(key)
                .and_then(serde_json::Value::as_str)
        };
        if reference.name != MAIN_REF || property("type") != Some("commit") {
            return Err(SyncError::InvalidRefResponse);
        }
        let revision = property("sha")
            .ok_or(SyncError::InvalidRefResponse)?
            .parse()
            .map_err(|_| SyncError::InvalidRefResponse)?;
        let bytes = fetch(raw, raw_url(&revision)?, MAX_BYTES).await?;
        Ok((revision, bytes))
    })
    .await
    .map_err(|_| SyncError::Timeout)?
}

pub async fn import(
    db: &DatabaseConnection,
    revision: UpstreamRevision,
    file: &Path,
) -> Result<CatalogHead, SyncError> {
    publish_from(
        db,
        async { Ok((revision, read_local(file.to_owned()).await?)) },
        now,
    )
    .await
}

pub async fn rollback(
    db: &DatabaseConnection,
    version: SnapshotVersion,
) -> Result<CatalogHead, SyncError> {
    let head = Catalog::head(db).await?;
    Ok(Catalog::rollback(db, head.revision, version).await?)
}

fn now() -> Timestamp {
    DateTimeUtc::from(SystemTime::now()).fixed_offset()
}

async fn publish_from(
    db: &DatabaseConnection,
    read: impl Future<Output = Result<(UpstreamRevision, Vec<u8>), SyncError>>,
    clock: impl FnOnce() -> Timestamp,
) -> Result<CatalogHead, SyncError> {
    let head = Catalog::head(db).await?;
    let (revision, bytes) = read.await?;
    let nodes = parse_csv::nodes(&bytes)?;
    let snapshot = SyncSnapshot::new(revision.source_ref(), &bytes, clock(), nodes)?;
    Ok(Catalog::publish(db, head.revision, snapshot).await?)
}

async fn read_local(path: PathBuf) -> Result<Vec<u8>, SyncError> {
    static READER: Semaphore = Semaphore::const_new(1);
    tokio::time::timeout(IMPORT_TIMEOUT, async {
        let permit = READER.acquire().await.map_err(|_| SyncError::InvalidFile)?;
        let (send, read) = oneshot::channel();
        // 文件系统阻塞不可取消；独立线程避免任务超时后 CLI 退出又被运行时等待卡住。
        std::thread::Builder::new()
            .name("precision-speed-import".into())
            .spawn(move || {
                let _permit = permit;
                let _ = send.send(read_file(&path));
            })
            .map_err(SyncError::File)?;
        read.await.map_err(|_| SyncError::InvalidFile)?
    })
    .await
    .map_err(|_| SyncError::Timeout)?
}

fn read_file(path: &Path) -> Result<Vec<u8>, SyncError> {
    if !path.metadata().map_err(SyncError::File)?.is_file() {
        return Err(SyncError::InvalidFile);
    }
    let file = File::open(path).map_err(SyncError::File)?;
    let metadata = file.metadata().map_err(SyncError::File)?;
    if !metadata.is_file() {
        return Err(SyncError::InvalidFile);
    }
    if metadata.len() > MAX_BYTES as u64 {
        return Err(SyncError::TooLarge);
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(SyncError::File)?;
    if bytes.len() > MAX_BYTES {
        return Err(SyncError::TooLarge);
    }
    Ok(bytes)
}

fn http_client(
    host: &str,
    https_only: bool,
    connect_timeout: Duration,
) -> Result<Client, SyncError> {
    Client::builder()
        .tls_backend_rustls()
        .https_only(https_only)
        .http1_only()
        .no_proxy()
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("miniapp-hub/precision-speed-catalog")
        .connect_timeout(connect_timeout)
        .retry(
            reqwest::retry::for_host(host.to_owned())
                .no_budget()
                .max_retries_per_request(1)
                .classify_fn(|exchange| {
                    if matches!(
                        exchange.status(),
                        Some(
                            StatusCode::BAD_GATEWAY
                                | StatusCode::SERVICE_UNAVAILABLE
                                | StatusCode::GATEWAY_TIMEOUT
                        )
                    ) {
                        exchange.retryable()
                    } else {
                        exchange.success()
                    }
                }),
        )
        .build()
        .map_err(|_| SyncError::Client)
}

async fn fetch(client: &Client, url: Url, max_bytes: usize) -> Result<Vec<u8>, SyncError> {
    let mut response = client
        .get(url)
        .header(ACCEPT_ENCODING, "identity")
        .send()
        .await
        .map_err(|_| SyncError::Transport)?;
    if response.status() != StatusCode::OK {
        return Err(SyncError::Status(response.status()));
    }
    if response
        .headers()
        .get_all(CONTENT_ENCODING)
        .iter()
        .any(|value| value != "identity")
    {
        return Err(SyncError::ContentEncoding);
    }
    if response
        .content_length()
        .is_some_and(|length| length > max_bytes as u64)
    {
        return Err(SyncError::TooLarge);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| SyncError::Transport)? {
        if chunk.len() > max_bytes - bytes.len() {
            return Err(SyncError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[cfg(test)]
#[path = "sync_http_tests.rs"]
mod tests;
