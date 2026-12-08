use axum::{
    body::{Body, Bytes},
    http::Request,
    response::IntoResponse,
};
use futures_util::stream;

use super::{HttpError, StatusCode, header, parse_phone};

async fn check(value: &'static str, media: &[&str], status: Option<StatusCode>) {
    let mut request = Request::builder();
    for value in media {
        request = request.header(header::CONTENT_TYPE, *value);
    }
    let result = parse_phone(request.body(Body::from(value)).unwrap()).await;
    assert_eq!(result.err().map(|err| err.0), status);
}

#[tokio::test]
async fn strict_phone_json_does_not_reinterpret_or_trim_input() {
    let json = &["application/json"];
    let query = Request::builder()
        .uri("/?purpose=phone")
        .header(header::CONTENT_TYPE, json[0])
        .body(Body::from(r#"{"code":"x"}"#))
        .unwrap();
    // 未知查询参数回显键名：开发者看不到开发者工具追加的 `_wx_redirect`。
    let rejected = parse_phone(query).await.err().unwrap();
    assert_eq!(rejected.0, StatusCode::UNPROCESSABLE_ENTITY);
    let body = axum::body::to_bytes(rejected.into_response().into_body(), 4096)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        body["details"],
        serde_json::json!({"issues":[{"field":"query","key":"purpose","reason":"unknown"}]})
    );
    check(
        r#"{"code":"Ab~"}"#,
        &["application/json; charset=utf-8"],
        None,
    )
    .await;
    check(
        r#"{"code":"x"}"#,
        &["application/vnd.hub+json"],
        Some(StatusCode::UNSUPPORTED_MEDIA_TYPE),
    )
    .await;
    check(
        r#"{"code":"x"}"#,
        &["application/json", "application/json"],
        Some(StatusCode::UNSUPPORTED_MEDIA_TYPE),
    )
    .await;
    check(
        r#"{"code":"x"}"#,
        &["application/json; charset"],
        Some(StatusCode::UNSUPPORTED_MEDIA_TYPE),
    )
    .await;
    check(
        r#"{"purpose":"phone","code":}"#,
        json,
        Some(StatusCode::BAD_REQUEST),
    )
    .await;
    for body in [
        r#"{"code":"x ","openid":"not-trusted"}"#,
        r#"{"code":"x\n"}"#,
        r#"{"code":"中"}"#,
        r#"{"code":"x","code":"y"}"#,
        r#"["x"]"#,
        r#"{"code":null}"#,
    ] {
        check(body, json, Some(StatusCode::UNPROCESSABLE_ENTITY)).await;
    }
}

#[tokio::test]
async fn phone_body_limit_applies_to_declared_and_streamed_payloads() {
    let request = Request::builder()
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CONTENT_LENGTH, "4097")
        .body(Body::empty())
        .unwrap();
    assert!(matches!(
        parse_phone(request).await,
        Err(HttpError(StatusCode::PAYLOAD_TOO_LARGE, _))
    ));
    let streamed = |size| {
        let prefix = br#"{"code":"x"}"#;
        Request::builder()
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from_stream(stream::iter([
                Ok::<_, std::io::Error>(Bytes::from_static(prefix)),
                Ok(Bytes::from(vec![b' '; size - prefix.len()])),
            ])))
            .unwrap()
    };
    assert!(parse_phone(streamed(4096)).await.is_ok());
    assert!(matches!(
        parse_phone(streamed(4097)).await,
        Err(HttpError(StatusCode::PAYLOAD_TOO_LARGE, _))
    ));
}
