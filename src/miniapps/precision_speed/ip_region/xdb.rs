use std::{
    fmt,
    fs::File,
    io::{self, Read, Write},
    net::IpAddr,
    path::Path,
};

use ip2region::{CachePolicy, Searcher};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use super::{RegionHint, mainland_hint};

const IPV4_NAME: &str = "ip2region_v4.xdb";
const IPV6_NAME: &str = "ip2region_v6.xdb";
const HEADER_LEN: usize = 256;
const VECTOR_LEN: usize = 512 * 1024;
const MAX_FILE_LEN: u64 = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct XdbChecksums {
    pub ipv4: [u8; 32],
    pub ipv6: [u8; 32],
}

pub const COMMUNITY_V3_19_0: XdbChecksums = XdbChecksums {
    ipv4: [
        0xa1, 0x2a, 0xd5, 0xac, 0xa1, 0x27, 0x7d, 0x67, 0xe5, 0x25, 0xef, 0xcd, 0xa5, 0x31, 0xa2,
        0x0c, 0xc0, 0xd6, 0x54, 0xff, 0x4f, 0x08, 0x71, 0x50, 0xd4, 0x5b, 0xc1, 0x7f, 0xca, 0x4b,
        0xc2, 0x60,
    ],
    ipv6: [
        0x93, 0x9f, 0x6b, 0x46, 0xbd, 0x2b, 0x8b, 0xec, 0x3c, 0xf7, 0xc5, 0xce, 0xb8, 0xba, 0x78,
        0x22, 0x66, 0xae, 0x9b, 0x1f, 0x35, 0xb5, 0xba, 0x79, 0x16, 0x70, 0x0d, 0xec, 0x0b, 0x75,
        0x06, 0xed,
    ],
};

#[derive(Debug)]
pub enum LoadError {
    Io(io::Error),
    Checksum(&'static str),
    Format(&'static str),
    Busy,
    Worker,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "XDB I/O: {err}"),
            Self::Checksum(file) => write!(f, "XDB SHA-256 mismatch: {file}"),
            Self::Format(file) => write!(f, "invalid XDB format: {file}"),
            Self::Busy => f.write_str("XDB reload already in progress"),
            Self::Worker => f.write_str("XDB reload worker unavailable"),
        }
    }
}

impl std::error::Error for LoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for LoadError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

pub(super) struct XdbPair {
    ipv4: Searcher,
    ipv6: Searcher,
    _snapshot_dir: TempDir,
}

impl XdbPair {
    pub(super) fn load(directory: &Path, checksums: XdbChecksums) -> Result<Self, LoadError> {
        // 上游客户端每次读取都会重开路径。使用私有副本，防止源文件更新后缓存索引指向另一版数据。
        let snapshot_dir = tempfile::Builder::new()
            .prefix("precision-speed-xdb-")
            .tempdir()?;
        let ipv4 = load_searcher(directory, snapshot_dir.path(), IPV4_NAME, 4, checksums.ipv4)?;
        let ipv6 = load_searcher(directory, snapshot_dir.path(), IPV6_NAME, 6, checksums.ipv6)?;
        Ok(Self {
            ipv4,
            ipv6,
            _snapshot_dir: snapshot_dir,
        })
    }

    pub(super) fn search(&self, ip: IpAddr) -> Option<RegionHint> {
        let result = match ip.to_canonical() {
            IpAddr::V4(ip) => self.ipv4.search(ip),
            IpAddr::V6(ip) => self.ipv6.search(ip),
        };
        mainland_hint(&result.ok()?)
    }
}

fn load_searcher(
    directory: &Path,
    snapshot: &Path,
    name: &'static str,
    family: u16,
    expected: [u8; 32],
) -> Result<Searcher, LoadError> {
    let source = directory.join(name);
    if !source.metadata()?.is_file() {
        return Err(LoadError::Format(name));
    }
    let mut input = File::open(source)?;
    let file_len = input.metadata()?.len();
    if file_len > MAX_FILE_LEN || file_len <= (HEADER_LEN + VECTOR_LEN) as u64 {
        return Err(LoadError::Format(name));
    }
    let destination = snapshot.join(name);
    let mut output = File::create_new(&destination)?;
    let mut hash = Sha256::new();
    let mut header = [0u8; HEADER_LEN];
    input.read_exact(&mut header)?;
    hash.update(header);
    output.write_all(&header)?;
    let mut buf = vec![0u8; 128 * 1024];
    let mut input = input.take(file_len - HEADER_LEN as u64 + 1);
    let mut copied = HEADER_LEN as u64;
    loop {
        let count = input.read(&mut buf)?;
        if count == 0 {
            break;
        }
        copied += count as u64;
        hash.update(&buf[..count]);
        output.write_all(&buf[..count])?;
    }
    drop(output);
    if copied != file_len || <[u8; 32]>::from(hash.finalize()) != expected {
        return Err(LoadError::Checksum(name));
    }

    let (start, end, segment_len) =
        validate_header(&header, family, file_len as usize).ok_or(LoadError::Format(name))?;
    let path = destination
        .into_os_string()
        .into_string()
        .map_err(|_| LoadError::Format(name))?;
    let searcher =
        Searcher::new(path, CachePolicy::VectorIndex).map_err(|_| LoadError::Format(name))?;
    let vector = searcher
        .vector_index()
        .map_err(|_| LoadError::Format(name))?;
    for entry in vector.as_chunks::<8>().0 {
        let first = le_u32(entry, 0);
        let last = le_u32(entry, 4);
        if first == 0 && last == 0 {
            continue;
        }
        // 上游文件的最后一个桶可用 EOF 表示末段上界；不存在的记录会由客户端读失败并降级。
        if !(start <= first
            && first <= end
            && first <= last
            && last <= file_len as usize
            && (first - start).is_multiple_of(segment_len)
            && (last - start).is_multiple_of(segment_len))
        {
            return Err(LoadError::Format(name));
        }
    }
    Ok(searcher)
}

fn validate_header(
    header: &[u8; HEADER_LEN],
    family: u16,
    file_len: usize,
) -> Option<(usize, usize, usize)> {
    let start = le_u32(header, 8);
    let end = le_u32(header, 12);
    let segment_len = if family == 4 { 14 } else { 38 };
    (header[0..4] == [3, 0, 1, 0]
        && u16::from_le_bytes([header[16], header[17]]) == family
        && header[18..20] == [4, 0]
        && start >= HEADER_LEN + VECTOR_LEN
        && start <= end
        && end.checked_add(segment_len) == Some(file_len)
        && (end - start).is_multiple_of(segment_len))
    .then_some((start, end, segment_len))
}

fn le_u32(bytes: &[u8], offset: usize) -> usize {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ]) as usize
}
