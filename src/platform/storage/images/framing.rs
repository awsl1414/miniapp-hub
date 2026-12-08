use super::{SanitizeError, check_dimensions};
use SanitizeError::{Animated, DecodeBudgetExceeded, Malformed};

pub(super) const MAX_JPEG_SCANS: usize = 32;
const MAX_CONTAINER_PARTS: usize = 65_536;
const JPEG_COEFFICIENT_BYTES: u64 = 128 * 1024 * 1024;

// 编解码库可接受部分容器或忽略尾字节；这里只检查容器边界和解码前的工作量，不解析像素。
pub(super) fn png(mut chunks: &[u8]) -> Result<(), SanitizeError> {
    chunks = chunks.get(8..).ok_or(Malformed)?;
    for index in 0..MAX_CONTAINER_PARTS {
        let header = chunks.first_chunk::<8>().ok_or(Malformed)?;
        let len = be_u32(header)? as usize;
        let kind = &header[4..];
        let payload = chunks.get(8..).ok_or(Malformed)?;
        let data = payload.get(..len).ok_or(Malformed)?;
        chunks = payload
            .get(len..)
            .and_then(|tail| tail.get(4..))
            .ok_or(Malformed)?;
        if index == 0 {
            if kind != b"IHDR" || len != 13 {
                return Err(Malformed);
            }
            check_dimensions(be_u32(data)?, be_u32(&data[4..])?)?;
        }
        match kind {
            b"acTL" | b"fcTL" | b"fdAT" => return Err(Animated),
            b"IEND" if len == 0 && chunks.is_empty() => return Ok(()),
            b"IEND" => return Err(Malformed),
            _ => {}
        }
    }
    Err(DecodeBudgetExceeded)
}

pub(super) fn webp(bytes: &[u8]) -> Result<(u32, u32), SanitizeError> {
    let bytes_after_header = bytes.get(8..).ok_or(Malformed)?;
    if le_u32(&bytes[4..])? as usize != bytes_after_header.len() {
        return Err(Malformed);
    }
    let mut chunks = bytes_after_header.strip_prefix(b"WEBP").ok_or(Malformed)?;
    let mut canvas = None;
    let mut frame = None;
    let mut flags = 0;
    let mut seen = 0;
    for index in 0..MAX_CONTAINER_PARTS {
        if chunks.is_empty() {
            return if flags == seen && (canvas.is_none() || canvas == frame) {
                frame.ok_or(Malformed)
            } else {
                Err(Malformed)
            };
        }
        let header = chunks.first_chunk::<8>().ok_or(Malformed)?;
        let len = le_u32(&header[4..])? as usize;
        let (data, tail) = chunks[8..].split_at_checked(len).ok_or(Malformed)?;
        chunks = if len.is_multiple_of(2) {
            tail
        } else {
            tail.strip_prefix(&[0]).ok_or(Malformed)?
        };
        match &header[..4] {
            b"ANIM" | b"ANMF" => return Err(Animated),
            b"VP8X" if index == 0 && data.len() == 10 => {
                if data[0] & 0b10 != 0 {
                    return Err(Animated);
                }
                if data[0] & 0b1100_0001 != 0 || data[1..4] != [0; 3] {
                    return Err(Malformed);
                }
                flags = data[0];
                let width = 1 + u32::from_le_bytes([data[4], data[5], data[6], 0]);
                let height = 1 + u32::from_le_bytes([data[7], data[8], data[9], 0]);
                check_dimensions(width, height)?;
                canvas = Some((width, height));
            }
            b"VP8X" => return Err(Malformed),
            b"VP8 " | b"VP8L" if frame.is_none() && (index == 0 || canvas.is_some()) => {
                // VP8X 的画布声明不能约束库内部先为 VP8 帧分配的缓冲区。
                let (width, height) = if &header[..4] == b"VP8 " {
                    let h = data.first_chunk::<10>().ok_or(Malformed)?;
                    if h[0] & 1 != 0 || h[3..6] != [0x9d, 0x01, 0x2a] {
                        return Err(Malformed);
                    }
                    (
                        u32::from(u16::from_le_bytes([h[6], h[7]]) & 0x3fff),
                        u32::from(u16::from_le_bytes([h[8], h[9]]) & 0x3fff),
                    )
                } else {
                    let packed = le_u32(data.strip_prefix(&[0x2f]).ok_or(Malformed)?)?;
                    if packed >> 29 != 0 {
                        return Err(Malformed);
                    }
                    let alpha = ((packed >> 28) as u8 & 1) << 4;
                    if seen & 0x10 != 0 {
                        return Err(Malformed);
                    }
                    if canvas.is_some() {
                        seen |= alpha;
                    }
                    (1 + (packed & 0x3fff), 1 + ((packed >> 14) & 0x3fff))
                };
                check_dimensions(width, height)?;
                frame = Some((width, height));
            }
            b"VP8 " | b"VP8L" => return Err(Malformed),
            b"ICCP" if canvas.is_some() && frame.is_none() => set_webp_flag(&mut seen, 0x20)?,
            b"ALPH" if canvas.is_some() && frame.is_none() => set_webp_flag(&mut seen, 0x10)?,
            b"EXIF" if canvas.is_some() => set_webp_flag(&mut seen, 0x08)?,
            b"XMP " if canvas.is_some() => set_webp_flag(&mut seen, 0x04)?,
            b"ICCP" | b"ALPH" | b"EXIF" | b"XMP " => return Err(Malformed),
            _ => {}
        }
    }
    Err(DecodeBudgetExceeded)
}

