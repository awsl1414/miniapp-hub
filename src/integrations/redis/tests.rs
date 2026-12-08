use std::{error::Error, io::Write, net::TcpListener};

#[path = "../../../tests/fixtures/redis.rs"]
mod fixture;
use fixture::Fixture;

use redis::{AsyncCommands, SetExpiry, SetOptions};

use super::*;

fn uri(scheme: &str, userinfo: &str, authority: &str) -> String {
    format!("{scheme}://{userinfo}@{authority}")
}

fn assert_invalid(input: &str, transport: RedisTransport) {
    assert!(matches!(
        validated_client(input, transport),
        Err(RedisFailure::InvalidConfig)
    ));
}

#[test]
fn endpoint_requires_db_zero_and_safe_transport() {
    const ACL: &str = "fixture:standalone%3A%40secret";
    use RedisTransport::{Development, TlsOnly};

    for authority in ["127.0.0.1:16379", "[::1]:16379", "10.123.0.1:6379/0"] {
        assert!(validated_client(&uri("redis", ACL, authority), Development).is_ok());
        assert_invalid(&uri("redis", ACL, authority), TlsOnly);
    }
    assert!(validated_client(&uri("rediss", ACL, "cache.example.invalid"), TlsOnly).is_ok());
    for authority in [
        "cache.example.invalid",
        "203.0.113.1",
        "0.0.0.0",
        "127.1",
        "127.0.0.1:0",
        "127.0.0.1/1",
        "127.0.0.1/?protocol=3",
        "127.0.0.1/#insecure",
        "127.0.0.1/\n",
    ] {
        assert_invalid(&uri("redis", ACL, authority), Development);
    }
    assert_invalid(
        &uri("rediss", ACL, "cache.example.invalid/#insecure"),
        TlsOnly,
    );
    for userinfo in [
        "fixture",
        ":fake",
        "default:fake",
        "%64efault:fake",
        "fixture:",
        "fixture:%20",
    ] {
        assert_invalid(&uri("rediss", userinfo, "cache.example.invalid"), TlsOnly);
    }
    assert_invalid(&uri("valkey", ACL, "127.0.0.1"), Development);
}

#[test]
fn default_user_is_limited_to_development_ip_literals() {
    use RedisTransport::{Development, TlsOnly};
    for userinfo in [":fake%3A%40", "default:fake%3A%40", "%64efault:fake%3A%40"] {
        for scheme in ["redis", "rediss"] {
            for host in [
                "127.0.0.1",
                "[::1]",
                "10.123.0.1",
                "172.16.0.1",
                "192.168.0.1",
            ] {
                let input = uri(scheme, userinfo, host);
                let client = validated_client(&input, Development).unwrap();
                let credentials = client.get_connection_info().redis_settings();
                assert_eq!(credentials.username(), Some("default"));
                assert_eq!(credentials.password(), Some("fake:@"));
                assert_invalid(&input, TlsOnly);
            }
            for host in ["localhost", "cache.example.invalid", "203.0.113.1"] {
                assert_invalid(&uri(scheme, userinfo, host), Development);
            }
        }
    }
    for userinfo in [":", ":%20", "default:", "%20:fake"] {
        assert_invalid(&uri("redis", userinfo, "127.0.0.1"), Development);
    }
}

#[test]
fn redis_details_are_not_included_in_error_format_or_source() {
    let marker = "fixture-secret-marker";
    let raw = RedisError::from((
        ErrorKind::Server(ServerErrorKind::ResponseError),
        "synthetic server error",
        marker.to_owned(),
    ));
    let error = classify(raw);
    assert_eq!(error, RedisFailure::Response);
    assert!(!format!("{error:?} {error} {error:#}").contains(marker));
    assert!(error.source().is_none());
}

