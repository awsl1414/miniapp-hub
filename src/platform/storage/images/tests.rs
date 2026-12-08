use image::{
    GenericImageView, ImageEncoder, Rgb, RgbImage, Rgba, RgbaImage, codecs::webp::WebPEncoder,
};

use super::*;

const LOSSY_WEBP: &[u8] =
    include_bytes!("../../../../tests/fixtures/miniapp_private_files_f1/images/lossy.webp");
const ANIMATED_WEBP: &[u8] =
    include_bytes!("../../../../tests/fixtures/miniapp_private_files_f1/images/animated.webp");
const PROGRESSIVE_JPEG: &[u8] =
    include_bytes!("../../../../tests/fixtures/miniapp_private_files_f1/images/progressive.jpg");

const EXIF_ROTATE_90: &[u8] = b"II\x2a\x00\x08\x00\x00\x00\x01\x00\x12\x01\x03\x00\x01\x00\x00\x00\x06\x00\x00\x00\x00\x00\x00\x00";
const PRIVATE_TEXT: &str = "private-metadata-f1";

fn png_input(image: &RgbaImage, exif: Option<&[u8]>) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut info = png::Info::with_size(image.width(), image.height());
    info.color_type = png::ColorType::Rgba;
    info.exif_metadata = exif.map(Into::into);
    let mut encoder = png::Encoder::with_info(&mut bytes, info).unwrap();
    encoder
        .add_text_chunk("Description".into(), PRIVATE_TEXT.into())
        .unwrap();
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(image.as_raw()).unwrap();
    writer.finish().unwrap();
    bytes
}

fn jpeg_input() -> Vec<u8> {
    let rgb = RgbImage::from_fn(96, 48, |_, y| {
        if y < 24 {
            Rgb([255, 0, 0])
        } else {
            Rgb([0, 0, 255])
        }
    });
    let mut bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut bytes, 90);
    encoder.set_exif_metadata(EXIF_ROTATE_90.to_vec()).unwrap();
    encoder
        .encode(rgb.as_raw(), 96, 48, ExtendedColorType::Rgb8)
        .unwrap();
    let mut comment = vec![0xff, 0xfe];
    comment.extend_from_slice(&((2 + PRIVATE_TEXT.len()) as u16).to_be_bytes());
    comment.extend_from_slice(PRIVATE_TEXT.as_bytes());
    bytes.splice(2..2, comment);
    bytes
}

fn webp_lossless(image: &RgbaImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    WebPEncoder::new_lossless(&mut bytes)
        .write_image(
            image.as_raw(),
            image.width(),
            image.height(),
            ExtendedColorType::Rgba8,
        )
        .unwrap();
    bytes
}

fn rgba_pattern(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        Rgba([x as u8, y as u8, 90, if y < h / 2 { 200 } else { 255 }])
    })
}

fn read_derivative(derived: &ImageDerivative, cap: usize, edge: u32) -> DynamicImage {
    assert!(!derived.as_bytes().is_empty());
    assert!(derived.as_bytes().len() <= cap);
    assert!(
        !derived
            .as_bytes()
            .windows(PRIVATE_TEXT.len())
            .any(|b| b == PRIVATE_TEXT.as_bytes())
    );
    let bytes = derived.as_bytes();
    let (decoded, orientation) = decode::image(bytes).unwrap();
    assert_eq!(orientation, image::metadata::Orientation::NoTransforms);
    assert_eq!(decoded.dimensions(), derived.dimensions());
    assert!(decoded.width().max(decoded.height()) <= edge);
    match derived.format() {
        DerivativeFormat::Png => {
            assert_eq!(derived.format().content_type(), "image/png");
            let mut current = &bytes[8..];
            while !current.is_empty() {
                let len = u32::from_be_bytes(*current.first_chunk().unwrap()) as usize;
                assert!(matches!(&current[4..8], b"IHDR" | b"IDAT" | b"IEND"));
                current = &current[len + 12..];
            }
        }
        DerivativeFormat::Jpeg => {
            assert_eq!(derived.format().content_type(), "image/jpeg");
            let mut current = &bytes[2..];
            loop {
                assert_eq!(current[0], 0xff);
                if current[1] == 0xda {
                    break;
                }
                assert!(matches!(current[1], 0xe0 | 0xc0 | 0xc4 | 0xdb));
                let len = u16::from_be_bytes([current[2], current[3]]) as usize;
                current = &current[len + 2..];
            }
        }
    }
    decoded
}

