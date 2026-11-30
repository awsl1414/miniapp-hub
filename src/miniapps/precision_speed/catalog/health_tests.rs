use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::oneshot,
};

#[allow(clippy::duplicate_mod, reason = "专用单测复用集成测试的 R0 护栏")]
#[path = "../../../../tests/common/db.rs"]
mod db;

const HOST: &str = "probe.example.invalid";
const CA: &[u8] = include_bytes!("health_fixtures/ca.der");
const LEAF: &[u8] = include_bytes!("health_fixtures/leaf.der");
const KEY: &[u8] = include_bytes!("health_fixtures/leaf.key.der");

fn urls(authority: &str) -> EndpointUrls {
    EndpointUrls {
        ping_url: format!("https://{authority}/hello"),
        download_url: format!("https://{authority}/download"),
        upload_url: format!("https://{authority}/upload"),
    }
}

#[test]
fn canonical_origin_is_required_before_dns() {
    assert_eq!(
        endpoint(&urls("PrObE.example.invalid:443")),
        endpoint(&urls(HOST))
    );
    for authority in [
        "127.0.0.1",
        "[::1]",
        "user@probe.example.invalid",
        "probe.example.invalid:0",
    ] {
        assert!(endpoint(&urls(authority)).is_none());
    }
    let mut wrong = urls(HOST);
    wrong.upload_url = "https://other.example.invalid/upload".to_owned();
    assert!(endpoint(&wrong).is_none());
    let mut query = urls(HOST);
    query.ping_url.push_str("?size=1");
    assert!(endpoint(&query).is_none());
}

#[test]
fn validates_every_answer_and_pins_only_one() {
    let v4 = "1.1.1.1:443".parse::<SocketAddr>().unwrap();
    let v6 = "[2606:4700::1]:443".parse::<SocketAddr>().unwrap();
    assert_eq!(public_endpoint([v4, v6].into_iter(), 443), Some(v4));
    assert_eq!(public_endpoint([v6, v4].into_iter(), 443), Some(v6));
    for denied in [
        "0.0.0.0",
        "10.0.0.1",
        "100.64.0.1",
        "127.0.0.1",
        "169.254.169.254",
        "172.16.0.1",
        "192.0.2.1",
        "192.168.0.1",
        "198.18.0.1",
        "198.51.100.1",
        "203.0.113.1",
        "224.0.0.1",
        "::",
        "::1",
        "::ffff:127.0.0.1",
        "::ffff:1.1.1.1",
        "fc00::1",
        "fe80::1",
        "ff02::1",
        "2001:db8::1",
        "2002::1",
        "3fff::1",
        "64:ff9b::1",
    ] {
        let addr = SocketAddr::new(denied.parse().unwrap(), 443);
        assert_eq!(
            public_endpoint([v4, addr].into_iter(), 443),
            None,
            "{denied}"
        );
    }
    assert_eq!(public_endpoint(std::iter::repeat_n(v4, 33), 443), None);
    assert_eq!(public_endpoint([v4].into_iter(), 444), None);
    assert_eq!(public_endpoint(std::iter::empty(), 443), None);
}

#[tokio::test]
async fn private_resolver_answer_never_connects_and_slow_dns_expires() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let url = endpoint(&urls(&format!("{HOST}:{}", addr.port()))).unwrap();
    let result = run_probe(
        url.clone(),
        Instant::now() + REQUEST_BUDGET,
        async |host, port| {
            assert_eq!((host.as_str(), port), (HOST, addr.port()));
            Some(vec![addr])
        },
        async || panic!("不应进入授权后的请求阶段"),
    )
    .await
    .unwrap();
    assert_eq!(result, Some(ProbeResult::Failure));
    assert!(
        tokio::time::timeout(Duration::from_millis(25), listener.accept())
            .await
            .is_err()
    );
    let started = Instant::now();
    let result = run_probe(
        url,
        started + Duration::from_millis(25),
        async |_, _| std::future::pending().await,
        async || panic!("解析已超时"),
    )
    .await
    .unwrap();
    assert_eq!(result, Some(ProbeResult::Failure));
    assert!(started.elapsed() < REQUEST_BUDGET);
    let url = endpoint(&urls(HOST)).unwrap();
    let result = authorize_endpoint(
        &url,
        Instant::now() + REQUEST_BUDGET,
        async |_, port| Some(vec![SocketAddr::new("1.1.1.1".parse().unwrap(), port)]),
        async || Ok(false),
    )
    .await
    .unwrap();
    assert_eq!(result, Authorization::Stale);
}

