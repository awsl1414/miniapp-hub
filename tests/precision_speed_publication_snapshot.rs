#[path = "common/db.rs"]
mod db;
#[path = "fixtures/precision_speed/publication_facts_migrations.rs"]
mod migrations;
#[allow(dead_code, reason = "复用未注册的产品内核，写口另有专属集成测试")]
#[path = "../src/miniapps/precision_speed/catalog/publication_gate.rs"]
mod publication_gate;

use miniapp_hub::{log_warn, miniapps, platform, telemetry};
use platform::applications::{AppId, Binding};
use publication_gate::{
    Budget, Capacity, Completion, ConsumedPayload, DownloadEnd, DownloadPlan, EndpointFacts,
    Health, HealthEvidence, MeasurementBinding, UploadReceipt,
    publication_facts::{
        Authority, Batch, ConfirmedInput, ControlFact, DomainColumns, Member, Publication,
        StoreError, publish, tests::stage_catalog_for_test,
    },
    publication_snapshot::{
        AppEvidence, CertifiedNode, CertifiedView, CurrentPublication, Eligibility, EvidenceReader,
        MeteringEvidence, TrustedSource, ViewScope, current,
    },
    tests::ADAPTER,
};
use sea_orm::{
    ConnectionTrait, DatabaseTransaction, DbBackend, Statement, TransactionTrait, Value,
    prelude::Uuid,
};

const NOW: u64 = 150;
const DEADLINE: u64 = 400;
const HUB: &str = "https://hub.example.invalid";
const BUDGET: Budget = Budget {
    selection_max_ms: 1,
    selection_max_requests: 1,
    download_max_ms: 1,
    upload_max_ms: 1,
    download_max_bytes: 1,
    upload_max_bytes: 1,
    total_max_bytes: 2,
};

fn sql(text: &str, values: impl IntoIterator<Item = Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, text, values)
}

fn bind(n: u128) -> Binding {
    Binding::new(
        AppId::new(Uuid::from_u128(n)).unwrap(),
        format!("fixture-{n}"),
        format!("wx{n}"),
    )
    .unwrap()
}

fn source() -> TrustedSource {
    TrustedSource {
        catalog: "catalog-fixture".into(),
        domains: "domains-fixture".into(),
        hub_url: HUB.into(),
    }
}

fn authority(app: &Binding) -> Authority<'_> {
    Authority {
        binding: app,
        catalog_source: "catalog-fixture",
        domain_source: "domains-fixture",
    }
}

fn member(path: &str) -> Member {
    Member {
        id: "node".into(),
        label: "合成节点".into(),
        operator: None,
        province: None,
        city: None,
        lat: None,
        lon: None,
        adapter_id: ADAPTER.into(),
        socket_url: format!("wss://node.example.invalid:8443/{path}"),
        download_url: "https://node.example.invalid:8443/download".into(),
        upload_url: "https://node.example.invalid:8443/upload".into(),
        control: ControlFact::HttpsRequest {
            url: "https://node.example.invalid:443/select".into(),
        },
    }
}

fn batch(id: &str, generation: i64, deadline: Option<u64>) -> Batch {
    Batch {
        batch_id: id.into(),
        generation,
        observed_at_ms: 100 + generation as u64,
        expires_at_ms: deadline,
    }
}

fn domains() -> DomainColumns {
    DomainColumns {
        requestdomain: vec![
            HUB.into(),
            "https://node.example.invalid:443".into(),
            "https://node.example.invalid:8443".into(),
        ],
        wsrequestdomain: vec!["wss://node.example.invalid".into()],
    }
}

async fn seed(db: &impl ConnectionTrait) -> loco_rs::Result<()> {
    db.execute_unprepared(
        "CREATE TABLE fixture_qualification (
       app uuid PRIMARY KEY, wechat text NOT NULL, catalog text NOT NULL, domains text NOT NULL,
       release text NOT NULL, endpoints bytea NOT NULL, mode text NOT NULL)",
    )
    .await?;
    Ok(())
}