#[test]
fn actual_bytes_accept_static_jpeg_png_and_webp() {
    let png = png_input(&rgba_pattern(64, 32), None);
    let lossless = webp_lossless(&rgba_pattern(64, 32));
    for (input, format) in [
        (PROGRESSIVE_JPEG, DerivativeFormat::Jpeg),
        (png.as_slice(), DerivativeFormat::Png),
        (LOSSY_WEBP, DerivativeFormat::Jpeg),
        (lossless.as_slice(), DerivativeFormat::Png),
    ] {
        let result = sanitize(input).unwrap();
        assert_eq!(result.full.format(), format);
        assert_eq!(result.full.dimensions(), (64, 32));
        read_derivative(&result.full, MAX_FULL_BYTES, MAX_IMAGE_EDGE);
        read_derivative(&result.thumbnail, MAX_THUMBNAIL_BYTES, MAX_THUMBNAIL_EDGE);
    }
    assert!(matches!(
        sanitize(b"forged.jpg\nGIF89a"),
        Err(SanitizeError::UnsupportedFormat)
    ));
    assert!(matches!(
        sanitize(b"GIF89a\x01\0\x01\0"),
        Err(SanitizeError::UnsupportedFormat)
    ));
    assert!(matches!(
        sanitize(b"\xff\xd8\xffpretend.png"),
        Err(SanitizeError::Malformed)
    ));
}

#[test]
fn rotates_jpeg_pixels_and_removes_exif_and_comment() {
    let input = jpeg_input();
    let derived = sanitize(&input).unwrap();
    for (derivative, cap, edge) in [
        (&derived.full, MAX_FULL_BYTES, MAX_IMAGE_EDGE),
        (&derived.thumbnail, MAX_THUMBNAIL_BYTES, MAX_THUMBNAIL_EDGE),
    ] {
        let decoded = read_derivative(derivative, cap, edge);
        assert_eq!(decoded.dimensions(), (48, 96));
        assert!(decoded.get_pixel(8, 20).0[2] > 220);
        assert!(decoded.get_pixel(40, 20).0[0] > 220);
    }
}

#[test]
fn rotates_png_and_webp_without_retaining_metadata() {
    let rgba = rgba_pattern(80, 40);
    let png = png_input(&rgba, Some(EXIF_ROTATE_90));
    let mut webp = webp_lossless(&rgba);
    // libwebp 的扩展容器让同一合成帧携带 EXIF 和 XMP。
    let mut chunks = b"VP8X\x0a\0\0\0\x1c\0\0\0\x4f\0\0\x27\0\0".to_vec();
    chunks.extend_from_slice(&webp[12..]);
    for (name, data) in [
        (b"EXIF", EXIF_ROTATE_90),
        (b"XMP ", PRIVATE_TEXT.as_bytes()),
    ] {
        chunks.extend_from_slice(name);
        chunks.extend_from_slice(&(data.len() as u32).to_le_bytes());
        chunks.extend_from_slice(data);
        if !data.len().is_multiple_of(2) {
            chunks.push(0);
        }
    }
    webp.truncate(12);
    webp[4..8].copy_from_slice(&((chunks.len() + 4) as u32).to_le_bytes());
    webp.extend_from_slice(&chunks);
    for input in [&png, &webp] {
        let derived = sanitize(input).unwrap();
        let decoded = read_derivative(&derived.full, MAX_FULL_BYTES, MAX_IMAGE_EDGE);
        assert_eq!(decoded.dimensions(), (40, 80));
        assert_eq!(decoded.get_pixel(0, 0), rgba.get_pixel(0, 39).to_owned());
        assert_eq!(decoded.get_pixel(39, 79), rgba.get_pixel(79, 0).to_owned());
    }
}