impl Fixture {
    async fn ready(&mut self) -> Redis {
        self.start();
        let uri = self.uri("probe", &self.password);
        for _ in 0..10 {
            assert!(self.child.as_mut().unwrap().try_wait().unwrap().is_none());
            match Redis::connect(&uri, RedisTransport::Development).await {
                Ok(redis) => return redis,
                Err(RedisFailure::Unavailable) => {
                    tokio::time::sleep(Duration::from_millis(30)).await
                }
                Err(other) => panic!("独立 Redis 试验启动失败：{other}"),
            }
        }
        panic!("独立 Redis 试验未就绪");
    }
}

#[tokio::test]
#[ignore = "需要显式指定 redis-server，仅启动独立回环实例"]
async fn password_only_and_explicit_default_authenticate_as_default() {
    let mut fixture = Fixture::new(true);
    fixture.ready().await;
    let default_password = format!("{}-default", fixture.password);
    for user in ["", "default"] {
        assert!(
            Redis::connect(
                &fixture.uri(user, &default_password),
                RedisTransport::Development
            )
            .await
            .is_ok()
        );
        assert_eq!(
            Redis::connect(
                &fixture.uri(user, &fixture.password),
                RedisTransport::Development
            )
            .await
            .err(),
            Some(RedisFailure::Authentication)
        );
    }
    assert_eq!(
        Redis::connect(
            &fixture.uri("probe", &default_password),
            RedisTransport::Development
        )
        .await
        .err(),
        Some(RedisFailure::Authentication)
    );
}