async fn persist(
    db: &impl ConnectionTrait,
    app: &Binding,
    name: &str,
    endpoint: &Member,
) -> loco_rs::Result<()> {
    db.execute_raw(sql("INSERT INTO fixture_qualification
        SELECT $1, $2, revisions.catalog, revisions.domains, $3, $4, 'valid'
        FROM (SELECT
          -- 修订号只由内容指纹决定（publication_facts 的 revision），不再带代次前缀。
          max(encode(b.fingerprint, 'hex')) FILTER (WHERE stream='catalog') AS catalog,
          max(encode(b.fingerprint, 'hex')) FILTER (WHERE stream='domains') AS domains
          FROM precision_speed_fact_heads JOIN precision_speed_fact_batches b USING (app_id, stream, generation)
          WHERE app_id=$1) revisions
        ON CONFLICT (app) DO UPDATE SET catalog=excluded.catalog, domains=excluded.domains,
          release=excluded.release, endpoints=excluded.endpoints, mode='valid'",
        [app.id().as_uuid().into(), app.wechat_app_id().into(), name.into(), endpoint.endpoints().fingerprint().to_vec().into()])).await?;
    Ok(())
}

async fn set_mode(db: &impl ConnectionTrait, app: &Binding, mode: &str) -> loco_rs::Result<()> {
    db.execute_raw(sql(
        "UPDATE fixture_qualification SET mode=$2 WHERE app=$1",
        [app.id().as_uuid().into(), mode.into()],
    ))
    .await?;
    Ok(())
}

struct Fixture<'a> {
    between: Option<(&'a tokio::sync::Notify, &'a tokio::sync::Notify)>,
    view_pid: Option<&'a std::sync::atomic::AtomicI32>,
}

#[async_trait::async_trait]
impl EvidenceReader for Fixture<'_> {
    async fn read(
        &self,
        txn: &DatabaseTransaction,
        scope: &ViewScope,
        now_ms: u64,
    ) -> Result<Option<CertifiedView>, StoreError> {
        let settings = txn
            .query_one_raw(sql(
                "SELECT current_setting('transaction_isolation') AS isolation,
            current_setting('transaction_read_only') AS readonly, pg_backend_pid() AS pid",
                [],
            ))
            .await?
            .unwrap();
        assert_eq!(
            settings.try_get::<String>("", "isolation")?,
            "repeatable read"
        );
        assert_eq!(settings.try_get::<String>("", "readonly")?, "on");
        if let Some(pid) = self.view_pid {
            pid.store(
                settings.try_get("", "pid")?,
                std::sync::atomic::Ordering::Relaxed,
            );
        }
        if let Some((opened, resume)) = self.between {
            opened.notify_one();
            resume.notified().await;
        }
        let Some(row) = txn
            .query_one_raw(sql(
                "SELECT * FROM fixture_qualification WHERE app=$1",
                [scope.app.as_uuid().into()],
            ))
            .await?
        else {
            return Ok(None);
        };
        let app = AppId::new(row.try_get("", "app")?)
            .map_err(|_| StoreError::Inconsistent("fixture_app_id"))?;
        let mode: String = row.try_get("", "mode")?;
        let version: String = row.try_get("", "release")?;
        let endpoint_fingerprint = row
            .try_get::<Vec<u8>>("", "endpoints")?
            .try_into()
            .map_err(|_| StoreError::Inconsistent("fixture_endpoint_fingerprint"))?;
        let binding = MeasurementBinding {
            app_id: row.try_get("", "wechat")?,
            node_id: "node".into(),
            snapshot_version: version.clone(),
            catalog_revision: row.try_get("", "catalog")?,
            domain_revision: row.try_get("", "domains")?,
            endpoint_revision: "endpoint-1".into(),
            endpoint_fingerprint,
            adapter_id: ADAPTER.into(),
        };
        let scope = ViewScope {
            app,
            wechat_app: binding.app_id.clone(),
            catalog_revision: binding.catalog_revision.clone(),
            domain_revision: binding.domain_revision.clone(),
        };
        let eligibility = match mode.as_str() {
            "error" => return Err(StoreError::Inconsistent("fixture_injected_failure")),
            "unknown" => Eligibility::Unknown,
            "write" => {
                txn.execute_unprepared("UPDATE fixture_qualification SET mode='valid'")
                    .await?;
                return Err(StoreError::Inconsistent("fixture_write_before_failure"));
            }
            "valid"
            | "wrong-app"
            | "late"
            | "one-way"
            | "exhausted"
            | "unknown-meter"
            | "expired-endpoint-facts"
            | "expired-meter"
            | "wrong-meter-fingerprint"
            | "wrong-endpoint-fingerprint"
            | "stale-revisions"
            | "wrong-budget" => {
                Eligibility::Certified(Box::new(certify(app, binding, &mode, now_ms)))
            }
            _ => return Err(StoreError::Inconsistent("fixture_unknown_mode")),
        };
        Ok(Some(CertifiedView {
            scope,
            version,
            expires_at_ms: DEADLINE,
            nodes: [("node".into(), eligibility)].into(),
        }))
    }
}