#[test]
fn rejects_apng_and_webp_animation() {
    let mut output = Vec::new();
    let mut encoder = png::Encoder::new(&mut output, 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_animated(2, 0).unwrap();
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[0; 16]).unwrap();
    writer.write_image_data(&[10; 16]).unwrap();
    writer.finish().unwrap();
    for animated in [output.as_slice(), ANIMATED_WEBP] {
        assert!(matches!(sanitize(animated), Err(SanitizeError::Animated)));
    }
}

#[test]
fn rejects_truncated_corrupt_and_concatenated_containers() {
    let mut corrupt_crc = png_input(&rgba_pattern(2, 2), None);
    let last = corrupt_crc.len() - 1;
    corrupt_crc[last] ^= 1;
    assert!(matches!(
        sanitize(&corrupt_crc),
        Err(SanitizeError::Malformed)
    ));
    let jpeg = jpeg_input();
    let png = png_input(&rgba_pattern(64, 32), None);
    for input in [jpeg.as_slice(), png.as_slice(), LOSSY_WEBP] {
        assert!(matches!(
            sanitize(&input[..input.len() - 1]),
            Err(SanitizeError::Malformed)
        ));
        let mut concatenated = input.to_vec();
        concatenated.extend_from_slice(input);
        assert!(matches!(
            sanitize(&concatenated),
            Err(SanitizeError::Malformed)
        ));
    }
    let mut broken_entropy = jpeg;
    let sos = broken_entropy
        .windows(2)
        .position(|b| b == [0xff, 0xda])
        .unwrap();
    let skip = u16::from_be_bytes([broken_entropy[sos + 2], broken_entropy[sos + 3]]) as usize;
    broken_entropy.truncate(sos + 2 + skip);
    broken_entropy.extend_from_slice(&[0xff, 0xd9]);
    assert!(matches!(
        sanitize(&broken_entropy),
        Err(SanitizeError::Malformed)
    ));
}

#[test]
fn enforces_byte_edge_and_pixel_limits_before_decode() {
    let mut raw = vec![0; MAX_INPUT_BYTES + 1];
    assert!(matches!(sanitize(&raw), Err(SanitizeError::InputTooLarge)));
    raw.pop();
    assert!(matches!(
        sanitize(&raw),
        Err(SanitizeError::UnsupportedFormat)
    ));
    assert_eq!(check_dimensions(5000, 4000), Ok(()));
    assert_eq!(check_dimensions(8192, 1), Ok(()));
    let png = png_input(&rgba_pattern(2, 2), None);
    for (w, h) in [(8193u32, 1u32), (5000, 4001)] {
        let mut disguised_png = png.clone();
        disguised_png[16..20].copy_from_slice(&w.to_be_bytes());
        disguised_png[20..24].copy_from_slice(&h.to_be_bytes());
        assert!(matches!(
            sanitize(&disguised_png),
            Err(SanitizeError::DimensionsExceeded)
        ));
        let mut jpeg = jpeg_input();
        let sof = jpeg.windows(2).position(|b| b == [0xff, 0xc0]).unwrap();
        jpeg[sof + 5..sof + 7].copy_from_slice(&(h as u16).to_be_bytes());
        jpeg[sof + 7..sof + 9].copy_from_slice(&(w as u16).to_be_bytes());
        assert!(matches!(
            sanitize(&jpeg),
            Err(SanitizeError::DimensionsExceeded)
        ));
        let mut spoofed_canvas = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0\x3f\0\0\x1f\0\0".to_vec();
        spoofed_canvas.extend_from_slice(&LOSSY_WEBP[12..]);
        let webp_len = spoofed_canvas.len() as u32 - 8;
        spoofed_canvas[4..8].copy_from_slice(&webp_len.to_le_bytes());
        let vp8_payload = &mut spoofed_canvas[38..];
        vp8_payload[6..8].copy_from_slice(&(w as u16).to_le_bytes());
        vp8_payload[8..10].copy_from_slice(&(h as u16).to_le_bytes());
        assert!(matches!(
            sanitize(&spoofed_canvas),
            Err(SanitizeError::DimensionsExceeded)
        ));
    }
}

