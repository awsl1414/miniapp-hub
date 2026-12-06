#[path = "common/db.rs"]
mod db;
#[path = "common/lock_order.rs"]
mod lock_order;
#[path = "fixtures/precision_speed/domain_missing_migrations.rs"]
mod migrations;
#[allow(dead_code, reason = "复用事实模块，未接线入口由目录事实专属测试覆盖")]
#[path = "../src/miniapps/precision_speed/catalog/publication_gate.rs"]
mod publication_gate;

use migration::MigratorTrait;
use miniapp_hub::{log_warn, miniapps, platform, telemetry};
use platform::applications::{AppId, Binding};
use publication_gate::{
    Budget, EndpointFacts,
    publication_facts::{domain_missing::*, *},
};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DbBackend, Statement, TransactionTrait, prelude::Uuid,
};
use std::cell::Cell;

const DEADLINE: u64 = 1000;

fn binding(n: u128) -> Binding {
    Binding::new(
        AppId::new(Uuid::from_u128(n)).unwrap(),
        format!("fixture-{n}"),
        format!("fixture-wechat-{n}"),
    )
    .unwrap()
}

fn authority(binding: &Binding) -> Authority<'_> {
    Authority {
        binding,
        catalog_source: "fixture-catalog",
        domain_source: "fixture-domains",
    }
}

fn batch(prefix: &str, generation: i64) -> Batch {
    Batch {
        generation,
        batch_id: format!("{prefix}-{generation}"),
        observed_at_ms: 100 + u64::try_from(generation).unwrap(),
        expires_at_ms: Some(DEADLINE),
    }
}

fn member(n: usize, port: u16, request: bool, explicit_443: bool) -> Member {
    Member {
        id: format!("fixture-{n}"),
        label: "合成站点".into(),
        operator: None,
        province: None,
        city: None,
        lat: None,
        lon: None,
        adapter_id: "fixture-adapter".into(),
        socket_url: format!("wss://NODE.example.invalid:{port}/socket?not-for-storage=fixture"),
        download_url: format!("https://node.example.invalid:{port}/download"),
        upload_url: format!("https://node.example.invalid:{port}/upload"),
        control: if request {
            ControlFact::HttpsRequest {
                url: format!(
                    "https://node.example.invalid{}/select?not-for-storage=fixture",
                    if explicit_443 { ":443" } else { "" }
                ),
            }
        } else {
            ControlFact::Socket
        },
    }
}

fn endpoint_facts(binding: &Binding, member: &Member, port: u16) -> EndpointFacts {
    EndpointFacts {
        app_id: binding.wechat_app_id().into(),
        node_id: member.id.clone(),
        endpoint_revision: "fixture-endpoint-1".into(),
        adapter_id: member.adapter_id.clone(),
        endpoint_fingerprint: member.endpoints().fingerprint(),
        socket_port: port,
        expires_at_ms: DEADLINE,
        payload_limits: Budget {
            selection_max_ms: 1,
            selection_max_requests: 1,
            download_max_ms: 1,
            upload_max_ms: 1,
            download_max_bytes: 1,
            upload_max_bytes: 1,
            total_max_bytes: 2,
        },
    }
}

fn columns(request: &[&str], socket: &[&str]) -> DomainColumns {
    DomainColumns {
        requestdomain: request.iter().map(ToString::to_string).collect(),
        wsrequestdomain: socket.iter().map(ToString::to_string).collect(),
    }
}

async fn catalog(
    db: &DatabaseConnection,
    a: &Authority<'_>,
    n: i64,
    members: &[Member],
    now: u64,
) -> Publication {
    publish(
        db,
        a,
        (n > 1).then_some(n - 1),
        &batch("c", n),
        ConfirmedInput::Catalog(members),
        || Ok(now),
    )
    .await
    .unwrap()
}

async fn domains(
    db: &DatabaseConnection,
    a: &Authority<'_>,
    expected: ExpectedHeads,
    n: i64,
    fields: &DomainColumns,
    endpoint_facts: Vec<EndpointFacts>,
) -> Result<Publication, StoreError> {
    publish_confirmed_domains(
        db,
        a,
        expected,
        &batch("d", n),
        fields,
        || Ok(300 + u64::try_from(n).unwrap()),
        async |_, _| Ok(endpoint_facts),
    )
    .await
}