fn evidence<T>(app: AppId, record: T) -> AppEvidence<T> {
    AppEvidence { app, record }
}

fn certify(app: AppId, mut binding: MeasurementBinding, mode: &str, now_ms: u64) -> CertifiedNode {
    // 修订号只是证据来源的追溯标识，不参与归属（`MeasurementBinding::same_target`）。
    // 一起改旧三个戳，用来断言换版不会否定端点未变的测量。
    if mode == "stale-revisions" {
        binding.snapshot_version = "superseded".into();
        binding.catalog_revision = "superseded".into();
        binding.domain_revision = "superseded".into();
    }
    let mut metering_binding = binding.clone();
    let mut metering_budget = BUDGET;
    if mode == "wrong-budget" {
        metering_budget.download_max_ms += 1;
    }
    if mode == "wrong-meter-fingerprint" {
        metering_binding.endpoint_fingerprint = [0; 32];
    }
    CertifiedNode {
        endpoint_facts: evidence(
            if mode == "wrong-app" {
                bind(99).id()
            } else {
                app
            },
            EndpointFacts {
                app_id: binding.app_id.clone(),
                node_id: binding.node_id.clone(),
                endpoint_revision: binding.endpoint_revision.clone(),
                adapter_id: binding.adapter_id.clone(),
                endpoint_fingerprint: if mode == "wrong-endpoint-fingerprint" {
                    [0; 32]
                } else {
                    binding.endpoint_fingerprint
                },
                socket_port: 8443,
                expires_at_ms: if mode == "expired-endpoint-facts" {
                    now_ms
                } else {
                    DEADLINE
                },
                payload_limits: BUDGET,
            },
        ),
        health: evidence(
            app,
            Health {
                binding,
                completed_at_ms: if mode == "late" { now_ms + 1 } else { 120 },
                expires_at_ms: DEADLINE,
                current_round: "round".into(),
                failure_streak: 0,
                evidence: HealthEvidence::Healthy {
                    completion: Completion {
                        round: "round".into(),
                        download_end: Some(DownloadEnd {
                            round: "round".into(),
                            effective_bytes: 1,
                            elapsed_ms: 1,
                        }),
                        upload_end_receipt: (mode != "one-way").then(|| UploadReceipt {
                            ack_round: "round".into(),
                            server_received_bytes: 1,
                            elapsed_ms: 1,
                        }),
                        consumed_payload: ConsumedPayload {
                            download_bytes: 1,
                            upload_bytes: 1,
                        },
                    },
                },
            },
        ),
        capacity: evidence(
            app,
            MeteringEvidence {
                binding: metering_binding,
                budget: metering_budget,
                state: match mode {
                    "exhausted" => Capacity::Exhausted,
                    "unknown-meter" => Capacity::Unknown,
                    _ => Capacity::Available,
                },
                expires_at_ms: if mode == "expired-meter" { now_ms } else { 250 },
            },
        ),
    }
}

async fn publish_first(db: &sea_orm::DatabaseConnection, app: &Binding) -> loco_rs::Result<()> {
    let a = authority(app);
    assert_eq!(
        publish(
            db,
            &a,
            None,
            &batch("catalog-1", 1, Some(DEADLINE)),
            ConfirmedInput::Catalog(&[member("old")]),
            || Ok(110)
        )
        .await
        .unwrap(),
        Publication::Applied
    );
    assert_eq!(
        publish(
            db,
            &a,
            None,
            &batch("domains-1", 1, Some(DEADLINE)),
            ConfirmedInput::Domains(&domains()),
            || Ok(110)
        )
        .await
        .unwrap(),
        Publication::Applied
    );
    Ok(())
}