#[test]
fn rejects_webp_with_inconsistent_canvas_or_missing_alpha() {
    let mut bytes = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0\x40\0\0\x1f\0\0".to_vec();
    bytes.extend_from_slice(&LOSSY_WEBP[12..]);
    let len = bytes.len() as u32 - 8;
    bytes[4..8].copy_from_slice(&len.to_le_bytes());
    assert!(matches!(sanitize(&bytes), Err(SanitizeError::Malformed)));
    bytes[24] = 0x3f;
    assert!(sanitize(&bytes).is_ok());
    bytes[20] = 0x10;
    assert!(matches!(sanitize(&bytes), Err(SanitizeError::Malformed)));
}

#[test]
fn rejects_jpeg_coefficient_budget_before_decode() {
    let mut jpeg = jpeg_input();
    let sof = jpeg.windows(2).position(|b| b == [0xff, 0xc0]).unwrap();
    jpeg.splice(
        sof..sof + 19,
        [
            0xff, 0xc2, 0, 20, 8, 0x0f, 0xa0, 0x13, 0x88, 4, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0, 4,
            0x11, 0,
        ],
    );
    assert!(matches!(
        sanitize(&jpeg),
        Err(SanitizeError::DecodeBudgetExceeded)
    ));
}

#[test]
fn rejects_jpeg_work_over_budget_even_within_input_dimensions() {
    let mut jpeg = jpeg_input();
    let sos = jpeg.windows(2).position(|b| b == [0xff, 0xda]).unwrap();
    let scan_len = usize::from(u16::from_be_bytes([jpeg[sos + 2], jpeg[sos + 3]])) + 2;
    let scan_header = jpeg[sos..sos + scan_len].to_vec();
    jpeg.truncate(sos);
    for _ in 0..=framing::MAX_JPEG_SCANS {
        jpeg.extend_from_slice(&scan_header);
        jpeg.push(0);
    }
    jpeg.extend_from_slice(&[0xff, 0xd9]);
    assert!(matches!(
        sanitize(&jpeg),
        Err(SanitizeError::DecodeBudgetExceeded)
    ));
}

#[test]
fn retries_oversized_png_at_a_lower_resolution_and_keeps_thumbnail_independent() {
    let mut state = 0x1a2b_3c4du32;
    let image = RgbaImage::from_fn(1350, 1100, |_, _| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        Rgba(state.to_ne_bytes())
    });
    let input = png_input(&image, None);
    assert!(input.len() > MAX_FULL_BYTES);
    let derived = sanitize(&input).unwrap();
    assert!(derived.full.dimensions().0 < 1350);
    assert_ne!(derived.thumbnail.as_bytes(), derived.full.as_bytes());
    assert_eq!(derived.full.format(), DerivativeFormat::Png);
    read_derivative(&derived.full, MAX_FULL_BYTES, MAX_IMAGE_EDGE);
    read_derivative(&derived.thumbnail, MAX_THUMBNAIL_BYTES, MAX_THUMBNAIL_EDGE);
}

#[test]
fn retries_thumbnail_under_its_own_byte_budget() {
    let mut state = 0x1a2b_3c4du32;
    let pixels = DynamicImage::from(RgbaImage::from_fn(512, 512, |_, _| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        Rgba(state.to_ne_bytes())
    }));
    let result = sanitize(&png_input(pixels.as_rgba8().unwrap(), None)).unwrap();
    assert_eq!(result.full.dimensions(), (512, 512));
    assert_eq!(result.thumbnail.dimensions(), (256, 256));
    read_derivative(&result.thumbnail, MAX_THUMBNAIL_BYTES, MAX_THUMBNAIL_EDGE);
}

#[test]
fn does_not_return_truncated_output_or_original_after_all_attempts_fail() {
    let pixels = DynamicImage::from(rgba_pattern(8, 8));
    assert!(matches!(
        derivative(&pixels, [8, 4, 1], 12),
        Err(SanitizeError::NoUsableOutput)
    ));
    let mut writer = CappedOutput::new(4);
    writer.write_all(b"abcd").unwrap();
    assert!(writer.write_all(b"e").is_err());
    assert!(writer.exceeded);
    assert_eq!(writer.bytes, b"abcd");
}
