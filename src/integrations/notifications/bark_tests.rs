use std::time::Duration;

use serde_json::json;

use super::*;
use http::mock::{Mock, reply};

const DEVICE_KEY: &str = "synthetic_device_key_123";
const TEXT: NotificationText<'static> = NotificationText {
    title: "合成标题",
    body: "<b>合成正文</b> \n *literal*",
};
const OK: &str = r#"{"code":200,"message":"success","timestamp":1700000000}"#;

fn adapter(mock: &Mock, timeout: Duration) -> Bark {
    let mut endpoint = mock.origin();
    endpoint.set_path("/push");
    Bark {
        client: http::loopback_client(timeout),
        endpoint,
        device_key: DEVICE_KEY.to_owned(),
    }
}

#[test]
fn trusted_https_origin_without_userinfo_path_or_query() {
    let bark = Bark::new("https://notify.example.invalid:443/", DEVICE_KEY).unwrap();
    assert_eq!(
        bark.endpoint.as_str(),
        "https://notify.example.invalid/push"
    );
    assert_eq!(format!("{bark:?}"), "Bark { .. }");
    assert_eq!(endpoint("https://api.day.app").unwrap().path(), "/push");
    for url in [
        "http://notify.example.invalid",
        "https://key@notify.example.invalid",
        "https://@notify.example.invalid",
        "https://notify.example.invalid/path",
        "https://notify.example.invalid/a/..",
        "https://notify.example.invalid//",
        "https://notify.example.invalid?",
        "https://notify.example.invalid/#fragment",
        "https:///notify.example.invalid",
        "https://[::1]:443",
        "https://127.0.0.1",
        "https://notify.example.invalid:8443",
        "https://notify.example.invalid\\path",
        "https://notify.example.invalid\n",
        "https://",
    ] {
        let err = Bark::new(url, DEVICE_KEY).unwrap_err();
        assert_eq!(err, SetupError::InvalidTarget);
        assert_eq!(err.to_string(), "通知目标配置无效");
    }
    for key in ["", " ", "ab\ncd"] {
        assert_eq!(
            Bark::new("https://notify.example.invalid", key).unwrap_err(),
            SetupError::InvalidTarget
        );
    }
}

#[tokio::test]
async fn fixed_push_post_keeps_key_and_text_in_json() {
    let mock = Mock::bind().await;
    let adapter = adapter(&mock, Duration::from_secs(2));
    let serve = async {
        let (stream, request) = mock.request().await;
        assert_eq!(request.head.lines().next(), Some("POST /push HTTP/1.1"));
        assert!(
            request
                .head
                .to_ascii_lowercase()
                .contains("\r\ncontent-type: application/json\r\n")
        );
        assert!(!request.head.contains(DEVICE_KEY));
        assert_eq!(
            request.json,
            json!({"device_key": DEVICE_KEY, "title": TEXT.title, "body": TEXT.body})
        );
        reply(stream, "200 OK", "", OK).await;
    };
    assert_eq!(
        tokio::join!(adapter.send(&TEXT), serve).0,
        DeliveryOutcome::Accepted
    );
}

#[tokio::test]
async fn bark_response_matrix() {
    use DeliveryOutcome::{Accepted, RateLimited, Rejected, Unknown};
    let invalid = Unknown(UnknownReason::InvalidResponse);
    let retry = |seconds| RateLimited {
        retry_after: Some(Duration::from_secs(seconds)),
    };
    let mock = Mock::bind().await;
    let adapter = adapter(&mock, Duration::from_secs(2));
    let oversized = format!("{OK}{}", " ".repeat(http::MAX_RESPONSE_BYTES));
    for (status, headers, body, expected) in [
        ("200 OK", "", OK, Accepted),
        (
            "200 OK",
            "",
            oversized.as_str(),
            Unknown(UnknownReason::ResponseTooLarge),
        ),
        (
            "400 Bad Request",
            "",
            r#"{"code":400,"message":"failed to get device token: synthetic","timestamp":1700000000}"#,
            Rejected,
        ),
        ("403 Forbidden", "", OK, invalid),
        ("403 Forbidden", "", "", Rejected),
        ("429 Too Many Requests", "", OK, invalid),
        (
            "403 Forbidden",
            "",
            r#"{"code":429,"message":"limited","timestamp":1700000000}"#,
            invalid,
        ),
        (
            "202 Accepted",
            "",
            OK,
            Unknown(UnknownReason::UnexpectedStatus),
        ),
        ("429 Too Many Requests", "Retry-After: 6\r\n", "", retry(6)),
        (
            "429 Too Many Requests",
            "Retry-After: Fri, 01 Jan 2037 00:00:00 GMT\r\n",
            "",
            RateLimited { retry_after: None },
        ),
        (
            "429 Too Many Requests",
            "Retry-After: 1\r\nRetry-After: 2\r\n",
            "",
            RateLimited { retry_after: None },
        ),
        (
            "200 OK",
            "Retry-After: 6\r\n",
            r#"{"code":429,"message":"rate limited","timestamp":1700000000}"#,
            retry(6),
        ),
        (
            "200 OK",
            "",
            r#"{"code":400,"message":"failed","timestamp":1700000000}"#,
            Rejected,
        ),
        (
            "200 OK",
            "",
            r#"{"code":500,"message":"push failed: synthetic","timestamp":1700000000}"#,
            invalid,
        ),
        (
            "500 Internal Server Error",
            "",
            r#"{"code":500,"message":"push failed: synthetic","timestamp":1700000000}"#,
            Unknown(UnknownReason::UnexpectedStatus),
        ),
        (
            "200 OK",
            "",
            r#"{"code":200,"message":"failure","timestamp":1700000000}"#,
            invalid,
        ),
        ("200 OK", "", r#"{"code":200,"message":"success"}"#, invalid),
        (
            "200 OK",
            "",
            r#"{"code":200,"message":"success","timestamp":1700000000,"data":[{"code":400}]}"#,
            invalid,
        ),
        ("200 OK", "", r#"[200,"success",1700000000,null]"#, invalid),
        ("200 OK", "", "{", invalid),
        (
            "204 No Content",
            "",
            "",
            Unknown(UnknownReason::UnexpectedStatus),
        ),
    ] {
        let serve = async {
            let (stream, _) = mock.request().await;
            reply(stream, status, headers, body).await;
        };
        assert_eq!(
            tokio::join!(adapter.send(&TEXT), serve).0,
            expected,
            "{status}, 响应长度 {} 字节",
            body.len()
        );
    }
}

#[tokio::test]
async fn redirects_and_repeated_disconnects_are_not_replayed_or_exposed() {
    let mock = Mock::bind().await;
    let next = Mock::bind().await;
    let adapter = adapter(&mock, Duration::from_secs(2));
    let serve = async {
        let (stream, _) = mock.request().await;
        reply(
            stream,
            "302 Found",
            &format!("Location: {}\r\n", next.origin()),
            DEVICE_KEY,
        )
        .await;
    };
    assert_eq!(
        tokio::join!(adapter.send(&TEXT), serve).0,
        DeliveryOutcome::Unknown(UnknownReason::UnexpectedStatus)
    );
    mock.assert_no_connection().await;
    next.assert_no_connection().await;
    for _ in 0..2 {
        let (outcome, ()) = tokio::join!(adapter.send(&TEXT), async {
            drop(mock.request().await);
        });
        assert_eq!(format!("{outcome:?}"), "Unknown(Transport)");
        mock.assert_no_connection().await;
    }
}
