use std::future::pending;

use serde_json::json;

use super::*;
use http::mock::{Mock, reply};

const TOKEN: &str = "12345:synthetic_bot-secret";
const CHAT_ID: i64 = -1009876543210;
const TEXT: NotificationText<'static> = NotificationText {
    title: "合成标题 & <b>",
    body: "合成消息正文 *literal* https://example.invalid/path",
};
const OK: &str = r#"{"ok":true,"result":{"message_id":7,"chat":{"id":-1009876543210},"date":1}}"#;

fn adapter(mock: &Mock, timeout: Duration) -> Telegram {
    Telegram {
        client: http::loopback_client(timeout),
        endpoint: endpoint(mock.origin(), TOKEN, CHAT_ID).unwrap(),
        chat_id: CHAT_ID,
    }
}

#[test]
fn fixed_production_endpoint_and_redacted_target_errors() {
    let telegram = Telegram::new(TOKEN, CHAT_ID).unwrap();
    assert_eq!(
        telegram.endpoint.as_str(),
        format!("{ORIGIN}/bot{TOKEN}/sendMessage")
    );
    assert_eq!(format!("{telegram:?}"), "Telegram { .. }");
    assert_eq!(format!("{TEXT:?}"), "NotificationText { .. }");
    for token in [
        "",
        "123:",
        "a:secret",
        "1:secret/other",
        "1:secret%2Fother",
        "1:secret?other",
        "1:secret#",
        "1:sec:ret",
    ] {
        assert_eq!(
            Telegram::new(token, CHAT_ID).unwrap_err(),
            SetupError::InvalidTarget
        );
    }
    assert_eq!(
        Telegram::new(TOKEN, 0).unwrap_err(),
        SetupError::InvalidTarget
    );
}

#[tokio::test]
async fn exact_post_puts_literal_text_and_numeric_chat_in_json() {
    let mock = Mock::bind().await;
    let adapter = adapter(&mock, Duration::from_secs(2));
    let serve = async {
        let (stream, request) = mock.request().await;
        assert_eq!(
            request.head.lines().next().unwrap(),
            format!("POST /bot{TOKEN}/sendMessage HTTP/1.1")
        );
        let headers = request.head.to_ascii_lowercase();
        assert!(headers.contains("\r\ncontent-type: application/json\r\n"));
        assert!(headers.contains("\r\naccept-encoding: identity\r\n"));
        assert!(!request.head.contains(&CHAT_ID.to_string()));
        assert_eq!(
            request.json,
            json!({"chat_id": CHAT_ID, "text": format!("{}\n\n{}", TEXT.title, TEXT.body), "link_preview_options": {"is_disabled": true}})
        );
        reply(stream, "200 OK", "", OK).await;
    };
    assert_eq!(
        tokio::join!(adapter.send(&TEXT), serve).0,
        DeliveryOutcome::Accepted
    );
}

