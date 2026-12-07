use std::sync::atomic::{AtomicUsize, Ordering};

use axum::{
    body::{BodyDataStream, Bytes},
    extract::Request,
    http::{HeaderMap, StatusCode, header},
};
use futures_util::StreamExt;
use multer::{Constraints, Multipart, SizeLimit};
use sea_orm::prelude::Uuid;

use crate::platform::{
    applications::AppId,
    storage::{PrivateFiles, Upload, images::MAX_INPUT_BYTES},
};

const GRANT_MAX: usize = 6 * 1024;
const OVERHEAD: usize = 64 * 1024;
const MAX_BODY: usize = MAX_INPUT_BYTES + OVERHEAD;
const INVALID: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;
const LARGE: StatusCode = StatusCode::PAYLOAD_TOO_LARGE;

/// 先 grant 后 file 的有界 multipart 表单：校验凭据、计量字节、核对图片魔数后暂存。
///
/// 返回表单授权的那个槽（用途来自槽记录本身），调用方据此决定后续封存，
/// 不按入口自己的假设另拼用途。
pub(crate) async fn stage(
    files: &PrivateFiles,
    app: AppId,
    upload: Uuid,
    req: Request,
) -> Result<Upload, StatusCode> {
    let declared = length(req.headers())?;
    if declared.is_some_and(|n| n > MAX_BODY) {
        return Err(LARGE);
    }
    let boundary = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| multer::parse_boundary(v).ok())
        .filter(|b| !b.is_empty() && b.len() <= 70)
        .ok_or(INVALID)?;
    if req.headers().contains_key(header::CONTENT_ENCODING) {
        return Err(INVALID);
    }
    let count = AtomicUsize::new(0);
    let max = AtomicUsize::new(OVERHEAD);
    let mut stream = req.into_body().into_data_stream();
    let mut tail = Bytes::new();
    let result = {
        let meter = |item| track(item, &count, &max);
        let input = futures_util::stream::unfold(
            (&mut stream, &mut tail, false),
            |(stream, frame, pause)| async move {
                // Multer 会读尽同一轮的就绪数据；先处理有界切片再取下一片，避免抢读整张图才验证授权。
                if pause {
                    tokio::task::yield_now().await;
                }
                while frame.is_empty() {
                    match stream.next().await? {
                        Ok(bytes) => *frame = bytes,
                        Err(err) => return Some((meter(Err(err)), (stream, frame, true))),
                    }
                }
                let item = meter(Ok(frame.split_to(frame.len().min(16 * 1024))));
                Some((item, (stream, frame, true)))
            },
        );
        let constraints = Constraints::new()
            .allowed_fields(vec!["uploadGrant", "file"])
            .size_limit(
                SizeLimit::new()
                    .whole_stream(MAX_BODY as u64)
                    .for_field("uploadGrant", GRANT_MAX as u64),
            );
        let mut multipart = Multipart::with_constraints(input, boundary, constraints);
        let grant = multipart
            .next_field()
            .await
            .map_err(parse_error)?
            .ok_or(INVALID)?;
        if grant.name() != Some("uploadGrant") || grant.file_name().is_some() {
            return Err(INVALID);
        }
        let token = grant.bytes().await.map_err(parse_error)?;
        let form = files
            .admit_form(app, upload, &token)
            .await
            .map_err(|e| e.status())?;
        max.store(form.limit + OVERHEAD, Ordering::Relaxed);
        if declared.is_some_and(|n| n > form.limit + OVERHEAD)
            || count.load(Ordering::Relaxed) > form.limit + OVERHEAD
        {
            return Err(LARGE);
        }
        let mut file = multipart
            .next_field()
            .await
            .map_err(parse_error)?
            .ok_or(INVALID)?;
        if file.name() != Some("file") {
            return Err(INVALID);
        }
        let part_length = length(file.headers())?;
        if part_length.is_some_and(|n| n > form.limit) {
            return Err(LARGE);
        }
        let mime = file.content_type().map(|t| t.essence_str().to_owned());
        let mut bytes = Vec::new();
        while let Some(chunk) = file.chunk().await.map_err(parse_error)? {
            if chunk.len() > form.limit - bytes.len() {
                return Err(LARGE);
            }
            bytes.extend_from_slice(&chunk);
        }
        if part_length.is_some_and(|n| n != bytes.len()) {
            return Err(INVALID);
        }
        drop(file);
        if multipart.next_field().await.map_err(parse_error)?.is_some() {
            return Err(INVALID);
        }
        (form, bytes, mime)
    };
    let (form, bytes, mime) = result;
    track(Ok(tail), &count, &max).map_err(|e| e.0)?;
    while let Some(item) = stream.next().await {
        track(item, &count, &max).map_err(|e| e.0)?;
    }
    let actual = count.load(Ordering::Relaxed);
    if actual.saturating_sub(bytes.len()) > OVERHEAD {
        return Err(LARGE);
    }
    if declared.is_some_and(|d| actual != d) {
        return Err(INVALID);
    }
    let detected = if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "image/jpeg"
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        return Err(INVALID);
    };
    if mime
        .as_deref()
        .is_some_and(|t| t != detected && t != "application/octet-stream")
    {
        return Err(INVALID);
    }
    let slot = form.upload;
    files
        .stage_form(form, bytes.into())
        .await
        .map_err(|e| e.status())?;
    Ok(slot)
}

fn length(headers: &HeaderMap) -> Result<Option<usize>, StatusCode> {
    let mut lengths = headers.get_all(header::CONTENT_LENGTH).iter();
    let parsed = lengths
        .next()
        .map(|v| {
            let value = v.to_str().map_err(|_| INVALID)?;
            if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err(INVALID);
            }
            value.parse::<usize>().map_err(|_| LARGE)
        })
        .transpose()?;
    if lengths.next().is_some() {
        return Err(INVALID);
    }
    Ok(parsed)
}

#[derive(Debug)]
struct WireError(StatusCode);
impl std::error::Error for WireError {}
impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("私有上传流无效")
    }
}

fn track(
    item: <BodyDataStream as futures_util::Stream>::Item,
    count: &AtomicUsize,
    max: &AtomicUsize,
) -> Result<Bytes, WireError> {
    let bytes = item.map_err(|_| WireError(INVALID))?;
    let total = count
        .fetch_add(bytes.len(), Ordering::Relaxed)
        .saturating_add(bytes.len());
    if total > max.load(Ordering::Relaxed) {
        return Err(WireError(LARGE));
    }
    Ok(bytes)
}

fn parse_error(error: multer::Error) -> StatusCode {
    match error {
        multer::Error::FieldSizeExceeded { .. } | multer::Error::StreamSizeExceeded { .. } => LARGE,
        multer::Error::StreamReadFailed(error) => {
            error.downcast_ref::<WireError>().map_or(INVALID, |e| e.0)
        }
        _ => INVALID,
    }
}
