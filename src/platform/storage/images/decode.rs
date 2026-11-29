use std::io::Cursor;

use image::{
    DynamicImage, GrayImage, ImageDecoder, RgbImage, RgbaImage, codecs::webp::WebPDecoder,
    metadata::Orientation,
};
use turbojpeg::{Colorspace, Decompressor, Image, PixelFormat};

use super::{SanitizeError, framing};
use SanitizeError::{DecodeBudgetExceeded, Malformed};

const PNG_SCRATCH_BYTES: usize = 32 * 1024 * 1024;

pub(super) fn image(bytes: &[u8]) -> Result<(DynamicImage, Orientation), SanitizeError> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        jpeg(bytes)
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(bytes)
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        webp(bytes)
    } else {
        Err(SanitizeError::UnsupportedFormat)
    }
}
fn jpeg(bytes: &[u8]) -> Result<(DynamicImage, Orientation), SanitizeError> {
    let (width, height, exif) = framing::jpeg(bytes)?;
    // image 的 JPEG 解码器会容错填充提前结束的扫描；TurboJPEG 将解码告警也作为失败返回。
    let mut decoder = Decompressor::new().map_err(|_| Malformed)?;
    decoder
        .set_scan_limit(framing::MAX_JPEG_SCANS as u32)
        .map_err(|_| Malformed)?;
    let info = decoder.read_header(bytes).map_err(|_| Malformed)?;
    if (info.width, info.height) != (width as usize, height as usize) {
        return Err(Malformed);
    }
    let format = match info.colorspace {
        Colorspace::CMYK | Colorspace::YCCK => PixelFormat::CMYK,
        _ => PixelFormat::RGB,
    };
    let pitch = info.width * format.size();
    let mut raw = vec![0; pitch * info.height];
    decoder
        .decompress(
            bytes,
            Image {
                pixels: raw.as_mut_slice(),
                width: info.width,
                pitch,
                height: info.height,
                format,
            },
        )
        .map_err(|_| Malformed)?;
    if format == PixelFormat::CMYK {
        // TurboJPEG 输出反相 CMYK；派生物不携带输入 ICC，使用设备无关的固定近似。
        let pixels = raw
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|cmyk| {
                let k = u16::from(cmyk[3]);
                [cmyk[0], cmyk[1], cmyk[2]]
                    .map(|channel| ((u16::from(channel) * k + 127) / 255) as u8)
            })
            .collect();
        raw = pixels;
    }
    let pixels = RgbImage::from_raw(width, height, raw).ok_or(Malformed)?;
    Ok((DynamicImage::from(pixels), orientation(exif)))
}

fn png(bytes: &[u8]) -> Result<(DynamicImage, Orientation), SanitizeError> {
    framing::png(bytes)?;
    let mut options = png::DecodeOptions::default();
    options.set_ignore_checksums(false);
    options.set_skip_ancillary_crc_failures(false);
    // 显示方向只依赖 EXIF，不为会被丢弃的压缩文本和 ICC 分配解压缓冲区。
    options.set_ignore_text_chunk(true);
    options.set_ignore_iccp_chunk(true);
    let mut decoder = png::Decoder::new_with_options(Cursor::new(bytes), options);
    decoder.set_limits(png::Limits {
        bytes: PNG_SCRATCH_BYTES,
    });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(png_error)?;
    let mut raw = vec![0; reader.output_buffer_size().ok_or(DecodeBudgetExceeded)?];
    let output = reader.next_frame(&mut raw).map_err(png_error)?;
    reader.finish().map_err(png_error)?;
    let orientation = orientation(reader.info().exif_metadata.as_deref());
    let (w, h) = (output.width, output.height);
    let pixels = match output.color_type {
        png::ColorType::Rgb => RgbImage::from_raw(w, h, raw).map(DynamicImage::from),
        png::ColorType::Rgba => RgbaImage::from_raw(w, h, raw).map(DynamicImage::from),
        png::ColorType::Grayscale => GrayImage::from_raw(w, h, raw)
            .map(|img| DynamicImage::from(DynamicImage::from(img).into_rgb8())),
        png::ColorType::GrayscaleAlpha => image::GrayAlphaImage::from_raw(w, h, raw)
            .map(|img| DynamicImage::from(DynamicImage::from(img).into_rgba8())),
        png::ColorType::Indexed => None,
    };
    Ok((pixels.ok_or(Malformed)?, orientation))
}

fn webp(bytes: &[u8]) -> Result<(DynamicImage, Orientation), SanitizeError> {
    let dimensions = framing::webp(bytes)?;
    let mut decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(|_| Malformed)?;
    if decoder.has_animation() {
        return Err(SanitizeError::Animated);
    }
    if decoder.dimensions() != dimensions {
        return Err(Malformed);
    }
    let orientation = decoder.orientation().map_err(|_| Malformed)?;
    let pixels = DynamicImage::from_decoder(decoder).map_err(|_| Malformed)?;
    Ok((pixels, orientation))
}

fn orientation(exif: Option<&[u8]>) -> Orientation {
    exif.and_then(Orientation::from_exif_chunk)
        .unwrap_or(Orientation::NoTransforms)
}

fn png_error(err: png::DecodingError) -> SanitizeError {
    match err {
        png::DecodingError::LimitsExceeded => DecodeBudgetExceeded,
        _ => Malformed,
    }
}