fn project(read: Option<CurrentPublication>, app: &Binding, now: u64) -> Option<serde_json::Value> {
    let view = read?;
    assert!(
        view.snapshot
            .project(app.wechat_app_id(), &view.hub_url, now, &DownloadPlan::Node)
            .is_err()
    );
    view.snapshot
        .project_fixture(app.wechat_app_id(), &view.hub_url, now, &DownloadPlan::Node)
        .ok()
        .map(|value| serde_json::to_value(value).unwrap())
}

#[tokio::test]
async fn fail_closed_without_current_qualified_evidence() {
    db::Scope::run_with::<migrations::PublicationFacts, _>(async |scope| {
        let db = scope.db();
        let reader = scope.reconnect().await?;
        let a = bind(1);
        let b = bind(2);
        let src = source();
        let fixture = Fixture { between: None, view_pid: None };
        let read = async |app: &Binding, now| current(&reader, &src, &fixture, app, None, now).await;
        seed(db).await?;
        assert!(read(&a, NOW).await.unwrap().is_none());
        publish_first(db, &a).await?;
        publish_first(db, &b).await?;
        assert!(read(&a, NOW).await.unwrap().is_none());
        persist(db, &a, "old", &member("old")).await?;
        let value = project(read(&a, NOW).await.unwrap(), &a, NOW).unwrap();
        assert_eq!(value["expiresAtMs"], 250);
        assert!(project(read(&a, NOW).await.unwrap(), &a, 250).is_none());
        assert!(read(&b, NOW).await.unwrap().is_none());
        persist(db, &b, "other-app", &member("old")).await?;
        for mode in ["unknown", "wrong-app", "late", "one-way", "exhausted", "unknown-meter", "expired-endpoint-facts", "expired-meter", "wrong-meter-fingerprint", "wrong-endpoint-fingerprint", "wrong-budget"] {
            set_mode(db, &a, mode).await?;
            assert!(project(read(&a, NOW).await.unwrap(), &a, NOW).is_none(), "{mode}");
            assert!(project(read(&b, NOW).await.unwrap(), &b, NOW).is_some(), "{mode}");
        }
        for mode in ["error", "write"] {
            set_mode(db, &a, mode).await?;
            assert!(read(&a, NOW).await.is_err());
            let unchanged = db.query_one_raw(sql("SELECT mode FROM fixture_qualification WHERE app=$1", [a.id().as_uuid().into()])).await?.unwrap();
            assert_eq!(unchanged.try_get::<String>("", "mode")?, mode);
        }
        set_mode(db, &a, "valid").await?;
        assert!(read(&a, DEADLINE).await.unwrap().is_none());
        let mut no_hub = source();
        no_hub.hub_url = "https://hub.example.invalid:443".into();
        assert!(current(&reader, &no_hub, &fixture, &a, None, NOW).await.unwrap().is_none());
        let mut foreign = source();
        foreign.domains = "untrusted-source".into();
        assert!(current(&reader, &foreign, &fixture, &a, None, NOW).await.unwrap().is_none());
        assert_eq!(publish(db, &authority(&a), Some(1), &batch("domains-empty", 2, Some(DEADLINE)), ConfirmedInput::Domains(&DomainColumns { requestdomain: vec![], wsrequestdomain: vec![] }), || Ok(130)).await.unwrap(), Publication::Applied);
        assert!(read(&a, NOW).await.unwrap().is_none());
        db.execute_raw(sql("UPDATE precision_speed_fact_heads SET payload='{}'::jsonb WHERE app_id=$1 AND stream='domains'", [a.id().as_uuid().into()])).await?;
        assert!(read(&a, NOW).await.is_err());
        assert_eq!(publish(db, &authority(&a), Some(2), &batch("domains-revoked", 3, None), ConfirmedInput::RevokeDomains, || Ok(131)).await.unwrap(), Publication::Applied);
        assert!(read(&a, NOW).await.unwrap().is_none());
        reader.close().await?;
        Ok(())
    }).await.unwrap();
}