async fn visible(db: &DatabaseConnection, a: &Authority<'_>) -> Vec<MissingEvent> {
    current_missing(db, a, 500, 0, 20).await.unwrap().unwrap()
}

async fn count(db: &DatabaseConnection, filter: &str) -> i64 {
    db.query_one_raw(Statement::from_string(
        DbBackend::Postgres,
        format!("SELECT count(*) FROM precision_speed_domain_missing WHERE {filter}"),
    ))
    .await
    .unwrap()
    .unwrap()
    .try_get_by_index(0)
    .unwrap()
}

#[tokio::test]
async fn persistent_missing_restoration_and_recurrence() {
    db::Scope::run_with::<migrations::DomainMissing, _>(async |scope| {
        let db = scope.db();
        let ab = binding(1);
        let bb = binding(2);
        let a = authority(&ab);
        let b = authority(&bb);
        let members = [member(1, 8443, true, true), member(2, 8443, true, false), member(3, 9443, false, false)];
        assert_eq!(catalog(db, &a, 1, &members, 150).await, Publication::Applied);
        assert_eq!(catalog(db, &b, 1, &members, 150).await, Publication::Applied);
        let pa = || vec![endpoint_facts(&ab, &members[0], 8443), endpoint_facts(&ab, &members[1], 8443), endpoint_facts(&ab, &members[2], 9443)];
        let heads = |domains| ExpectedHeads { catalog: 1, domains };
        let empty = columns(&[], &[]);
        // 吞吐端点（download/upload）与 socket 同主机同端口，也必须登记在
        // requestdomain：客户端用 wx.request 发起下载与上传。覆盖键因此包含
        // 每个节点实际使用的 HTTPS 端口。
        let restored = columns(&["https://node.example.invalid", "https://node.example.invalid:443",
            "https://node.example.invalid:8443", "https://node.example.invalid:9443"],
            &["wss://NODE.example.invalid:444"]);
        assert_eq!(domains(db, &a, heads(None), 1, &empty, pa()).await.unwrap(), Publication::Applied);
        assert_eq!(domains(db, &b, heads(None), 1, &empty, vec![endpoint_facts(&bb, &members[0], 8443)]).await.unwrap(), Publication::Applied);
        let b_missing = visible(db, &b).await;
        // 只给 m1 的端点事实：ws 8443、request :8443、request :443 三条缺失。
        assert_eq!(b_missing.len(), 3);
        assert_eq!(domains(db, &b, heads(Some(1)), 2, &restored, vec![endpoint_facts(&bb, &members[0], 8443)]).await.unwrap(), Publication::Applied);
        assert!(visible(db, &b).await.is_empty());
        let initial = visible(db, &a).await;
        let mut keys = initial.iter().map(|e| (e.column, e.port, e.impact)).collect::<Vec<_>>();
        keys.sort_unstable();
        assert_eq!(keys, [
            ("requestdomain", None, 1), ("requestdomain", Some(443), 1),
            ("requestdomain", Some(8443), 2), ("requestdomain", Some(9443), 1),
            ("wsrequestdomain", Some(8443), 2), ("wsrequestdomain", Some(9443), 1),
        ]);
        assert!(initial.iter().all(|e| e.host == "node.example.invalid"));
        assert_eq!(current_missing(db, &a, 500, initial[0].id, 1).await.unwrap().unwrap(), initial[1..2]);
        assert!(current_missing(db, &a, DEADLINE, 0, 20).await.unwrap().is_none());
        assert_eq!(domains(db, &a, heads(Some(1)), 1, &empty, vec![]).await.unwrap(), Publication::Replay);
        assert_eq!(visible(db, &a).await, initial);
        assert!(serde_json::from_str::<DomainColumns>(r#"{"requestdomain":[]}"#).is_err());
        let wrong_column = columns(&["wss://node.example.invalid"], &[]);
        assert!(matches!(domains(db, &a, heads(Some(1)), 2, &wrong_column, pa()).await, Err(StoreError::InvalidInput)));
        assert!(matches!(domains(db, &a, heads(Some(1)), 2, &restored, vec![endpoint_facts(&bb, &members[0], 8443)]).await, Err(StoreError::InvalidInput)));
        let wrong_authority = Authority { domain_source: "fixture-other", ..authority(&ab) };
        assert_eq!(domains(db, &wrong_authority, heads(Some(1)), 2, &restored, pa()).await.unwrap(), Publication::Conflict);
        let shared = columns(&["https://node.example.invalid"], &[]);
        assert_eq!(domains(db, &a, heads(Some(1)), 2, &shared, vec![endpoint_facts(&ab, &members[0], 8443)]).await.unwrap(), Publication::Applied);
        let ongoing = visible(db, &a).await;
        // shared 只登记隐含 443，且只给 m1 的端点事实：:443 与 :8443 两条
        // request 与 ws 8443 都仍缺失；其余节点的覆盖随空双栏一并失效，按
        // 「仍可见的开放事件」计为 3 条。
        assert_eq!(ongoing.len(), 3);
        for event in &ongoing {
            assert!(initial.iter().any(|old| old.id == event.id && old.port == event.port));
            assert_eq!(event.impact, 1);
        }
        assert!(ongoing.iter().any(|e| e.column == "requestdomain" && e.port == Some(443)));
        assert_eq!(count(db, "restored_domain_generation IS NULL").await, 6);
        assert_eq!(domains(db, &a, heads(Some(1)), 3, &restored, pa()).await.unwrap(), Publication::Superseded);
        assert_eq!(domains(db, &a, heads(Some(2)), 1, &restored, pa()).await.unwrap(), Publication::Superseded);
        assert_eq!(visible(db, &a).await, ongoing);
        assert_eq!(catalog(db, &a, 2, &[], 205).await, Publication::Applied);
        assert!(visible(db, &a).await.is_empty());
        assert_eq!(domains(db, &a, heads(Some(2)), 3, &restored, pa()).await.unwrap(), Publication::Superseded);
        assert_eq!(domains(db, &a, ExpectedHeads { catalog: 2, domains: Some(2) }, 3, &restored, vec![]).await.unwrap(), Publication::Applied);
        // 无端点事实时没有覆盖键被观察到，6 条开放事件不关闭也不新增。
        assert_eq!(count(db, "restored_domain_generation IS NULL").await, 6);
        assert_eq!(catalog(db, &a, 3, &members, 206).await, Publication::Applied);
        let next = |domains| ExpectedHeads { catalog: 3, domains: Some(domains) };
        assert_eq!(domains(db, &a, next(3), 4, &restored, pa()).await.unwrap(), Publication::Applied);
        assert!(visible(db, &a).await.is_empty());
        // 第 4 代补齐关闭 a 的 6 条；第 2 代关闭 b 的 3 条（ws 8443 与 :443、:8443 两条 request）。
        assert_eq!(count(db, "restored_domain_generation = 4").await, 6);
        assert_eq!(count(db, "restored_domain_generation = 2").await, 3);
        assert_eq!(domains(db, &a, next(4), 5, &empty, pa()).await.unwrap(), Publication::Applied);
        let reader = scope.reconnect().await?;
        let recurrence = visible(&reader, &a).await;
        assert!(recurrence.iter().all(|e| !initial.iter().any(|old| old.id == e.id)));
        // 空双栏重新打开的覆盖键：ws 8443/9443、request :8443/:443/:9443 及隐含 443。
        assert_eq!(recurrence.len(), 6);
        assert_eq!(count(&reader, "first_domain_generation = 5 AND restored_domain_generation IS NULL").await, 6);
        assert_eq!(count(&reader, "row_to_json(precision_speed_domain_missing)::text LIKE '%not-for-storage%' OR row_to_json(precision_speed_domain_missing)::text LIKE '%://%'").await, 0);
        reader.close().await?;
        migrations::DomainMissing::down(db, Some(1)).await?;
        let relations = db.query_one_raw(Statement::from_string(DbBackend::Postgres,
            "SELECT to_regclass('precision_speed_domain_missing') IS NULL AND to_regclass('precision_speed_fact_heads') IS NOT NULL"))
            .await?.unwrap().try_get_by_index::<bool>(0)?;
        assert!(relations);
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn pending_write_is_invisible_and_blocks_catalog_then_rolls_back_on_unknown() {
    db::Scope::run_with::<migrations::DomainMissing, _>(async |scope| {
        let writer = scope.db();
        let reader = scope.reconnect().await?;
        let binding = binding(1);
        let a = authority(&binding);
        let member = member(1, 8443, false, false);
        let members = [member.clone()];
        let empty = columns(&[], &[]);
        // 补齐必须同时覆盖 ws 与吞吐端点，否则只关掉一半事件。
        let restored = columns(&["https://node.example.invalid:8443"], &["wss://node.example.invalid"]);
        let heads = ExpectedHeads { catalog: 1, domains: Some(1) };
        assert_eq!(catalog(writer, &a, 1, &members, 150).await, Publication::Applied);
        assert_eq!(domains(writer, &a, ExpectedHeads { catalog: 1, domains: None }, 1, &empty,
            vec![endpoint_facts(&binding, &member, 8443)]).await.unwrap(), Publication::Applied);
        let original = visible(&reader, &a).await;
        // 节点只有 WS 与吞吐端点：ws 8443 与 request :8443 各一条。
        assert_eq!(original.len(), 2);
        let expired = Batch { expires_at_ms: Some(399), ..batch("d", 2) };
        let reject = publish_confirmed_domains(writer, &a, ExpectedHeads { catalog: 1, domains: Some(1) }, &expired, &restored, || Ok(400),
            async |_, _| panic!("过期批次不得进入许可读取")).await;
        assert!(matches!(reject, Err(StoreError::InvalidInput)));
        assert_eq!(visible(&reader, &a).await, original);
        let (locked, lock_observed) = tokio::sync::oneshot::channel();
        let next = batch("d", 2);
        let contender = async {
            lock_observed.await.unwrap();
            catalog(&reader, &a, 2, &members, 500).await
        };
        let (failed, switched) = tokio::join!(
            publish_confirmed_domains(writer, &a, heads, &next, &restored, || Ok(400), async |txn, facts| {
                assert_eq!(facts.domains.batch.generation, 2);
                assert_eq!(visible(&reader, &a).await, original);
                locked.send(()).unwrap();
                let waiter = lock_order::wait_for_blocker(writer, txn, "SELECT generation FROM precision_speed_fact_heads").await;
                eprintln!("pg_blocking_pids 确认目录发布阻塞，等待连接 {waiter}");
                Err(StoreError::Inconsistent("fixture_injected_failure"))
            }), contender,
        );
        assert!(matches!(failed, Err(StoreError::Inconsistent(_))));
        assert_eq!(switched, Publication::Applied);
        assert_eq!(observed_generation(&reader, &a, Stream::Domains).await.unwrap(), Some(1));
        assert_eq!(count(&reader, "restored_domain_generation IS NULL AND last_domain_generation = 1").await, 2);
        assert!(visible(&reader, &a).await.is_empty());

        writer.execute_unprepared(
            "CREATE FUNCTION fixture_reject_commit() RETURNS trigger LANGUAGE plpgsql AS
                 'BEGIN RAISE EXCEPTION ''fixture commit rejected''; END';
             CREATE CONSTRAINT TRIGGER fixture_reject_commit AFTER UPDATE ON precision_speed_domain_missing
                 DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION fixture_reject_commit();",
        ).await?;
        let failed = publish_confirmed_domains(writer, &a, ExpectedHeads { catalog: 2, domains: Some(1) }, &next, &restored, || Ok(501),
            async |_, _| Ok(vec![endpoint_facts(&binding, &member, 8443)])).await;
        assert!(matches!(failed, Err(StoreError::CommitUnknown(_))));
        assert_eq!(observed_generation(&reader, &a, Stream::Domains).await.unwrap(), Some(1));
        assert_eq!(count(&reader, "restored_domain_generation IS NULL AND last_domain_generation = 1").await, 2);
        writer.execute_unprepared("DROP TRIGGER fixture_reject_commit ON precision_speed_domain_missing").await?;
        assert_eq!(publish_confirmed_domains(writer, &a, ExpectedHeads { catalog: 2, domains: Some(1) }, &next, &restored, || Ok(502),
            async |_, _| Ok(vec![endpoint_facts(&binding, &member, 8443)])).await.unwrap(), Publication::Applied);
        assert_eq!(count(&reader, "restored_domain_generation = 2").await, 2);

        let next = batch("d", 3);
        let late = batch("d", 4);
        let (locked, lock_observed) = tokio::sync::oneshot::channel();
        let heads = || ExpectedHeads { catalog: 2, domains: Some(2) };
        let contender = async {
            lock_observed.await.unwrap();
            publish_confirmed_domains(&reader, &a, heads(), &late, &restored, || Ok(504),
                async |_, _| panic!("世代失效不得进入许可读取")).await
        };
        let (reopened, superseded) = tokio::join!(
            publish_confirmed_domains(writer, &a, heads(), &next, &empty, || Ok(503), async |txn, _| {
                assert!(current_missing(&reader, &a, 503, 0, 20).await.unwrap().unwrap().is_empty());
                locked.send(()).unwrap();
                let waiter = lock_order::wait_for_blocker(writer, txn, "INSERT INTO precision_speed_fact_heads").await;
                eprintln!("pg_blocking_pids 确认域名发布阻塞，等待连接 {waiter}");
                Ok(vec![endpoint_facts(&binding, &member, 8443)])
            }), contender,
        );
        assert_eq!(reopened.unwrap(), Publication::Applied);
        assert_eq!(superseded.unwrap(), Publication::Superseded);
        assert_eq!(observed_generation(&reader, &a, Stream::Domains).await.unwrap(), Some(3));
        let reopened = current_missing(&reader, &a, 504, 0, 20).await.unwrap().unwrap();
        // 空双栏重新打开 ws 与 request 两条缺失。
        assert_eq!(reopened.len(), 2);
        assert_ne!(reopened[0].id, original[0].id);
        reader.close().await?;
        Ok(())
    }).await.unwrap();
}

async fn block_deadline_case(
    blocker: &sea_orm::DatabaseTransaction,
    binding: &Binding,
    case: &str,
) -> Result<&'static str, sea_orm::DbErr> {
    Ok(match case {
        "catalog-first" => {
            blocker
                .execute_unprepared("LOCK TABLE precision_speed_fact_heads IN SHARE MODE")
                .await?;
            "INSERT INTO precision_speed_fact_heads"
        }
        "catalog-batch" => {
            blocker
                .execute_unprepared("LOCK TABLE precision_speed_fact_batches IN SHARE MODE")
                .await?;
            "INSERT INTO precision_speed_fact_batches"
        }
        "catalog-head" | "domain-head" => {
            let stream = if case == "catalog-head" {
                "catalog"
            } else {
                "domains"
            };
            blocker.query_one_raw(Statement::from_sql_and_values(DbBackend::Postgres,
                        "SELECT generation FROM precision_speed_fact_heads WHERE app_id = $1 AND stream = $2 FOR UPDATE",
                        [binding.id().as_uuid().into(), stream.into()])).await?.unwrap();
            "SELECT generation FROM precision_speed_fact_heads"
        }
        "endpoint-facts" => {
            blocker
                .execute_unprepared("SELECT id FROM fixture_endpoint_facts FOR UPDATE")
                .await?;
            "SELECT id FROM fixture_endpoint_facts FOR SHARE"
        }
        _ => {
            blocker
                .execute_unprepared("LOCK TABLE precision_speed_domain_missing IN SHARE MODE")
                .await?;
            "WITH observed AS"
        }
    })
}

#[tokio::test]
async fn lock_wait_deadline_does_not_publish_or_close() {
    db::Scope::run_with::<migrations::DomainMissing, _>(async |scope| {
        let writer = scope.db();
        let reader = scope.reconnect().await?;
        writer.execute_unprepared("CREATE TABLE fixture_endpoint_facts (id integer PRIMARY KEY); INSERT INTO fixture_endpoint_facts VALUES (1)").await?;
        let mut violations = Vec::new();
        for (i, case) in ["catalog-first", "catalog-batch", "catalog-head", "domain-head", "endpoint-facts", "events", "extend", "reopen"].into_iter().enumerate() {
            let binding = binding(i as u128 + 1);
            let a = authority(&binding);
            let node = member(1, 8443, false, false);
            let members = [node.clone()];
            let mut c1 = batch("c", 1);
            if matches!(case, "catalog-first" | "catalog-batch" | "catalog-head") { c1.expires_at_ms = Some(400); }
            let first = matches!(case, "catalog-first" | "catalog-batch");
            if !first {
                assert_eq!(publish(writer, &a, None, &c1, ConfirmedInput::Catalog(&members), || Ok(150)).await.unwrap(), Publication::Applied);
                assert_eq!(domains(writer, &a, ExpectedHeads { catalog: 1, domains: None }, 1, &columns(&[], &[]), vec![endpoint_facts(&binding, &node, 8443)]).await.unwrap(), Publication::Applied);
            }
            let mut next = batch("d", 2);
            if case == "domain-head" { next.expires_at_ms = Some(400); }
            let mut facts = endpoint_facts(&binding, &node, 8443);
            if matches!(case, "endpoint-facts" | "events" | "extend" | "reopen") { facts.expires_at_ms = 400; }
            // 吞吐端点同样要登记，reopen 用例才能在重新发布时关闭全部缺失。
            let restored = columns(&["https://node.example.invalid:8443"], &["wss://node.example.invalid"]);
            let empty = columns(&[], &[]);
            let expected = if case == "reopen" {
                assert_eq!(domains(writer, &a, ExpectedHeads { catalog: 1, domains: Some(1) }, 2, &restored, vec![endpoint_facts(&binding, &node, 8443)]).await.unwrap(), Publication::Applied);
                next = batch("d", 3);
                2
            } else { 1 };
            let fields = if matches!(case, "extend" | "reopen") { &empty } else { &restored };
            let blocker = reader.begin().await?;
            let prefix = block_deadline_case(&blocker, &binding, case).await?;
            let clock = Cell::new(399);
            let (result, ()) = tokio::join!(async {
                if first {
                    publish(writer, &a, None, &c1, ConfirmedInput::Catalog(&members), || Ok(clock.get())).await
                } else {
                    publish_confirmed_domains(writer, &a, ExpectedHeads { catalog: 1, domains: Some(expected) }, &next, fields, || Ok(clock.get()), async |txn, _| {
                        if case == "endpoint-facts" {
                            txn.execute_unprepared("SELECT id FROM fixture_endpoint_facts FOR SHARE").await?;
                        }
                        Ok(vec![facts])
                    }).await
                }
            }, async {
                let pid = lock_order::wait_for_blocker(writer, &blocker, prefix).await;
                clock.set(400);
                eprintln!("pg_blocking_pids {case}: {pid}; 截止 400");
                blocker.rollback().await.unwrap();
            });
            let stream = if first { Stream::Catalog } else { Stream::Domains };
            let generation = observed_generation(&reader, &a, stream).await.unwrap();
            let closed = count(&reader, "restored_domain_generation IS NOT NULL").await;
            let advanced = count(&reader, "last_domain_generation > 1").await;
            eprintln!("{case}: {result:?}, 世代 {generation:?}, 累计关闭 {closed}，缺失推进 {advanced}");
            let rejected = if case == "catalog-head" {
                matches!(result, Ok(Publication::Superseded))
            } else {
                matches!(result, Err(StoreError::InvalidInput))
            };
            // reopen 用例在重新发布前已补齐 ws 与 request 两条缺失。
            let closed_expected = if case == "reopen" { 2 } else { 0 };
            if !rejected || generation != (!first).then_some(expected)
                || closed != closed_expected || advanced != 0 {
                violations.push(case);
            }
        }
        assert!(violations.is_empty(), "过期事务留下写入：{violations:?}");
        reader.close().await?;
        Ok(())
    }).await.unwrap();
}