#[tokio::test]
async fn timed_out_blocking_dns_keeps_all_four_permits_and_the_file_lock() {
    let permits = Arc::new(Semaphore::new(CONCURRENCY));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("health.lock");
    let lock = Arc::new(File::create(&path).unwrap());
    lock.try_lock().unwrap();
    let contender = File::options().read(true).write(true).open(path).unwrap();
    let mut waiting = Vec::new();
    for _ in 0..CONCURRENCY {
        let permit = Arc::new(Arc::clone(&permits).try_acquire_owned().unwrap());
        let file = Arc::clone(&lock);
        let (started, start) = oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel::<()>();
        let mut task = spawn_blocking_answers((permit, file), move || {
            let _ = started.send(());
            let _ = blocked.recv();
            None
        });
        start.await.unwrap();
        assert!(
            tokio::time::timeout(Duration::ZERO, &mut task)
                .await
                .is_err()
        );
        waiting.push((task, release));
    }
    drop(lock);
    assert!(Arc::clone(&permits).try_acquire_owned().is_err());
    assert!(matches!(
        contender.try_lock(),
        Err(std::fs::TryLockError::WouldBlock)
    ));
    // 信号量名额可以先于文件锁释放，必须等待真正的阻塞工作完成再检查两者。
    for (task, release) in waiting {
        drop(release);
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), task)
                .await
                .unwrap()
                .unwrap(),
            None
        );
    }
    assert_eq!(permits.available_permits(), CONCURRENCY);
    contender.try_lock().unwrap();
}

async fn tls_round(
    bind: &str,
    host: &str,
    trust: bool,
    wire: &'static [u8],
) -> (Option<()>, Option<String>) {
    tls_round_with(bind, host, trust, wire, async || {}).await
}

async fn tls_round_with(
    bind: &str,
    host: &str,
    trust: bool,
    wire: &'static [u8],
    during_request: impl AsyncFnOnce(),
) -> (Option<()>, Option<String>) {
    let listener = TcpListener::bind(bind).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let config = rustls::ServerConfig::builder_with_provider(
        rustls::crypto::aws_lc_rs::default_provider().into(),
    )
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(
        vec![LEAF.to_vec().into()],
        rustls::pki_types::PrivatePkcs8KeyDer::from(KEY.to_vec()).into(),
    )
    .unwrap();
    let (tx, rx) = oneshot::channel();
    let server = async {
        let (socket, _) = listener.accept().await.unwrap();
        let Ok(mut tls) = tokio_rustls::TlsAcceptor::from(std::sync::Arc::new(config))
            .accept(socket)
            .await
        else {
            return;
        };
        tx.send(tls.get_ref().1.server_name().unwrap().to_owned())
            .unwrap();
        let mut req = Vec::new();
        while !req.ends_with(b"\r\n\r\n") && req.len() < 1024 {
            req.push(tls.read_u8().await.unwrap());
        }
        let req = std::str::from_utf8(&req).unwrap();
        assert!(req.starts_with("GET /hello HTTP/1.1\r\n"));
        assert!(req.contains(&format!("host: {host}:{}\r\n", addr.port())));
        assert!(!req.contains("authorization:"));
        during_request().await;
        if wire.is_empty() {
            assert_eq!(tls.read(&mut [0]).await.unwrap_or(0), 0);
        } else {
            tls.write_all(wire).await.unwrap();
            tls.shutdown().await.unwrap();
        }
    };
    let url = endpoint(&urls(&format!("{host}:{}", addr.port()))).unwrap();
    let certs = trust.then(|| reqwest::Certificate::from_der(CA).unwrap());
    let probe = async {
        let budget = if wire.is_empty() {
            Duration::from_millis(150)
        } else {
            REQUEST_BUDGET
        };
        tokio::time::timeout(
            budget,
            request_hello(url, addr, client().tls_certs_only(certs)),
        )
        .await
        .unwrap_or(None)
    };
    let (_, result) = tokio::time::timeout(REQUEST_BUDGET, async { tokio::join!(server, probe) })
        .await
        .unwrap();
    (result, rx.await.ok())
}

#[tokio::test]
async fn pinned_tls_preserves_sni_and_hostname_on_both_families() {
    const OK: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nhello\n";
    for addr in ["127.0.0.1:0", "[::1]:0"] {
        assert_eq!(
            tls_round(addr, HOST, true, OK).await,
            (Some(()), Some(HOST.to_string()))
        );
    }
    assert_eq!(
        tls_round("127.0.0.1:0", "wrong.example.invalid", true, OK).await,
        (None, None)
    );
    assert_eq!(
        tls_round("127.0.0.1:0", HOST, false, OK).await,
        (None, None)
    );
}

