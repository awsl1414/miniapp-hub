use std::time::Duration;

use tokio::{io::AsyncWriteExt, net::TcpListener, time::timeout};

use super::mock::{Mock, reply};
use super::{
    DeliveryOutcome::Unknown, MAX_RESPONSE_BYTES, UnknownReason, client, loopback_client,
    post_json, read_bounded,
};

#[tokio::test]
async fn bound_covers_announced_and_chunked_body_and_accepts_exact_limit() {
    let mock = Mock::bind().await;
    let client = loopback_client(Duration::from_secs(2));
    for (chunked, extra) in [(false, 1), (true, 1), (true, 0)] {
        let payload = serde_json::json!({});
        let call =
            async { read_bounded(post_json(&client, &mock.origin(), &payload).await?).await };
        let serve = async {
            let (mut stream, _) = mock.request().await;
            if !chunked {
                let wire = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                    MAX_RESPONSE_BYTES + extra
                );
                stream.write_all(wire.as_bytes()).await.unwrap();
                return;
            }
            let wire = format!(
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{}\r\n{}0\r\n\r\n",
                MAX_RESPONSE_BYTES,
                " ".repeat(MAX_RESPONSE_BYTES),
                if extra == 1 { "1\r\nx\r\n" } else { "" }
            );
            stream.write_all(wire.as_bytes()).await.unwrap();
        };
        let (result, ()) = tokio::join!(call, serve);
        if extra == 0 {
            assert_eq!(result.unwrap().len(), MAX_RESPONSE_BYTES);
        } else {
            assert_eq!(result, Err(Unknown(UnknownReason::ResponseTooLarge)));
        }
    }
}

#[tokio::test]
async fn outbound_json_byte_limit_is_inclusive_and_rejects_before_connecting() {
    use super::{DeliveryOutcome, MAX_REQUEST_BYTES};
    let mock = Mock::bind().await;
    let client = loopback_client(Duration::from_secs(2));
    let endpoint = mock.origin();
    let oversized = "x".repeat(MAX_REQUEST_BYTES - 1);
    assert!(matches!(
        post_json(&client, &endpoint, &oversized).await,
        Err(DeliveryOutcome::NotSent)
    ));
    mock.assert_no_connection().await;
    let exact = serde_json::json!({"x": "x".repeat(MAX_REQUEST_BYTES - 8)});
    let serve = async {
        let (stream, request) = mock.request().await;
        assert_eq!(
            serde_json::to_vec(&request.json).unwrap().len(),
            MAX_REQUEST_BYTES
        );
        reply(stream, "200 OK", "", "{}").await;
    };
    assert!(
        tokio::join!(post_json(&client, &endpoint, &exact), serve)
            .0
            .is_ok()
    );
}

#[tokio::test]
async fn total_budget_includes_delayed_body_after_headers() {
    let mock = Mock::bind().await;
    let client = loopback_client(Duration::from_millis(250));
    let call = async {
        read_bounded(post_json(&client, &mock.origin(), &serde_json::json!({})).await?).await
    };
    let serve = async {
        let (mut stream, _) = mock.request().await;
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\n{")
            .await
            .unwrap();
        stream
    };
    let (result, _stream) = tokio::join!(call, serve);
    assert_eq!(result, Err(Unknown(UnknownReason::Timeout)));
    mock.assert_no_connection().await;
}

#[tokio::test]
async fn compression_is_not_decoded_and_plain_http_is_never_dialed_in_production() {
    let mock = Mock::bind().await;
    let origin = mock.origin();
    let result = post_json(&client().unwrap(), &origin, &serde_json::json!({})).await;
    assert!(matches!(result, Err(super::DeliveryOutcome::NotSent)));
    mock.assert_no_connection().await;

    let client = loopback_client(Duration::from_secs(2));
    let call =
        async { read_bounded(post_json(&client, &origin, &serde_json::json!({})).await?).await };
    let serve = async {
        let (stream, _) = mock.request().await;
        reply(stream, "200 OK", "Content-Encoding: gzip\r\n", "garbage").await;
    };
    let (result, ()) = tokio::join!(call, serve);
    assert_eq!(result, Err(Unknown(UnknownReason::InvalidResponse)));
}

#[tokio::test]
async fn production_connect_budget_includes_stalled_tls_handshake() {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let endpoint =
        reqwest::Url::parse(&format!("https://{}/push", listener.local_addr().unwrap())).unwrap();
    let client = client().unwrap();
    let payload = serde_json::json!({});
    let call = timeout(
        super::CONNECT_TIMEOUT + Duration::from_secs(2),
        post_json(&client, &endpoint, &payload),
    );
    let serve = timeout(
        super::CONNECT_TIMEOUT + Duration::from_secs(2),
        listener.accept(),
    );
    let (result, accepted) = tokio::join!(call, serve);
    let _stream = accepted.unwrap().unwrap().0;
    assert!(matches!(
        result.unwrap(),
        Err(super::DeliveryOutcome::NotSent)
    ));
}
