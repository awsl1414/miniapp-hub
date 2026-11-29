use std::{
    error::Error,
    fmt,
    io::{self, Write},
};

use image::{DynamicImage, ExtendedColorType, codecs::jpeg::JpegEncoder};

#[path = "images/decode.rs"]
mod decode;
#[path = "images/framing.rs"]
mod framing;
#[cfg(test)]
#[path = "images/tests.rs"]
mod tests;

pub const MAX_INPUT_BYTES: usize = 20_000_000;
pub const MAX_IMAGE_EDGE: u32 = 8192;
pub const MAX_IMAGE_PIXELS: u64 = 20_000_000;
pub const MAX_FULL_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_THUMBNAIL_EDGE: u32 = 512;
pub const MAX_THUMBNAIL_BYTES: usize = 512 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SanitizeError {
    InputTooLarge,
    UnsupportedFormat,
    Animated,
    Malformed,
    DimensionsExceeded,
    DecodeBudgetExceeded,
    NoUsableOutput,
}

impl fmt::Display for SanitizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InputTooLarge => "输入超出字节上限",
            Self::UnsupportedFormat => "不支持此图片格式",
            Self::Animated => "不接受动画图片",
            Self::Malformed => "图片无法完整解码",
            Self::DimensionsExceeded => "图片超出边长或像素上限",
            Self::DecodeBudgetExceeded => "图片超出解码预算",
            Self::NoUsableOutput => "无法生成符合上限的净化派生物",
        })
    }
}

impl Error for SanitizeError {}

#[derive(Clone, Copy, serde::Deserialize, utoipa::ToSchema)]
#[repr(i16)]
pub(crate) enum InputFormat {
    #[serde(rename = "image/jpeg")]
    Jpeg = 1,
    #[serde(rename = "image/png")]
    Png = 2,
    #[serde(rename = "image/webp")]
    Webp = 3,
}

impl InputFormat {
    pub fn matches(self, bytes: &[u8]) -> bool {
        match self {
            Self::Jpeg => bytes.starts_with(&[0xff, 0xd8, 0xff]),
            Self::Png => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            Self::Webp => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DerivativeFormat {
    Jpeg,
    Png,
}

impl DerivativeFormat {
    pub const fn content_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
        }
    }
}

pub struct ImageDerivative {
    bytes: Vec<u8>,
    format: DerivativeFormat,
    dimensions: (u32, u32),
}

impl ImageDerivative {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub const fn format(&self) -> DerivativeFormat {
        self.format
    }

    pub const fn dimensions(&self) -> (u32, u32) {
        self.dimensions
    }
}

pub struct SanitizedImages {
    pub full: ImageDerivative,
    pub thumbnail: ImageDerivative,
}

/// 调用方应先对同一暂存代次限流取字节，再在有并发上限的阻塞工作池调用；此函数不持有对象或数据库锁。
pub fn sanitize(bytes: &[u8]) -> Result<SanitizedImages, SanitizeError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(SanitizeError::InputTooLarge);
    }
    let (mut pixels, orientation) = decode::image(bytes)?;
    pixels.apply_orientation(orientation);

    let full = derivative(&pixels, [MAX_IMAGE_EDGE, 2560, 1280, 1024], MAX_FULL_BYTES)?;
    let thumbnail = derivative(&pixels, [MAX_THUMBNAIL_EDGE, 256], MAX_THUMBNAIL_BYTES)?;
    Ok(SanitizedImages { full, thumbnail })
}

fn check_dimensions(width: u32, height: u32) -> Result<(), SanitizeError> {
    if width == 0 || height == 0 {
        return Err(SanitizeError::Malformed);
    }
    if width > MAX_IMAGE_EDGE
        || height > MAX_IMAGE_EDGE
        || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS
    {
        return Err(SanitizeError::DimensionsExceeded);
    }
    Ok(())
}

fn derivative(
    pixels: &DynamicImage,
    edges: impl IntoIterator<Item = u32>,
    cap: usize,
) -> Result<ImageDerivative, SanitizeError> {
    let edge = pixels.width().max(pixels.height());
    let mut previous = None;
    for target in edges {
        let target = target.min(edge);
        if previous == Some(target) {
            continue;
        }
        previous = Some(target);
        let resized;
        let candidate = if target < edge {
            resized = pixels.thumbnail(target, target);
            &resized
        } else {
            pixels
        };
        if let Some(image) = encode(candidate, cap)? {
            return Ok(image);
        }
    }
    Err(SanitizeError::NoUsableOutput)
}

fn encode(pixels: &DynamicImage, cap: usize) -> Result<Option<ImageDerivative>, SanitizeError> {
    let mut out = CappedOutput::new(cap);
    let (width, height) = (pixels.width(), pixels.height());
    // 保留透明通道，避免为通过大小限制而改变透明区域的显示语义。
    let (format, encoded) = match pixels {
        DynamicImage::ImageRgba8(rgba) => (
            DerivativeFormat::Png,
            encode_png(&mut out, rgba.as_raw(), width, height),
        ),
        DynamicImage::ImageRgb8(rgb) => (
            DerivativeFormat::Jpeg,
            JpegEncoder::new_with_quality(&mut out, 85)
                .encode(rgb.as_raw(), width, height, ExtendedColorType::Rgb8)
                .map_err(|_| ()),
        ),
        _ => return Err(SanitizeError::NoUsableOutput),
    };
    match (encoded, out.exceeded) {
        (_, true) => Ok(None),
        (Err(()), false) => Err(SanitizeError::NoUsableOutput),
        (Ok(()), false) => Ok(Some(ImageDerivative {
            bytes: out.bytes,
            format,
            dimensions: (width, height),
        })),
    }
}

fn encode_png(out: &mut CappedOutput, rgba: &[u8], width: u32, height: u32) -> Result<(), ()> {
    // 非流式 PNG 编码会先在内部缓冲整张压缩图，绕开输出写入器的字节预算。
    let mut encoder = png::Encoder::new(out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|_| ())?;
    let mut stream = writer.stream_writer().map_err(|_| ())?;
    stream.write_all(rgba).map_err(|_| ())?;
    stream.finish().map_err(|_| ())?;
    writer.finish().map_err(|_| ())
}

struct CappedOutput {
    bytes: Vec<u8>,
    cap: usize,
    exceeded: bool,
}

impl CappedOutput {
    fn new(cap: usize) -> Self {
        Self {
            bytes: Vec::new(),
            cap,
            exceeded: false,
        }
    }
}

impl Write for CappedOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let len = self.bytes.len() + bytes.len();
        if self.exceeded || len > self.cap {
            self.exceeded = true;
            return Err(io::Error::other("派生物超出字节上限"));
        }
        if len > self.bytes.capacity() {
            let capacity = self
                .bytes
                .capacity()
                .saturating_mul(2)
                .max(len)
                .min(self.cap);
            self.bytes.reserve_exact(capacity - self.bytes.len());
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