#[tokio::test]
async fn reservation_is_durable_deduplicated_and_observations_stay_fenced() {
    use super::super::{ApprovalEvidence, CatalogNode, Suspension, SyncSnapshot};
    use crate::platform::applications::{Binding, ensure_bindings};
    use sea_orm::{ConnectionTrait, DbBackend, Statement, prelude::Uuid};

    db::Scope::run(async |scope| {
        let db = scope.db();
        let app = AppId::new(Uuid::from_u128(1)).unwrap();
        let other = AppId::new(Uuid::from_u128(2)).unwrap();
        let apps = &[app, other];
        ensure_bindings(db, &[
            Binding::new(app, "h2c-app".into(), "h2c-app".into()).unwrap(),
            Binding::new(other, "h2c-other".into(), "h2c-other".into()).unwrap(),
        ]).await.unwrap();
        let original = urls(HOST);
        let same = urls("PrObE.example.invalid:443");
        let next = urls("changed.example.invalid");
        let endpoint = endpoint(&original).unwrap();
        let now = wall_time() - Duration::from_secs(10);
        let publish = |main: EndpointUrls, bytes: &'static [u8]| async move {
            let node = |urls| CatalogNode { country_code: "CN".into(), province: None, city: None, operator: None, urls };
            Catalog::publish(db, Catalog::head(db).await.unwrap().revision,
                SyncSnapshot::new("synthetic".into(), bytes, now,
                    [("main".into(), node(main)), ("alias".into(), node(urls("PrObE.example.invalid:443")))]).unwrap()).await.unwrap()
        };
        let head = publish(original.clone(), b"original").await;
        let evidence = |limit| ApprovalEvidence { mainland_exit_ref: "synthetic".into(),
            free_operator_permission_ref: "synthetic".into(), max_probes_per_hour: limit,
            wechat_registration_ref: "synthetic".into(), device_acceptance_ref: "synthetic".into(),
            valid_until: now + Duration::from_secs(3600) };
        Catalog::approve(db, app, "main", &original, evidence(6), now).await.unwrap();
        Catalog::approve(db, other, "alias", &same, evidence(1), now).await.unwrap();
        let second_db = scope.reconnect().await?;
        let (first, second) = tokio::join!(
            Catalog::reserve_health_probe(db, apps, &endpoint, head.revision),
            Catalog::reserve_health_probe(&second_db, apps, &endpoint, head.revision),
        );
        let mut claims = first.unwrap();
        claims.extend(second.unwrap());
        assert_eq!(claims.len(), 2);
        assert!(still_current(db, &endpoint, head.revision, &claims).await.unwrap());
        assert!(Catalog::reserve_health_probe(&second_db, apps, &endpoint, head.revision).await.unwrap().is_empty());
        db.execute_unprepared("UPDATE precision_speed_probe_budgets SET reserved_at = ARRAY[clock_timestamp() - interval '11 minutes']").await?;
        assert!(Catalog::reserve_health_probe(&second_db, &[app], &endpoint, head.revision).await.unwrap().is_empty());
        db.execute_unprepared("UPDATE precision_speed_probe_budgets SET reserved_at = ARRAY[clock_timestamp() + interval '1 minute']").await?;
        assert!(Catalog::reserve_health_probe(db, apps, &endpoint, head.revision).await.unwrap().is_empty());
        let target = claims.iter().find(|target| target.app == app).unwrap();
        let other_target = claims.iter().find(|target| target.app == other).unwrap();
        let success = ProbeResult::Success { latency_ms: 2 };
        for (step, result, visible) in [(1, success, true), (2, ProbeResult::Failure, true),
            (3, ProbeResult::Failure, true), (4, ProbeResult::Failure, false),
            (5, success, false), (6, success, true)] {
            let at = now + Duration::from_secs(step);
            assert_eq!(Catalog::record_probe(db, target, at, at, result).await.unwrap(), Observation::Recorded);
            assert_eq!(Catalog::read_candidates(db, app, at, None).await.unwrap().is_some(), visible);
            assert!(Catalog::read_candidates(db, other, at, None).await.unwrap().is_none());
        }
        let later = now + Duration::from_secs(7);
        assert_eq!(Catalog::record_probe(db, target, now, later, success).await.unwrap(), Observation::Stale);
        assert!(Catalog::read_candidates(db, app, later + Duration::from_secs(1800), None).await.unwrap().is_none());
        let mut new_head = None;
        let result = authorize_endpoint(&endpoint, Instant::now() + REQUEST_BUDGET,
            async |_, port| {
                new_head = Some(tokio::time::timeout(Duration::from_secs(1), publish(next, b"changed")).await.unwrap());
                Some(vec![SocketAddr::new("1.1.1.1".parse().unwrap(), port)])
            }, async || still_current(&second_db, &endpoint, head.revision, &claims).await).await.unwrap();
        let new_head = new_head.unwrap();
        assert_eq!(result, Authorization::Stale);
        assert!(Catalog::read_candidates(db, app, later, None).await.unwrap().is_none());
        assert!(!still_current(db, &endpoint, head.revision, &claims).await.unwrap());
        assert!(Catalog::reserve_health_probe(db, apps, &endpoint, head.revision).await.unwrap().is_empty());
        let rolled = Catalog::rollback(db, new_head.revision, head.version.unwrap()).await.unwrap();
        let mut in_flight = claims.clone();
        for target in &mut in_flight {
            target.revision = rolled.revision;
            target.last_observed_at = Catalog::probe_targets(db, target.app, later).await.unwrap()[0].last_observed_at;
        }
        assert!(still_current(db, &endpoint, rolled.revision, &in_flight).await.unwrap());
        let result = authorize_endpoint(&endpoint, Instant::now() + REQUEST_BUDGET,
            async |_, port| {
                assert!(tokio::time::timeout(Duration::from_secs(1), Catalog::suspend(
                    &second_db, app, "main", &original, Suspension::Revoked,
                )).await.unwrap().unwrap());
                Some(vec![SocketAddr::new("1.1.1.1".parse().unwrap(), port)])
            }, async || still_current(db, &endpoint, rolled.revision, &in_flight).await).await.unwrap();
        assert_eq!(result, Authorization::Stale);
        let revoked = in_flight.iter().find(|target| target.app == app).unwrap();
        assert_eq!(Catalog::record_probe(db, revoked, later, later, success).await.unwrap(), Observation::Stale);
        for stale in [target, other_target] {
            assert_eq!(Catalog::record_probe(db, stale, later, later, success).await.unwrap(), Observation::Stale);
        }
        assert!(Catalog::read_candidates(db, app, later, None).await.unwrap().is_none());
        let budget_count = db.query_one_raw(Statement::from_string(DbBackend::Postgres,
            "SELECT count(*) AS n FROM precision_speed_probe_budgets")).await?.unwrap();
        assert_eq!(budget_count.try_get::<i64>("", "n")?, 1);
        db.execute_unprepared("UPDATE precision_speed_probe_budgets SET reserved_at = ARRAY[clock_timestamp() - interval '61 minutes']").await?;
        let head = Catalog::head(db).await.unwrap();
        let remaining = Catalog::reserve_health_probe(db, apps, &endpoint, head.revision).await.unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].app, other);
        let counts = write_results(db, remaining, wall_time(), success).await.unwrap();
        assert_eq!((counts.recorded, counts.stale, counts.failed), (1, 0, 0));
        assert!(Catalog::read_candidates(db, other, wall_time(), None).await.unwrap().is_some());
        assert!(Catalog::read_candidates(db, app, wall_time(), None).await.unwrap().is_none());
        db.execute_unprepared("UPDATE precision_speed_probe_budgets SET reserved_at = ARRAY[clock_timestamp() - interval '61 minutes']").await?;
        let dir = tempfile::tempdir()?;
        let slot = Arc::new(File::create(dir.path().join("slot"))?);
        slot.try_lock().unwrap();
        let before = Instant::now();
        let timeout = run_one(db, &[other], (endpoint.clone(), head.revision), (before, wall_time()), Arc::clone(&slot),
            async |_, _, _| std::future::pending().await).await.unwrap().unwrap();
        assert_eq!((timeout.recorded, timeout.failed), (1, 1));
        assert!(before.elapsed() >= REQUEST_BUDGET);
        assert!(run_one(&second_db, &[other], (endpoint.clone(), head.revision), (Instant::now(), wall_time()), slot,
            async |_, _, _| panic!("已保留额度不能在重启后补跑")).await.unwrap().is_none());

        let in_flight = Catalog::probe_targets(db, other, wall_time()).await.unwrap();
        let (reply, _) = tls_round_with("127.0.0.1:0", HOST, true,
            b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nhello\n",
            async || {
                assert!(Catalog::suspend(&second_db, other, "alias", &same, Suspension::Revoked).await.unwrap());
                assert!(Catalog::read_candidates(&second_db, other, wall_time(), None).await.unwrap().is_none());
            }).await;
        assert_eq!(reply, Some(()));
        let late = write_results(db, in_flight, wall_time(), success).await.unwrap();
        assert_eq!((late.recorded, late.stale), (0, 1));
        assert!(Catalog::read_candidates(db, other, wall_time(), None).await.unwrap().is_none());
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn refuses_redirect_and_unbounded_or_incorrect_payload() {
    assert_eq!(
        tls_round("127.0.0.1:0", HOST, true, b"").await,
        (None, Some(HOST.to_string()))
    );
    for response in [
        b"HTTP/1.1 302 Found\r\nLocation: /download\r\nContent-Length: 0\r\n\r\n".as_slice(),
        b"HTTP/1.1 200 OK\r\nContent-Length: 999999\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n7\r\nhello\n!\r\n0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nContent-Encoding: gzip\r\n\r\nhello\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nHELLO\n",
    ] {
        assert_eq!(
            tls_round("127.0.0.1:0", HOST, true, response).await,
            (None, Some(HOST.to_string()))
        );
    }
}
