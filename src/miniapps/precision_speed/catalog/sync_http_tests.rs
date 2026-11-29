use super::*;

#[path = "../../../../tests/common/db.rs"]
mod guarded_db;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

const SHA: &str = "1111111111111111111111111111111111111111";

#[test]
fn source_uses_only_fixed_repository_commit_and_file() {
    let revision: UpstreamRevision = SHA.parse().unwrap();
    assert_eq!(
        revision.url().unwrap().as_str(),
        format!("https://raw.githubusercontent.com/spiritLHLS/speedtest.cn-CN-ID/{SHA}/CN.csv")
    );
    assert_eq!(
        revision.source_ref(),
        format!("spiritLHLS/speedtest.cn-CN-ID@{SHA}:CN.csv")
    );
    for invalid in [
        "main",
        "latest",
        "586b267",
        "0000000000000000000000000000000000000000",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/",
    ] {
        assert!(matches!(
            invalid.parse::<UpstreamRevision>(),
            Err(SyncError::InvalidSourceRef)
        ));
    }
}

fn ref_body(name: &str, kind: &str, sha: &str) -> String {
    serde_json::json!({"ref":name,"object":{"type":kind,"sha":sha,"url":"http://ignored.invalid"}})
        .to_string()
}

fn response(status: u16, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

async fn serve(script: Vec<(String, String)>) -> (Url, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let work = tokio::spawn(async move {
        for (path, reply) in script {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            loop {
                let mut chunk = [0; 1024];
                let n = stream.read(&mut chunk).await.unwrap();
                assert!(n > 0 && request.len() + n <= 4096);
                request.extend_from_slice(&chunk[..n]);
                if request.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            assert!(
                request.starts_with(format!("GET {path} HTTP/1.1\r\n").as_bytes()),
                "{request:?}"
            );
            stream.write_all(reply.as_bytes()).await.unwrap();
            if reply.contains("X-Hold: yes") {
                std::future::pending::<()>().await;
            }
        }
    });
    (base, work)
}

async fn local_sync(
    base: &Url,
    budget: Duration,
) -> Result<(UpstreamRevision, Vec<u8>), SyncError> {
    let client = http_client("127.0.0.1", false, budget).unwrap();
    fetch_main(
        &client,
        &client,
        base.join("ref").unwrap(),
        |rev| Ok(base.join(&format!("{}/CN.csv", rev.0)).unwrap()),
        budget,
    )
    .await
}

const TEST_BUDGET: Duration = Duration::from_secs(2);

#[tokio::test]
async fn branch_updates_resolve_to_distinct_pinned_paths_and_retry_only_once() {
    let next = "2222222222222222222222222222222222222222";
    let (base, server) = serve(vec![
        ("/ref".into(), response(503, "unavailable")),
        (
            "/ref".into(),
            response(200, &ref_body(MAIN_REF, "commit", SHA)),
        ),
        (format!("/{SHA}/CN.csv"), response(200, "one")),
        (
            "/ref".into(),
            response(200, &ref_body(MAIN_REF, "commit", next)),
        ),
        (format!("/{next}/CN.csv"), response(200, "two")),
    ])
    .await;
    for (sha, body) in [(SHA, b"one"), (next, b"two")] {
        let (revision, bytes) = local_sync(&base, TEST_BUDGET).await.unwrap();
        assert_eq!(revision.0, sha);
        assert_eq!(&bytes, body);
    }
    server.await.unwrap();
}

#[tokio::test]
async fn rejects_invalid_refs_limits_redirects_and_unavailable_raw() {
    for invalid in [
        ref_body("refs/heads/other", "commit", SHA),
        ref_body(MAIN_REF, "tag", SHA),
        ref_body(MAIN_REF, "commit", "main"),
        "[]".into(),
    ] {
        let (base, server) = serve(vec![("/ref".into(), response(200, &invalid))]).await;
        assert!(matches!(
            local_sync(&base, TEST_BUDGET).await,
            Err(SyncError::InvalidRefResponse)
        ));
        server.await.unwrap();
    }
    for (reply, expected) in [
        (
            "HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 0\r\n\r\n".into(),
            StatusCode::FOUND,
        ),
        (response(429, "limited"), StatusCode::TOO_MANY_REQUESTS),
        (response(403, "limited"), StatusCode::FORBIDDEN),
    ] {
        let (base, server) = serve(vec![("/ref".into(), reply)]).await;
        assert!(
            matches!(local_sync(&base, TEST_BUDGET).await, Err(SyncError::Status(code)) if code == expected)
        );
        server.await.unwrap();
    }
    let (base, server) = serve(vec![
        (
            "/ref".into(),
            response(200, &ref_body(MAIN_REF, "commit", SHA)),
        ),
        (format!("/{SHA}/CN.csv"), response(503, "unavailable")),
        (format!("/{SHA}/CN.csv"), response(503, "unavailable")),
    ])
    .await;
    assert!(matches!(
        local_sync(&base, TEST_BUDGET).await,
        Err(SyncError::Status(StatusCode::SERVICE_UNAVAILABLE))
    ));
    server.await.unwrap();
}

#[tokio::test]
async fn bounds_declared_and_streaming_sizes_and_total_time() {
    let (base, server) = serve(vec![(
        "/ref".into(),
        response(200, &"x".repeat(MAX_REF_BYTES + 1)),
    )])
    .await;
    assert!(matches!(
        local_sync(&base, TEST_BUDGET).await,
        Err(SyncError::TooLarge)
    ));
    server.await.unwrap();
    let client = http_client("127.0.0.1", false, TEST_BUDGET).unwrap();
    let (base, server) = serve(vec![(
        "/".into(),
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n2\r\ncd\r\n0\r\n\r\n"
            .into(),
    )])
    .await;
    assert!(matches!(
        fetch(&client, base, 3).await,
        Err(SyncError::TooLarge)
    ));
    server.await.unwrap();
    for at_raw in [false, true] {
        let partial = "HTTP/1.1 200 OK\r\nContent-Length: 20\r\nX-Hold: yes\r\n\r\na".to_owned();
        let script = if at_raw {
            vec![
                (
                    "/ref".into(),
                    response(200, &ref_body(MAIN_REF, "commit", SHA)),
                ),
                (format!("/{SHA}/CN.csv"), partial),
            ]
        } else {
            vec![("/ref".into(), partial)]
        };
        let (base, server) = serve(script).await;
        assert!(matches!(
            local_sync(&base, Duration::from_millis(100)).await,
            Err(SyncError::Timeout)
        ));
        server.abort();
    }
}

#[tokio::test]
async fn download_failures_and_cas_preserve_last_valid_head() {
    guarded_db::Scope::run(async |scope| {
        verify_http_publication(scope.db()).await;
        Ok(())
    })
    .await
    .unwrap();
}

async fn verify_http_publication(db: &DatabaseConnection) {
    let fixture = include_str!("../../../../tests/fixtures/precision_speed/catalog/valid.csv");
    let changed = include_str!("../../../../tests/fixtures/precision_speed/catalog/changed.csv");
    let timestamp = |seconds| {
        DateTimeUtc::from_timestamp_secs(seconds)
            .unwrap()
            .fixed_offset()
    };
    let ref_ok = || {
        (
            "/ref".into(),
            response(200, &ref_body(MAIN_REF, "commit", SHA)),
        )
    };
    let raw = |reply| (format!("/{SHA}/CN.csv"), reply);
    let (base, server) = serve(vec![
        ref_ok(),
        raw(response(200, fixture)),
        ref_ok(),
        raw(response(200, fixture)),
    ])
    .await;
    let first = publish_from(db, local_sync(&base, TEST_BUDGET), || timestamp(1))
        .await
        .unwrap();
    let repeated = publish_from(db, local_sync(&base, TEST_BUDGET), || timestamp(2))
        .await
        .unwrap();
    assert_eq!(repeated.version, first.version);
    assert_ne!(repeated.revision, first.revision);
    assert_eq!(repeated.last_synced_at, Some(timestamp(2)));
    server.await.unwrap();

    for (script, expect_timeout) in [
        (
            vec![(
                "/ref".into(),
                response(200, &ref_body(MAIN_REF, "tag", SHA)),
            )],
            false,
        ),
        (vec![("/ref".into(), response(429, "limited"))], false),
        (
            vec![
                ref_ok(),
                raw(response(503, "unavailable")),
                raw(response(503, "unavailable")),
            ],
            false,
        ),
        (
            vec![
                ref_ok(),
                raw("HTTP/1.1 200 OK\r\nContent-Length: 20\r\nX-Hold: yes\r\n\r\na".into()),
            ],
            true,
        ),
    ] {
        let (base, server) = serve(script).await;
        let budget = if expect_timeout {
            Duration::from_millis(100)
        } else {
            TEST_BUDGET
        };
        let result = publish_from(db, local_sync(&base, budget), || timestamp(3)).await;
        assert!(result.is_err());
        assert_eq!(matches!(result, Err(SyncError::Timeout)), expect_timeout);
        assert_eq!(Catalog::head(db).await.unwrap(), repeated);
        if expect_timeout {
            server.abort();
        } else {
            server.await.unwrap();
        }
    }

    let (base, server) = serve(vec![ref_ok(), raw(response(200, fixture))]).await;
    let result = publish_from(
        db,
        async {
            let bytes = local_sync(&base, TEST_BUDGET).await?;
            let competing = SyncSnapshot::new(
                "competing".into(),
                changed.as_bytes(),
                timestamp(4),
                parse_csv::nodes(changed.as_bytes())?,
            )?;
            Catalog::publish(db, repeated.revision, competing).await?;
            Ok(bytes)
        },
        || timestamp(5),
    )
    .await;
    assert!(matches!(
        result,
        Err(SyncError::Catalog(CatalogError::Conflict))
    ));
    let head = Catalog::head(db).await.unwrap();
    assert_ne!(head.version, repeated.version);
    assert_eq!(head.last_synced_at, Some(timestamp(4)));
    server.await.unwrap();
}