#[tokio::test]
#[ignore = "需要显式指定 redis-server，仅启动独立回环实例"]
async fn authenticated_ping_permissions_and_recovery() {
    let mut fixture = Fixture::new(false);
    let redis = fixture.ready().await;
    let (first, second, third) = tokio::join!(
        redis.ping_before(OPERATION),
        redis.ping_before(OPERATION),
        redis.ping_before(OPERATION),
    );
    assert_eq!((first, second, third), (Ok(()), Ok(()), Ok(())));
    for (user, password, expected) in [
        (
            "probe",
            "wrong-fixture-secret",
            RedisFailure::Authentication,
        ),
        (
            "unknown",
            fixture.password.as_str(),
            RedisFailure::Authentication,
        ),
        (
            "denied",
            fixture.password.as_str(),
            RedisFailure::Permission,
        ),
    ] {
        assert_eq!(
            Redis::connect(&fixture.uri(user, password), RedisTransport::Development)
                .await
                .err(),
            Some(expected),
        );
    }

    fixture.stop();
    assert_eq!(
        redis.ping_before(OPERATION).await,
        Err(RedisFailure::Unavailable)
    );
    assert_eq!(
        Redis::connect(
            &fixture.uri("probe", &fixture.password),
            RedisTransport::Development
        )
        .await
        .err(),
        Some(RedisFailure::Unavailable),
    );

    let stalled = TcpListener::bind(("127.0.0.1", fixture.port)).unwrap();
    let started = std::time::Instant::now();
    let result = match redis.ping_before(OPERATION).await {
        Err(RedisFailure::Unavailable) => redis.ping_before(OPERATION).await,
        result => result,
    };
    assert_eq!(result, Err(RedisFailure::Timeout));
    assert!(started.elapsed() < Duration::from_secs(1));
    drop(stalled);

    fixture.start();
    for _ in 0..20 {
        match redis.ping_before(OPERATION).await {
            Ok(()) => return,
            Err(RedisFailure::Unavailable | RedisFailure::Timeout) => {
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
            Err(other) => panic!("独立 Redis 试验重连失败：{other}"),
        }
    }
    panic!("原有 Redis 句柄未恢复");
}

#[tokio::test]
#[ignore = "需要显式指定 redis-server，仅启动独立回环实例"]
async fn acl_separates_environment_application_and_purpose() {
    let mut fixture = Fixture::new(false);
    fixture.ready().await;
    assert_eq!(
        Redis::connect(
            &fixture.uri("keys", &fixture.password),
            RedisTransport::Development
        )
        .await
        .err(),
        Some(RedisFailure::Authentication),
    );
    let client = validated_client(
        &fixture.uri("keys", &format!("{}-keys", fixture.password)),
        RedisTransport::Development,
    )
    .unwrap();
    let mut connection = client.get_multiplexed_async_connection().await.unwrap();
    let suffix = fixture
        .work
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_ascii_lowercase()
        .replace('.', "");
    let own = format!("miniapp-hub:test:sample:probe:v1:{suffix}");
    connection
        .set_options::<_, _, ()>(
            &own,
            "fixture-value",
            SetOptions::default().with_expiration(SetExpiry::EX(20)),
        )
        .await
        .unwrap();
    let own_value: String = connection.get(&own).await.unwrap();
    assert_eq!(own_value, "fixture-value");
    for (env, app, purpose) in [
        ("development", "sample", "probe"),
        ("test", "sample-other", "probe"),
        ("test", "sample", "probe-other"),
    ] {
        let outside = format!("miniapp-hub:{env}:{app}:{purpose}:v1:{suffix}");
        assert_eq!(
            connection
                .get::<_, Option<String>>(outside)
                .await
                .map_err(classify),
            Err(RedisFailure::Permission)
        );
    }
    assert_eq!(connection.del::<_, usize>(&own).await.unwrap(), 1);
}

#[tokio::test]
#[ignore = "需要通过 SSL_CERT_FILE 注入独立试验 CA，并提供试验服务器证书和私钥"]
async fn tls_requires_a_trusted_matching_endpoint() {
    let mut fixture = Fixture::new(false);
    for (file, variable) in [
        ("cert.pem", "MINIAPP_TEST_REDIS_CERT"),
        ("key.pem", "MINIAPP_TEST_REDIS_KEY"),
        ("ca.pem", "SSL_CERT_FILE"),
    ] {
        let value = std::env::var_os(variable).expect("缺少 Redis TLS 试验文件");
        std::fs::copy(value, fixture.work.path().join(file)).unwrap();
    }
    let mut config = std::fs::OpenOptions::new()
        .append(true)
        .open(fixture.work.path().join("redis.conf"))
        .unwrap();
    writeln!(config, "port 0\ntls-port {}\ntls-cert-file cert.pem\ntls-key-file key.pem\ntls-ca-cert-file ca.pem\ntls-auth-clients no", fixture.port).unwrap();
    drop(config);
    fixture.start();
    let target = |host| {
        uri(
            "rediss",
            &format!("probe:{}", fixture.password),
            &format!("{host}:{}", fixture.port),
        )
    };
    let mut ready = false;
    for _ in 0..10 {
        assert!(
            fixture
                .child
                .as_mut()
                .unwrap()
                .try_wait()
                .unwrap()
                .is_none()
        );
        match Redis::connect(&target("127.0.0.1"), RedisTransport::TlsOnly).await {
            Ok(redis) => {
                assert_eq!(redis.ping_before(OPERATION).await, Ok(()));
                ready = true;
                break;
            }
            Err(RedisFailure::Unavailable) => tokio::time::sleep(Duration::from_millis(30)).await,
            Err(other) => panic!("独立 Redis TLS 试验启动失败：{other}"),
        }
    }
    assert!(ready);
    assert_eq!(
        Redis::connect(&target("localhost"), RedisTransport::TlsOnly)
            .await
            .err(),
        Some(RedisFailure::Unavailable)
    );
}

#[tokio::test]
async fn unresponsive_handshake_hits_a_deadline() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let target = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    let started = std::time::Instant::now();
    let result = Redis::connect(
        &uri("redis", "probe:fixture-only", &target),
        RedisTransport::Development,
    )
    .await;
    assert_eq!(result.err(), Some(RedisFailure::Timeout));
    assert!(started.elapsed() < Duration::from_secs(4));
    drop(listener);
}