/// 目录换版只改修订号、不动端点时，同一测量目标上的旧证据仍然成立。
///
/// 这是 `MeasurementBinding::same_target` 的核心承诺：换版前测得的健康与计量证据
/// 不因为是上一份目录内容采集的就失去归属，候选不会在「换版 → 下一轮重测」之间
/// 恒为 503。反方向的对照（端点指纹变了，同一份证据不再归属于该节点）用
/// `wrong-meter-fingerprint` 就地断言，避免这条用例只证明「一律放行」。
#[tokio::test]
async fn stale_revision_stamps_stay_attached_to_the_same_target() {
    db::Scope::run_with::<migrations::PublicationFacts, _>(async |scope| {
        let db = scope.db();
        let reader = scope.reconnect().await?;
        let a = bind(1);
        let src = source();
        let fixture = Fixture {
            between: None,
            view_pid: None,
        };
        let projected = async |now| {
            project(
                current(&reader, &src, &fixture, &a, None, now)
                    .await
                    .unwrap(),
                &a,
                now,
            )
        };
        seed(db).await?;
        publish_first(db, &a).await?;
        persist(db, &a, "old", &member("old")).await?;
        let current = projected(NOW).await.unwrap();
        assert_eq!(
            current["candidates"][0]["socketUrl"],
            "wss://node.example.invalid:8443/old"
        );
        set_mode(db, &a, "stale-revisions").await?;
        assert_eq!(projected(NOW).await.unwrap(), current);
        set_mode(db, &a, "wrong-meter-fingerprint").await?;
        assert!(projected(NOW).await.is_none());
        reader.close().await?;
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn old_view_never_joins_new_publication_or_revocation() {
    db::Scope::run_with::<migrations::PublicationFacts, _>(async |scope| {
        let db = scope.db();
        let reader = scope.reconnect().await?;
        let a = bind(1);
        let src = source();
        seed(db).await?;
        publish_first(db, &a).await?;
        persist(db, &a, "old", &member("old")).await?;
        for revoke in [false, true] {
            let opened = tokio::sync::Notify::new();
            let resume = tokio::sync::Notify::new();
            let pid = std::sync::atomic::AtomicI32::new(0);
            let fixture = Fixture {
                between: Some((&opened, &resume)),
                view_pid: Some(&pid),
            };
            let (old, write) =
                tokio::join!(current(&reader, &src, &fixture, &a, None, NOW), async {
                    opened.notified().await;
                    let txn = db.begin().await.unwrap();
                    let row = txn
                        .query_one_raw(sql("SELECT pg_backend_pid() AS pid", []))
                        .await
                        .unwrap()
                        .unwrap();
                    assert_ne!(
                        row.try_get::<i32>("", "pid").unwrap(),
                        pid.load(std::sync::atomic::Ordering::Relaxed)
                    );
                    if revoke {
                        set_mode(&txn, &a, "unknown").await.unwrap();
                    } else {
                        let new = member("new");
                        assert_eq!(
                            stage_catalog_for_test(
                                &txn,
                                &authority(&a),
                                Some(1),
                                &batch("catalog-2", 2, Some(DEADLINE)),
                                std::slice::from_ref(&new),
                                130
                            )
                            .await
                            .unwrap(),
                            Publication::Applied
                        );
                        persist(&txn, &a, "new", &new).await.unwrap();
                    }
                    let result = txn.commit().await;
                    resume.notify_one();
                    result
                });
            write?;
            let old = project(old.unwrap(), &a, NOW).unwrap();
            let fresh = Fixture {
                between: None,
                view_pid: None,
            };
            let new = project(
                current(&reader, &src, &fresh, &a, None, NOW).await.unwrap(),
                &a,
                NOW,
            );
            if revoke {
                assert_eq!(old["snapshotVersion"], "new");
                assert!(new.is_none());
            } else {
                assert_eq!(old["snapshotVersion"], "old");
                assert_eq!(
                    old["candidates"][0]["socketUrl"],
                    "wss://node.example.invalid:8443/old"
                );
                let new = new.unwrap();
                assert_eq!(new["snapshotVersion"], "new");
                assert_eq!(
                    new["candidates"][0]["socketUrl"],
                    "wss://node.example.invalid:8443/new"
                );
            }
        }
        reader.close().await?;
        Ok(())
    })
    .await
    .unwrap();
}
