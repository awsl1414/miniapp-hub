use super::*;

use std::time::Duration;

#[test]
fn production_endpoint_has_no_override_or_embedded_credential() {
    let client = PhoneClient::new().unwrap();
    assert_eq!(
        client.endpoint().as_str(),
        "https://api.weixin.qq.com/wxa/business/getuserphonenumber"
    );
}

#[tokio::test]
async fn earliest_uses_attempt_start_and_latest_uses_response_clock() {
    fn slightly_later() -> SystemTime {
        now() + Duration::from_secs(2)
    }
    let wire = listener().await;
    let client = PhoneClient::loopback(wire.local_addr().unwrap());
    for timestamp in [NOW - 300, NOW + 32] {
        let upstream = async {
            let stream = phone_request(&wire, TOKEN_A, OPEN_A).await;
            response(
                stream,
                "200 OK",
                "",
                success(A, timestamp).to_string().as_bytes(),
            )
            .await;
        };
        let (_, reply) = tokio::join!(
            upstream,
            client.exchange(
                TOKEN_A,
                OPEN_A,
                dedicated(),
                transport::WatermarkCheck {
                    app_id: A,
                    started_at: now(),
                    now: slightly_later,
                },
                deadline()
            )
        );
        assert!(matches!(reply, Ok(Reply::Verified(_))));
    }
}

#[tokio::test]
async fn redirect_does_not_post_again_and_an_http_error_is_unknown() {
    let wire = listener().await;
    let redirected = listener().await;
    let target = format!(
        "Location: http://{}/follow\r\n",
        redirected.local_addr().unwrap()
    );
    let upstream = async {
        let stream = phone_request(&wire, TOKEN_A, OPEN_A).await;
        response(stream, "307 Temporary Redirect", &target, b"").await;
        tokio::join!(at_most_once(&wire), at_most_once(&redirected));
    };
    let (_, result) = tokio::join!(upstream, transport_attempt(&wire, Duration::from_secs(1)));
    assert!(matches!(result, Err(PhoneFailure::Unknown)));
}

#[tokio::test]
async fn post_disconnect_and_header_or_body_timeout_are_unknown_without_resend() {
    let wire = listener().await;
    let budget = Duration::from_millis(200);
    for (prefix, hang, expected) in [
        (&b""[..], false, PhoneFailure::Unknown),
        (
            &b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n{"[..],
            false,
            PhoneFailure::Unknown,
        ),
        (&b""[..], true, PhoneFailure::UnknownTimeout),
        (
            &b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n{"[..],
            true,
            PhoneFailure::UnknownTimeout,
        ),
    ] {
        let upstream = async {
            let mut stream = phone_request(&wire, TOKEN_A, OPEN_A).await;
            stream.write_all(prefix).await.unwrap();
            if hang {
                let mut byte = [0];
                assert_eq!(
                    timeout(budget * 3, stream.read(&mut byte))
                        .await
                        .unwrap()
                        .unwrap(),
                    0
                );
            }
            drop(stream);
            at_most_once(&wire).await;
        };
        let (_, result) = tokio::join!(upstream, transport_attempt(&wire, budget));
        assert_eq!(result.err(), Some(expected));
    }
}

#[tokio::test]
async fn closed_loopback_port_is_not_sent() {
    let wire = listener().await;
    let addr = wire.local_addr().unwrap();
    drop(wire);
    let result = PhoneClient::loopback(addr)
        .exchange(
            TOKEN_A,
            OPEN_A,
            dedicated(),
            transport::WatermarkCheck {
                app_id: A,
                started_at: now(),
                now,
            },
            deadline(),
        )
        .await;
    assert_eq!(result.err(), Some(PhoneFailure::NotSent));
}

#[tokio::test]
async fn only_complete_bounded_json_object_with_typed_fields_is_usable() {
    let wire = listener().await;
    let mut fraction = success(A, NOW);
    fraction["phone_info"]["watermark"]["timestamp"] = json!(NOW as f64 + 0.25);
    let mut watermark_array = success(A, NOW);
    watermark_array["phone_info"]["watermark"] = json!([A, NOW]);
    let mut country = success(A, NOW);
    country["phone_info"]["countryCode"] = json!("0");
    let mut bad_number = success(A, NOW);
    bad_number["phone_info"]["purePhoneNumber"] = json!("12 34");
    let bad_bodies = [
        "{".into(),
        "[40014,null]".into(),
        "{\"errcode\":40014,\"errcode\":40014}".into(),
        "{\"errcode\":\"42001\"}".into(),
        "{\"errcode\":0}".into(),
        "{\"errcode\":0,\"phone_info\":null}".into(),
        "{\"errcode\":0,\"phone_info\":[\"x\",\"x\",\"1\",{}]}".into(),
        "{\"encryptedData\":\"legacy\",\"iv\":\"legacy\"}".into(),
        fraction.to_string(),
        watermark_array.to_string(),
        country.to_string(),
        bad_number.to_string(),
        " ".repeat(64 * 1024 + 1),
    ];
    for body in bad_bodies {
        let upstream = async {
            response(
                phone_request(&wire, TOKEN_A, OPEN_A).await,
                "200 OK",
                "",
                body.as_bytes(),
            )
            .await;
        };
        let (_, result) = tokio::join!(upstream, transport_attempt(&wire, Duration::from_secs(1)));
        assert!(matches!(result, Err(PhoneFailure::Unknown)));
    }
    let chunked = async {
        let mut stream = phone_request(&wire, TOKEN_A, OPEN_A).await;
        stream
            .write_all(
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
            )
            .await
            .unwrap();
        for _ in 0..2 {
            let mut chunk = b"8001\r\n".to_vec();
            chunk.extend(vec![b' '; 0x8001]);
            chunk.extend_from_slice(b"\r\n");
            stream.write_all(&chunk).await.unwrap();
        }
        // 不发终结块：若未在读体时执行上限，客户端只能等到超时。
        let mut byte = [0];
        assert_eq!(
            timeout(Duration::from_secs(2), stream.read(&mut byte))
                .await
                .unwrap()
                .unwrap(),
            0
        );
        at_most_once(&wire).await;
    };
    let (_, result) = tokio::join!(chunked, transport_attempt(&wire, Duration::from_secs(1)));
    assert!(matches!(result, Err(PhoneFailure::Unknown)));
}