fn set_webp_flag(seen: &mut u8, flag: u8) -> Result<(), SanitizeError> {
    if *seen & flag != 0 {
        return Err(Malformed);
    }
    *seen |= flag;
    Ok(())
}

pub(super) fn jpeg(bytes: &[u8]) -> Result<(u32, u32, Option<&[u8]>), SanitizeError> {
    let mut rest = bytes.strip_prefix(&[0xff, 0xd8]).ok_or(Malformed)?;
    let mut frame = None;
    let mut exif = None;
    let mut scans = 0;
    let mut entropy = false;
    for _ in 0..MAX_CONTAINER_PARTS {
        let (marker, tail) = jpeg_marker(rest, entropy)?;
        rest = tail;
        entropy = false;
        match marker {
            0xd9 if rest.is_empty() && scans > 0 => {
                let (width, height) = frame.ok_or(Malformed)?;
                return Ok((width, height, exif));
            }
            0xda if frame.is_some() => {
                scans += 1;
                if scans > MAX_JPEG_SCANS {
                    return Err(DecodeBudgetExceeded);
                }
                entropy = true;
            }
            0xc0..=0xc2 if frame.is_none() => {}
            0xc4 | 0xdb | 0xdd | 0xe0..=0xef | 0xfe => {}
            _ => return Err(Malformed),
        }
        let len = usize::from(u16::from_be_bytes(
            *rest.first_chunk::<2>().ok_or(Malformed)?,
        ));
        if len < 2 {
            return Err(Malformed);
        }
        let (segment, tail) = rest.split_at_checked(len).ok_or(Malformed)?;
        rest = tail;
        if matches!(marker, 0xc0..=0xc2) {
            frame = Some(jpeg_frame(&segment[2..])?);
        } else if marker == 0xe1 && exif.is_none() {
            exif = segment[2..].strip_prefix(b"Exif\0\0");
        }
    }
    Err(DecodeBudgetExceeded)
}

fn jpeg_marker(mut bytes: &[u8], entropy: bool) -> Result<(u8, &[u8]), SanitizeError> {
    loop {
        if entropy {
            let pos = bytes
                .iter()
                .position(|&byte| byte == 0xff)
                .ok_or(Malformed)?;
            bytes = &bytes[pos..];
        }
        bytes = bytes.strip_prefix(&[0xff]).ok_or(Malformed)?;
        let pos = bytes
            .iter()
            .position(|&byte| byte != 0xff)
            .ok_or(Malformed)?;
        let marker = bytes[pos];
        bytes = &bytes[pos + 1..];
        match marker {
            0x00 | 0xd0..=0xd7 if entropy => {}
            0x00 | 0xd0..=0xd7 => return Err(Malformed),
            _ => return Ok((marker, bytes)),
        }
    }
}

fn jpeg_frame(segment: &[u8]) -> Result<(u32, u32), SanitizeError> {
    let &[precision, h0, h1, w0, w1, channels, ref rest @ ..] = segment else {
        return Err(Malformed);
    };
    if precision != 8 || !matches!(channels, 1 | 3 | 4) || rest.len() != usize::from(channels) * 3 {
        return Err(Malformed);
    }
    let width = u32::from(u16::from_be_bytes([w0, w1]));
    let height = u32::from(u16::from_be_bytes([h0, h1]));
    check_dimensions(width, height)?;
    let (mut max_h, mut max_v, mut blocks) = (0, 0, 0);
    for channel in rest.as_chunks::<3>().0 {
        let (h, v) = (u32::from(channel[1] >> 4), u32::from(channel[1] & 15));
        if !(1..=4).contains(&h) || !(1..=4).contains(&v) {
            return Err(Malformed);
        }
        max_h = max_h.max(h);
        max_v = max_v.max(v);
        blocks += h * v;
    }
    if blocks > 10 {
        return Err(Malformed);
    }
    // 渐进或非交织扫描会保留 MCU 对齐后所有分量的 i16 系数。
    let coefficients = u64::from(width.div_ceil(8 * max_h))
        * u64::from(height.div_ceil(8 * max_v))
        * u64::from(blocks)
        * 64;
    if coefficients * 2 > JPEG_COEFFICIENT_BYTES {
        return Err(DecodeBudgetExceeded);
    }
    Ok((width, height))
}

fn be_u32(bytes: &[u8]) -> Result<u32, SanitizeError> {
    Ok(u32::from_be_bytes(*bytes.first_chunk().ok_or(Malformed)?))
}

fn le_u32(bytes: &[u8]) -> Result<u32, SanitizeError> {
    Ok(u32::from_le_bytes(*bytes.first_chunk().ok_or(Malformed)?))
}