#[tokio::test]
async fn telegram_response_matrix() {
    use DeliveryOutcome::{Accepted, RateLimited, Rejected, Unknown};
    let invalid = Unknown(UnknownReason::InvalidResponse);
    let status_unknown = Unknown(UnknownReason::UnexpectedStatus);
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
            r#"{"ok":false,"error_code":400,"description":"Bad Request: chat not found"}"#,
            Rejected,
        ),
        ("401 Unauthorized", "", OK, invalid),
        ("401 Unauthorized", "", "", Rejected),
        ("429 Too Many Requests", "", OK, invalid),
        (
            "401 Unauthorized",
            "",
            r#"{"ok":false,"error_code":429}"#,
            invalid,
        ),
        ("200 OK", "", r#"{"ok":false,"error_code":500}"#, invalid),
        (
            "200 OK",
            "",
            r#"{"ok":false,"error_code":400,"result":{"message_id":7}}"#,
            invalid,
        ),
        ("408 Request Timeout", "", OK, status_unknown),
        (
            "429 Too Many Requests",
            "Retry-After: 12\r\n",
            r#"{"ok":false,"error_code":429,"description":"Too Many Requests: retry after 8","parameters":{"retry_after":8}}"#,
            retry(8),
        ),
        (
            "429 Too Many Requests",
            "Retry-After: 12\r\n",
            "not JSON",
            retry(12),
        ),
        (
            "429 Too Many Requests",
            "",
            r#"{"ok":false,"error_code":429,"parameters":{"retry_after":-1}}"#,
            RateLimited { retry_after: None },
        ),
        (
            "200 OK",
            "",
            r#"{"ok":false,"error_code":429,"parameters":{"retry_after":6}}"#,
            retry(6),
        ),
        (
            "200 OK",
            "",
            r#"{"ok":false,"error_code":403,"description":"Forbidden"}"#,
            Rejected,
        ),
        (
            "200 OK",
            "",
            r#"{"ok":true,"error_code":429,"result":{"message_id":7}}"#,
            invalid,
        ),
        ("200 OK", "", r#"{"ok":true}"#, invalid),
        (
            "200 OK",
            "",
            r#"{"ok":true,"result":"not a message"}"#,
            invalid,
        ),
        ("200 OK", "", r#"{"ok":true,"result":[7]}"#, invalid),
        ("200 OK", "", r#"{"ok":true,"ok":false}"#, invalid),
        (
            "200 OK",
            "",
            r#"[true,{"message_id":7},null,null]"#,
            invalid,
        ),
        ("200 OK", "", "{", invalid),
        ("204 No Content", "", "", invalid),
        ("503 Service Unavailable", "", OK, status_unknown),
    ] {
        let serve = async {
            let (stream, _) = mock.request().await;
            reply(stream, status, headers, body).await;
        };
        let (outcome, ()) = tokio::join!(adapter.send(&TEXT), serve);
        assert_eq!(outcome, expected, "{status}, 响应长度 {} 字节", body.len());
    }
}

#[tokio::test]
async fn no_redirect_second_hop_and_no_replay_for_repeated_failures() {
    let mock = Mock::bind().await;
    let second_hop = Mock::bind().await;
    let adapter = adapter(&mock, Duration::from_secs(2));
    for status in [
        "307 Temporary Redirect",
        "503 Service Unavailable",
        "503 Service Unavailable",
    ] {
        let serve = async {
            let (stream, _) = mock.request().await;
            let headers = format!("Location: {}\r\n", second_hop.origin());
            reply(stream, status, &headers, OK).await;
        };
        assert_eq!(
            tokio::join!(adapter.send(&TEXT), serve).0,
            DeliveryOutcome::Unknown(UnknownReason::UnexpectedStatus)
        );
        mock.assert_no_connection().await;
        second_hop.assert_no_connection().await;
    }
}

#[tokio::test]
async fn timeout_and_disconnect_are_unknown_and_do_not_replay() {
    let mock = Mock::bind().await;
    let adapter = adapter(&mock, Duration::from_millis(250));
    let hang = async {
        let (_stream, _) = mock.request().await;
        pending::<()>().await;
    };
    assert_eq!(
        tokio::select! { result = adapter.send(&TEXT) => result, _ = hang => unreachable!() },
        DeliveryOutcome::Unknown(UnknownReason::Timeout)
    );
    mock.assert_no_connection().await;
    let (outcome, ()) = tokio::join!(adapter.send(&TEXT), async {
        drop(mock.request().await);
    });
    assert_eq!(outcome, DeliveryOutcome::Unknown(UnknownReason::Transport));
    mock.assert_no_connection().await;
}

#[tokio::test]
async fn message_text_and_json_have_independent_limits() {
    let mock = Mock::bind().await;
    let adapter = adapter(&mock, Duration::from_secs(2));
    let title = "a".repeat(4000);
    let text = NotificationText {
        title: &title,
        body: "字",
    };
    let serve = async {
        let (stream, request) = mock.request().await;
        assert_eq!(request.json["text"].as_str().unwrap().chars().count(), 4003);
        reply(stream, "200 OK", "", OK).await;
    };
    assert_eq!(
        tokio::join!(adapter.send(&text), serve).0,
        DeliveryOutcome::Accepted
    );
    let oversized_chars = "a".repeat(MAX_TEXT_CHARS);
    let oversized_json = "测".repeat(1400);
    for (title, body) in [
        (oversized_chars.as_str(), "x"),
        (oversized_json.as_str(), ""),
        ("", ""),
    ] {
        assert_eq!(
            adapter.send(&NotificationText { title, body }).await,
            DeliveryOutcome::NotSent
        );
    }
    mock.assert_no_connection().await;
}
