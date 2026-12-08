//! 候选链路的最小闭环验证：发布事实 → 端点/健康/计量证据 → 候选投影。
//!
//! 这些用例从完整迁移的空库开始，只通过公开的写口与读口走查链路，
//! 不伪造任何「真实吞吐」结论：健康与计量记录在测试里由受控夹具直接写入，
//! 生产读取器在没有这些证据时保持 503。
//!
//! 排除路径覆盖：过期、指纹不匹配、健康缺失或过期、计量耗尽、双栏撤销、
//! 截止等号无效，以及未登记适配器不被放行。

#[path = "../../../../tests/common/db.rs"]
#[allow(
    clippy::duplicate_mod,
    reason = "复用独享 PostgreSQL 护栏，不注册生产迁移"
)]
mod db;

use sea_orm::prelude::Uuid;
use sea_orm::{ConnectionTrait, DatabaseConnection};
use tracing::instrument::WithSubscriber;

use super::publication_gate::publication_facts::{
    Authority, Batch, ConfirmedInput, ControlFact, DomainColumns, Member, Publication, StoreError,
    publish, with_current,
};
use super::publication_gate::publication_snapshot::{
    CurrentPublication, DatabaseEvidence, EndpointFactRecord, HealthRecord, MeteringRecord,
    TrustedSource, current, prune_stale_evidence, write_endpoint_fact, write_health,
    write_metering,
};
use super::publication_gate::tests::ADAPTER;
use super::publication_gate::{
    Budget, Capacity, Completion, ConsumedPayload, DownloadEnd, DownloadPlan, HealthEvidence,
    MeasurementBinding, UploadReceipt,
};
use super::{CATALOG_SOURCE, DOMAIN_SOURCE};
use crate::miniapps::precision_speed::candidates::{CandidateRuntime, SnapshotReader};
use crate::platform::applications::{AppId, Binding};

const NOW: u64 = 1_796_083_200_000;
const HUB: &str = "https://hub.example.invalid";
const BUDGET: Budget = Budget {
    selection_max_ms: 1_200,
    selection_max_requests: 1,
    download_max_ms: 10_000,
    upload_max_ms: 10_000,
    download_max_bytes: 10_000_000_000,
    upload_max_bytes: 1_000_000_000,
    total_max_bytes: 11_000_000_000,
};

fn fixture_error() -> loco_rs::Error {
    loco_rs::Error::string("合成夹具存储失败")
}

fn binding() -> Binding {
    Binding::new(
        AppId::new(Uuid::from_u128(1)).unwrap(),
        "chain-a".into(),
        "wx0000000000000001".into(),
    )
    .unwrap()
}

fn member(id: &str) -> Member {
    Member {
        id: id.into(),
        label: format!("合成站 {id}"),
        operator: None,
        province: None,
        city: None,
        lat: None,
        lon: None,
        adapter_id: ADAPTER.into(),
        socket_url: "wss://node-a.example.invalid:8443/ws".into(),
        download_url: "https://node-a.example.invalid:8443/download".into(),
        upload_url: "https://node-a.example.invalid:8443/upload".into(),
        control: ControlFact::Socket,
    }
}

fn columns() -> DomainColumns {
    DomainColumns {
        requestdomain: vec![HUB.into(), "https://node-a.example.invalid:8443".into()],
        wsrequestdomain: vec!["wss://node-a.example.invalid".into()],
    }
}

fn authority(app: &Binding) -> Authority<'_> {
    Authority {
        binding: app,
        catalog_source: CATALOG_SOURCE,
        domain_source: DOMAIN_SOURCE,
    }
}

async fn seed_catalog(db: &DatabaseConnection, app: &Binding) -> Result<(), StoreError> {
    seed_catalog_members(db, app, &["node-a"]).await
}

async fn seed_catalog_members(
    db: &DatabaseConnection,
    app: &Binding,
    ids: &[&str],
) -> Result<(), StoreError> {
    // 端点/健康/计量表对应用外键；真实启动会登记绑定，这里走同一写入口。
    crate::models::miniapp_applications::ensure_bindings(db, std::slice::from_ref(app))
        .await
        .map_err(|_| StoreError::Inconsistent("fixture_binding_write"))?;
    let a = authority(app);
    let members = ids.iter().map(|id| member(id)).collect::<Vec<_>>();
    let catalog = Batch {
        generation: 1,
        batch_id: "chain-catalog-1".into(),
        observed_at_ms: NOW - 1_000,
        expires_at_ms: Some(NOW + 300_000),
    };
    assert_eq!(
        publish(
            db,
            &a,
            None,
            &catalog,
            ConfirmedInput::Catalog(&members),
            || Ok(NOW),
        )
        .await?,
        Publication::Applied
    );
    let domains = Batch {
        generation: 1,
        batch_id: "chain-domains-1".into(),
        observed_at_ms: NOW - 1_000,
        expires_at_ms: Some(NOW + 300_000),
    };
    assert_eq!(
        publish(
            db,
            &a,
            None,
            &domains,
            ConfirmedInput::Domains(&columns()),
            || Ok(NOW),
        )
        .await?,
        Publication::Applied
    );
    Ok(())
}

struct Revisions {
    catalog: String,
    domains: String,
    fingerprint: [u8; 32],
}

async fn revisions(db: &DatabaseConnection, app: &Binding) -> Revisions {
    let a = authority(app);
    with_current(db, &a, NOW, async |_, facts| {
        let fingerprint = facts.members[0].endpoints().fingerprint();
        Ok(Revisions {
            catalog: facts.catalog.revision(),
            domains: facts.domains.revision(),
            fingerprint,
        })
    })
    .await
    .unwrap()
    .unwrap()
}

fn measurement(app: &Binding, revisions: &Revisions) -> MeasurementBinding {
    measurement_for(app, "node-a", revisions)
}

fn measurement_for(app: &Binding, node_id: &str, revisions: &Revisions) -> MeasurementBinding {
    MeasurementBinding {
        app_id: app.wechat_app_id().to_owned(),
        node_id: node_id.into(),
        snapshot_version: revisions.catalog.clone(),
        catalog_revision: revisions.catalog.clone(),
        endpoint_revision: "endpoint-1".into(),
        domain_revision: revisions.domains.clone(),
        endpoint_fingerprint: revisions.fingerprint,
        adapter_id: ADAPTER.into(),
    }
}

fn completion() -> Completion {
    Completion {
        round: "round-1".into(),
        download_end: Some(DownloadEnd {
            round: "round-1".into(),
            effective_bytes: 65_536,
            elapsed_ms: 1_024,
        }),
        upload_end_receipt: Some(UploadReceipt {
            ack_round: "round-1".into(),
            server_received_bytes: 65_536,
            elapsed_ms: 512,
        }),
        consumed_payload: ConsumedPayload {
            download_bytes: 65_536,
            upload_bytes: 65_536,
        },
    }
}

/// 写入一整套可通过投影的证据。`overrides` 允许用例破坏其中任意一项。
async fn seed_evidence(
    db: &DatabaseConnection,
    app: &Binding,
    endpoint_expires: u64,
    health_expires: u64,
    capacity: Capacity,
    fingerprint: [u8; 32],
) -> Result<(), StoreError> {
    seed_node_evidence(
        db,
        app,
        "node-a",
        endpoint_expires,
        health_expires,
        capacity,
        fingerprint,
    )
    .await
}

async fn seed_node_evidence(
    db: &DatabaseConnection,
    app: &Binding,
    node_id: &str,
    endpoint_expires: u64,
    health_expires: u64,
    capacity: Capacity,
    fingerprint: [u8; 32],
) -> Result<(), StoreError> {
    let revisions = revisions(db, app).await;
    write_endpoint_fact(
        db,
        app.id(),
        &revisions.catalog,
        &EndpointFactRecord {
            node_id: node_id.into(),
            endpoint_revision: "endpoint-1".into(),
            adapter_id: ADAPTER.into(),
            endpoint_fingerprint: fingerprint,
            socket_port: 8443,
            payload_limits: BUDGET,
            expires_at_ms: endpoint_expires,
        },
    )
    .await?;
    write_health(
        db,
        app.id(),
        &HealthRecord {
            binding: measurement_for(app, node_id, &revisions),
            completed_at_ms: NOW - 10,
            expires_at_ms: health_expires,
            current_round: "round-1".into(),
            failure_streak: 0,
            evidence: HealthEvidence::Healthy {
                completion: completion(),
            },
        },
    )
    .await?;
    write_metering(
        db,
        app.id(),
        &MeteringRecord {
            binding: measurement_for(app, node_id, &revisions),
            budget: BUDGET,
            state: capacity,
            expires_at_ms: NOW + 240_000,
        },
    )
    .await?;
    Ok(())
}

/// 直接写一行证据，绕过写口的强类型编码：用例用它构造读侧必须容错的残留行。
async fn write_raw_evidence(
    db: &DatabaseConnection,
    table: &'static str,
    app: &Binding,
    key: &str,
    evidence: serde_json::Value,
) -> Result<(), sea_orm::DbErr> {
    db.execute_raw(sea_orm::Statement::from_sql_and_values(
        sea_orm::DbBackend::Postgres,
        format!(
            "INSERT INTO {table} (app_id, member_key, evidence) VALUES ($1,$2,$3)
             ON CONFLICT (app_id, member_key) DO UPDATE SET evidence = excluded.evidence"
        ),
        [
            app.id().as_uuid().into(),
            key.to_owned().into(),
            evidence.into(),
        ],
    ))
    .await?;
    Ok(())
}

async fn evidence_row_count(
    db: &DatabaseConnection,
    table: &'static str,
    app: &Binding,
) -> Result<i64, sea_orm::DbErr> {
    db.query_one_raw(sea_orm::Statement::from_sql_and_values(
        sea_orm::DbBackend::Postgres,
        format!("SELECT count(*) AS total FROM {table} WHERE app_id = $1"),
        [app.id().as_uuid().into()],
    ))
    .await?
    .ok_or_else(|| sea_orm::DbErr::RecordNotFound("计数行缺失".into()))?
    .try_get("", "total")
}

async fn evidence_keys(
    db: &DatabaseConnection,
    table: &'static str,
    app: &Binding,
) -> Result<Vec<String>, sea_orm::DbErr> {
    db.query_all_raw(sea_orm::Statement::from_sql_and_values(
        sea_orm::DbBackend::Postgres,
        format!("SELECT member_key FROM {table} WHERE app_id = $1 ORDER BY member_key"),
        [app.id().as_uuid().into()],
    ))
    .await?
    .into_iter()
    .map(|row| row.try_get("", "member_key"))
    .collect()
}

/// 线上那条旧 schema 残留的形状：只有 binding/completion/expiresAtMs/currentRound，
/// 缺 `evidence`、`completedAtMs`、`failureStreak`，`HealthRecord` 解码必然失败。
fn legacy_health_row(app: &Binding) -> serde_json::Value {
    serde_json::json!({
        "binding": {
            "appId": app.wechat_app_id(),
            "nodeId": "node-legacy",
            "snapshotVersion": "141-legacy",
            "catalogRevision": "141-legacy",
            "endpointRevision": "endpoint-legacy",
            "domainRevision": "141-legacy",
            "endpointFingerprint": vec![0u8; 32],
            "adapterId": ADAPTER,
        },
        "completion": {"round": "round-legacy"},
        "expiresAtMs": NOW + 240_000,
        "currentRound": "round-legacy",
    })
}

/// 捕获本轮写出的日志行，用来断言行级降级确实留痕。
#[derive(Clone, Default)]
struct LogCapture(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for LogCapture {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .expect("日志缓冲可锁")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl LogCapture {
    fn text(&self) -> String {
        let bytes = self.0.lock().expect("日志缓冲可锁").clone();
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

fn log_subscriber(capture: &LogCapture) -> impl tracing::Subscriber + Send + Sync {
    let writer = capture.clone();
    tracing_subscriber::fmt()
        .json()
        .with_writer(move || writer.clone())
        .finish()
}

fn source() -> TrustedSource {
    TrustedSource {
        catalog: CATALOG_SOURCE.into(),
        domains: DOMAIN_SOURCE.into(),
        hub_url: HUB.into(),
    }
}

async fn publication(
    db: &DatabaseConnection,
    app: &Binding,
) -> Result<Option<CurrentPublication>, StoreError> {
    current(db, &source(), &DatabaseEvidence, app, None, NOW)
        .await
        .map_err(|_| StoreError::Inconsistent("fixture_publication_read"))
}

/// 投影前先重算目录成员指纹；`DatabaseEvidence` 在事务内做了同样的核对。
fn project(publication: Option<CurrentPublication>) -> Option<serde_json::Value> {
    let publication = publication?;
    let value = publication
        .snapshot
        .project_fixture(
            publication.snapshot.app_id.as_str(),
            &publication.hub_url,
            NOW,
            &DownloadPlan::Node,
        )
        .ok()?;
    Some(serde_json::to_value(value).unwrap())
}

#[tokio::test]
async fn empty_database_keeps_candidates_unavailable() {
    db::Scope::run(async |scope| {
        let app = binding();
        assert!(
            publication(scope.db(), &app)
                .await
                .map_err(|error| loco_rs::Error::string(&format!("DBG pub {error:?}")))?
                .is_none()
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn catalog_and_evidence_chain_reaches_a_200_candidate() {
    db::Scope::run(async |scope| {
        let app = binding();
        seed_catalog(scope.db(), &app)
            .await
            .map_err(|_| fixture_error())?;
        // 目录存在但没有任何端点/健康/计量证据：仍是「不可用」，不是 200。
        assert!(
            publication(scope.db(), &app)
                .await
                .map_err(|_| fixture_error())?
                .is_none()
        );
        let revisions = revisions(scope.db(), &app).await;
        seed_evidence(
            scope.db(),
            &app,
            NOW + 240_000,
            NOW + 240_000,
            Capacity::Available,
            revisions.fingerprint,
        )
        .await
        .map_err(|_| fixture_error())?;
        let output = project(
            publication(scope.db(), &app)
                .await
                .map_err(|_| fixture_error())?,
        )
        .expect("期望候选 200");
        assert_eq!(output["version"], 1);
        assert_eq!(output["candidates"][0]["id"], "node-a");
        assert_eq!(
            output["candidates"][0]["adapterId"],
            serde_json::json!(ADAPTER)
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 端到端：真实 `SnapshotReader` + 生产 `DatabaseEvidence` 从空库走完
/// 发布事实 → 证据读取 → 适配器白名单 → 候选投影，最终拿到 200。
///
/// 时间基取真实时钟，避免测试夹具的固定时刻随日期漂移；健康与计量由本用例
/// 显式写入，属于受控夹具，不代表真实吞吐已可测。
#[tokio::test]
async fn candidate_runtime_reaches_200_through_the_production_reader() {
    db::Scope::run(async |scope| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let app = binding();
        crate::models::miniapp_applications::ensure_bindings(
            scope.db(),
            std::slice::from_ref(&app),
        )
        .await
        .map_err(|_| fixture_error())?;
        let a = authority(&app);
        let catalog = Batch {
            generation: 1,
            batch_id: "runtime-catalog-1".into(),
            observed_at_ms: now - 1_000,
            expires_at_ms: Some(now + 300_000),
        };
        assert_eq!(
            publish(
                scope.db(),
                &a,
                None,
                &catalog,
                ConfirmedInput::Catalog(&[member("node-a")]),
                || Ok(now),
            )
            .await
            .map_err(|_| fixture_error())?,
            Publication::Applied
        );
        let domains = Batch {
            generation: 1,
            batch_id: "runtime-domains-1".into(),
            observed_at_ms: now - 1_000,
            expires_at_ms: Some(now + 300_000),
        };
        assert_eq!(
            publish(
                scope.db(),
                &a,
                None,
                &domains,
                ConfirmedInput::Domains(&columns()),
                || Ok(now),
            )
            .await
            .map_err(|_| fixture_error())?,
            Publication::Applied
        );
        let revisions = with_current(scope.db(), &a, now, async |_, facts| {
            Ok(Revisions {
                catalog: facts.catalog.revision(),
                domains: facts.domains.revision(),
                fingerprint: facts.members[0].endpoints().fingerprint(),
            })
        })
        .await
        .map_err(|_| fixture_error())?
        .unwrap();
        let measurement = MeasurementBinding {
            app_id: app.wechat_app_id().to_owned(),
            node_id: "node-a".into(),
            snapshot_version: revisions.catalog.clone(),
            catalog_revision: revisions.catalog.clone(),
            endpoint_revision: "endpoint-1".into(),
            domain_revision: revisions.domains.clone(),
            endpoint_fingerprint: revisions.fingerprint,
            adapter_id: ADAPTER.into(),
        };
        write_endpoint_fact(
            scope.db(),
            app.id(),
            &revisions.catalog,
            &EndpointFactRecord {
                node_id: "node-a".into(),
                endpoint_revision: "endpoint-1".into(),
                adapter_id: ADAPTER.into(),
                endpoint_fingerprint: revisions.fingerprint,
                socket_port: 8443,
                payload_limits: BUDGET,
                expires_at_ms: now + 240_000,
            },
        )
        .await
        .map_err(|_| fixture_error())?;
        write_health(
            scope.db(),
            app.id(),
            &HealthRecord {
                binding: measurement.clone(),
                completed_at_ms: now - 10,
                expires_at_ms: now + 240_000,
                current_round: "round-1".into(),
                failure_streak: 0,
                evidence: HealthEvidence::Healthy {
                    completion: Completion {
                        round: "round-1".into(),
                        download_end: Some(DownloadEnd {
                            round: "round-1".into(),
                            effective_bytes: 65_536,
                            elapsed_ms: 1_024,
                        }),
                        upload_end_receipt: Some(UploadReceipt {
                            ack_round: "round-1".into(),
                            server_received_bytes: 65_536,
                            elapsed_ms: 512,
                        }),
                        consumed_payload: ConsumedPayload {
                            download_bytes: 65_536,
                            upload_bytes: 65_536,
                        },
                    },
                },
            },
        )
        .await
        .map_err(|_| fixture_error())?;
        write_metering(
            scope.db(),
            app.id(),
            &MeteringRecord {
                binding: measurement,
                budget: BUDGET,
                state: Capacity::Available,
                expires_at_ms: now + 240_000,
            },
        )
        .await
        .map_err(|_| fixture_error())?;

        let settings: crate::miniapps::precision_speed::candidates::CandidateSettings =
            serde_json::from_value(serde_json::json!({
                "ingress": "unknown",
                "adapters": [ADAPTER],
                "query_timeout_ms": 1000,
                "download_source": "node",
            }))
            .unwrap();
        let reader = SnapshotReader {
            db: scope.db().clone(),
            sources: [(app.id(), source())].into_iter().collect(),
            evidence: std::sync::Arc::new(DatabaseEvidence),
        };
        let runtime = CandidateRuntime::prepare(
            settings,
            [&app].into_iter(),
            Some(std::sync::Arc::new(reader)),
        )
        .await
        .map_err(|_| fixture_error())?;
        let publication = runtime
            .read(app.id(), None, None, &Default::default())
            .await
            .map_err(|error| loco_rs::Error::string(&format!("候选读取失败：{error:?}")))?;
        let output = serde_json::to_value(&publication).unwrap();
        assert_eq!(output["candidates"].as_array().unwrap().len(), 1);
        assert_eq!(output["candidates"][0]["id"], "node-a");
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn expired_or_invalid_evidence_is_excluded() {
    db::Scope::run(async |scope| {
        let app = binding();
        seed_catalog(scope.db(), &app).await.map_err(|_| fixture_error())?;
        let revisions = revisions(scope.db(), &app).await;
        for (endpoint_expires, health_expires, capacity, fingerprint) in [
            // 端点事实在读取时刻已过期。
            (NOW, NOW + 240_000, Capacity::Available, revisions.fingerprint),
            // 健康在读取时刻已过期。
            (NOW + 240_000, NOW, Capacity::Available, revisions.fingerprint),
            // 计量耗尽。
            (NOW + 240_000, NOW + 240_000, Capacity::Exhausted, revisions.fingerprint),
            // 端点事实记录的指纹与当前目录端点不一致（目录换版或记录被改写）。
            (NOW + 240_000, NOW + 240_000, Capacity::Available, [0; 32]),
        ] {
            write_endpoint_fact(
                scope.db(),
                app.id(),
                &revisions.catalog,
                &EndpointFactRecord {
                    node_id: "node-a".into(),
                    endpoint_revision: "endpoint-1".into(),
                    adapter_id: ADAPTER.into(),
                    endpoint_fingerprint: fingerprint,
                    socket_port: 8443,
                    payload_limits: BUDGET,
                    expires_at_ms: endpoint_expires,
                },
            )
            .await
            .map_err(|_| fixture_error())?;
            write_health(
                scope.db(),
                app.id(),
                &HealthRecord {
                    binding: measurement(&app, &revisions),
                    completed_at_ms: NOW - 10,
                    expires_at_ms: health_expires,
                    current_round: "round-1".into(),
                    failure_streak: 0,
                    evidence: HealthEvidence::Healthy {
                        completion: completion(),
                    },
                },
            )
            .await
            .map_err(|_| fixture_error())?;
            write_metering(
                scope.db(),
                app.id(),
                &MeteringRecord {
                    binding: measurement(&app, &revisions),
                    budget: BUDGET,
                    state: capacity,
                    expires_at_ms: NOW + 240_000,
                },
            )
            .await
            .map_err(|_| fixture_error())?;
            assert!(
                project(publication(scope.db(), &app).await.map_err(|_| fixture_error())?).is_none(),
                "端点截止 {endpoint_expires}、健康截止 {health_expires}、计量 {capacity:?}、指纹 {fingerprint:?}"
            );
        }
        Ok(())
    })
    .await
    .unwrap();
}

/// 单向证据不得发布：吞吐必须同时具备下载有效字节与上传实收回执。
#[tokio::test]
async fn one_way_completion_never_publishes() {
    db::Scope::run(async |scope| {
        let app = binding();
        seed_catalog(scope.db(), &app)
            .await
            .map_err(|_| fixture_error())?;
        let revisions = revisions(scope.db(), &app).await;
        let measurement = measurement(&app, &revisions);
        write_endpoint_fact(
            scope.db(),
            app.id(),
            &revisions.catalog,
            &EndpointFactRecord {
                node_id: "node-a".into(),
                endpoint_revision: "endpoint-1".into(),
                adapter_id: ADAPTER.into(),
                endpoint_fingerprint: revisions.fingerprint,
                socket_port: 8443,
                payload_limits: BUDGET,
                expires_at_ms: NOW + 240_000,
            },
        )
        .await
        .map_err(|_| fixture_error())?;
        let mut one_way = completion();
        one_way.upload_end_receipt = None;
        write_health(
            scope.db(),
            app.id(),
            &HealthRecord {
                binding: measurement.clone(),
                completed_at_ms: NOW - 10,
                expires_at_ms: NOW + 240_000,
                current_round: "round-1".into(),
                failure_streak: 0,
                evidence: HealthEvidence::Healthy {
                    completion: one_way,
                },
            },
        )
        .await
        .map_err(|_| fixture_error())?;
        write_metering(
            scope.db(),
            app.id(),
            &MeteringRecord {
                binding: measurement,
                budget: BUDGET,
                state: Capacity::Available,
                expires_at_ms: NOW + 240_000,
            },
        )
        .await
        .map_err(|_| fixture_error())?;
        assert!(
            project(
                publication(scope.db(), &app)
                    .await
                    .map_err(|_| fixture_error())?
            )
            .is_none()
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn revoked_domains_and_unregistered_adapter_close_the_candidate() {
    db::Scope::run(async |scope| {
        let app = binding();
        seed_catalog(scope.db(), &app)
            .await
            .map_err(|_| fixture_error())?;
        let revisions = revisions(scope.db(), &app).await;
        seed_evidence(
            scope.db(),
            &app,
            NOW + 240_000,
            NOW + 240_000,
            Capacity::Available,
            revisions.fingerprint,
        )
        .await
        .map_err(|_| fixture_error())?;
        assert!(
            project(
                publication(scope.db(), &app)
                    .await
                    .map_err(|_| fixture_error())?
            )
            .is_some()
        );
        // 双栏撤销后目录仍在，但节点不再满足微信配置对账。
        let a = authority(&app);
        assert_eq!(
            publish(
                scope.db(),
                &a,
                Some(1),
                &Batch {
                    generation: 2,
                    batch_id: "chain-domains-2".into(),
                    observed_at_ms: NOW - 500,
                    expires_at_ms: None,
                },
                ConfirmedInput::RevokeDomains,
                || Ok(NOW),
            )
            .await
            .map_err(|_| fixture_error())?,
            Publication::Applied
        );
        assert!(
            publication(scope.db(), &app)
                .await
                .map_err(|_| fixture_error())?
                .is_none()
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn unregistered_adapter_is_never_projected_even_with_full_evidence() {
    db::Scope::run(async |scope| {
        let app = binding();
        seed_catalog(scope.db(), &app)
            .await
            .map_err(|_| fixture_error())?;
        let revisions = revisions(scope.db(), &app).await;
        seed_evidence(
            scope.db(),
            &app,
            NOW + 240_000,
            NOW + 240_000,
            Capacity::Available,
            revisions.fingerprint,
        )
        .await
        .map_err(|_| fixture_error())?;
        let publication = publication(scope.db(), &app)
            .await
            .map_err(|_| fixture_error())?
            .unwrap();
        // 生产投影不识别任何适配器：真实数据在协议实现前不会进入 200。
        assert!(
            publication
                .snapshot
                .project(
                    &publication.snapshot.app_id,
                    &publication.hub_url,
                    NOW,
                    &DownloadPlan::Node,
                )
                .is_err()
        );
        // 只放行别的适配器同样不放行本节点。
        assert!(
            publication
                .snapshot
                .project_supported(
                    &publication.snapshot.app_id,
                    &publication.hub_url,
                    NOW,
                    &DownloadPlan::Node,
                    |key| { key == "other-adapter" }
                )
                .is_err()
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 采集批次 → 发布事实 → 端点技术事实的桥接。桥接不写健康，因此目录虽已推进，
/// 候选仍保持 503；这条边界正是「不伪造吞吐」的落点。
#[tokio::test]
async fn acquisition_batch_bridges_to_publication_facts_but_not_health() {
    db::Scope::run(async |scope| {
        let app = binding();
        crate::models::miniapp_applications::ensure_bindings(
            scope.db(),
            std::slice::from_ref(&app),
        )
        .await
        .map_err(|_| fixture_error())?;
        let observed = 1_796_083_200_000_i64;
        seed_web_job_catalog(scope.db(), 1, "bridge-1", observed, &[web_member()])
            .await
            .map_err(|_| fixture_error())?;
        let clock = std::sync::atomic::AtomicU64::new(NOW);
        let clock = &clock;
        let bridged = super::bridge::publish_catalog(scope.db(), &app, ADAPTER, BUDGET, || {
            clock.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        })
        .await
        .map_err(|_| fixture_error())?;
        assert_eq!(
            bridged,
            super::bridge::Bridged::Applied {
                generation: 1,
                members: 1
            }
        );
        // 目录与端点事实已可读，但没有健康/计量：候选仍不可用。
        // 双栏尚未写入，`with_current` 会返回空，因此这里直接读端点事实核对指纹。
        let rows = endpoint_fact_rows(scope.db(), &app)
            .await
            .map_err(|_| fixture_error())?;
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].fact.endpoint_fingerprint,
            member_endpoints(&web_member()).fingerprint()
        );
        assert_eq!(rows[0].fact.adapter_id, ADAPTER);
        // 端点事实的额度必须与配置一致：桥接不做任何裁剪或补充。
        assert_eq!(rows[0].fact.payload_limits, BUDGET);
        assert!(
            publication(scope.db(), &app)
                .await
                .map_err(|_| fixture_error())?
                .is_none()
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 预算来自配置：桥接把传入的额度原样写进端点事实，不做裁剪也不补默认值。
/// 这里用一组与契约缺省值不同的额度，验证配置值真的到了读侧会看到的地方。
#[tokio::test]
async fn bridge_writes_the_configured_budget_verbatim() {
    db::Scope::run(async |scope| {
        let app = binding();
        crate::models::miniapp_applications::ensure_bindings(
            scope.db(),
            std::slice::from_ref(&app),
        )
        .await
        .map_err(|_| fixture_error())?;
        let observed = 1_796_083_200_000_i64;
        seed_web_job_catalog(scope.db(), 1, "bridge-1", observed, &[web_member()])
            .await
            .map_err(|_| fixture_error())?;
        let configured = Budget {
            selection_max_ms: 1_200,
            selection_max_requests: 1,
            download_max_ms: 8_000,
            upload_max_ms: 3_000,
            download_max_bytes: 52_428_800,
            upload_max_bytes: 10_485_760,
            total_max_bytes: 62_914_560,
        };
        assert_eq!(
            super::bridge::publish_catalog(scope.db(), &app, ADAPTER, configured, || NOW)
                .await
                .map_err(|_| fixture_error())?,
            super::bridge::Bridged::Applied {
                generation: 1,
                members: 1
            }
        );
        let rows = endpoint_fact_rows(scope.db(), &app)
            .await
            .map_err(|_| fixture_error())?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].fact.payload_limits, configured);
        Ok(())
    })
    .await
    .unwrap();
}

/// 目录代已提交、端点事实却缺失时，重跑桥接必须补齐当前代事实。
///
/// 真实成因：端点证据表晚于桥接建立、或端点写入曾失败后，目录头已推进到
/// 某一代，`advance` 之后只返回 `Replay`。修复前 `publish_catalog` 在
/// `Unchanged` 处直接返回，该代的端点事实永远补不上，候选即使拿到真实
/// 健康也读不到节点。这里先桥接一次再清空事实表，重跑必须恢复。
#[tokio::test]
async fn rerun_backfills_endpoint_facts_for_the_current_generation() {
    db::Scope::run(async |scope| {
        let app = binding();
        crate::models::miniapp_applications::ensure_bindings(
            scope.db(),
            std::slice::from_ref(&app),
        )
        .await
        .map_err(|_| fixture_error())?;
        let observed = 1_796_083_200_000_i64;
        seed_web_job_catalog(scope.db(), 1, "bridge-1", observed, &[web_member()])
            .await
            .map_err(|_| fixture_error())?;
        let clock = std::sync::atomic::AtomicU64::new(NOW);
        let clock = &clock;
        let round = || {
            super::bridge::publish_catalog(scope.db(), &app, ADAPTER, BUDGET, || {
                clock.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            })
        };
        assert_eq!(
            round().await.map_err(|_| fixture_error())?,
            super::bridge::Bridged::Applied {
                generation: 1,
                members: 1
            }
        );
        // 模拟「目录已推进、端点事实没写成功」：留空当前代，不碰发布事实。
        scope
            .db()
            .execute_unprepared("DELETE FROM precision_speed_endpoint_facts")
            .await
            .map_err(|_| fixture_error())?;
        assert!(
            endpoint_fact_rows(scope.db(), &app)
                .await
                .map_err(|_| fixture_error())?
                .is_empty()
        );

        assert_eq!(
            round().await.map_err(|_| fixture_error())?,
            super::bridge::Bridged::Unchanged
        );
        let expected = super::publication_gate::publication_facts::catalog_revision(
            scope.db(),
            &authority(&app),
        )
        .await
        .map_err(|_| fixture_error())?
        .ok_or_else(fixture_error)?;
        let rows = endpoint_fact_rows(scope.db(), &app)
            .await
            .map_err(|_| fixture_error())?;
        assert_eq!(rows.len(), 1, "重跑必须补齐当前代端点事实");
        assert_eq!(rows[0].node_id(), "node-a");
        assert_eq!(rows[0].catalog_revision, expected);
        assert_eq!(
            rows[0].fact.endpoint_fingerprint,
            member_endpoints(&web_member()).fingerprint()
        );
        // 补写必须产出仍可用的窗口，而不是沿用采集时刻后已过期的截止。
        assert!(rows[0].fact.expires_at_ms >= NOW + super::bridge::CATALOG_TTL_MS);

        // 再次重跑不产生重复行，仍返回 Unchanged。
        assert_eq!(
            round().await.map_err(|_| fixture_error())?,
            super::bridge::Bridged::Unchanged
        );
        assert_eq!(
            endpoint_fact_rows(scope.db(), &app)
                .await
                .map_err(|_| fixture_error())?
                .len(),
            1
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 没有完整采集批次时任何路径都不写端点事实，`NotReady` 早退语义必须保留。
#[tokio::test]
async fn not_ready_batch_never_writes_endpoint_facts() {
    db::Scope::run(async |scope| {
        let app = binding();
        crate::models::miniapp_applications::ensure_bindings(
            scope.db(),
            std::slice::from_ref(&app),
        )
        .await
        .map_err(|_| fixture_error())?;
        assert_eq!(
            super::bridge::publish_catalog(scope.db(), &app, ADAPTER, BUDGET, || NOW)
                .await
                .map_err(|_| fixture_error())?,
            super::bridge::Bridged::NotReady
        );
        assert!(
            endpoint_fact_rows(scope.db(), &app)
                .await
                .map_err(|_| fixture_error())?
                .is_empty()
        );
        Ok(())
    })
    .await
    .unwrap();
}

fn web_member() -> super::web_job::node::Member {
    super::web_job::node::Member {
        id: "node-a".into(),
        host: "node-a.example.invalid:8443".into(),
        province: None,
        city: None,
        operator: None,
        lat: None,
        lon: None,
        ver: Some("2".into()),
        ping_url: "https://node-a.example.invalid:8443/hello".into(),
        download_url: "https://node-a.example.invalid:8443/download".into(),
        upload_url: "https://node-a.example.invalid:8443/upload".into(),
        socket_url: "wss://node-a.example.invalid:8443/ws".into(),
        endpoint_fingerprint: "00".into(),
        fingerprint: [0; 32],
    }
}

/// 写入一个完整采集批次并让它成为采集头，模拟采集作业刚跑完的状态。
async fn seed_web_job_catalog(
    db: &DatabaseConnection,
    generation: i64,
    batch_id: &str,
    observed: i64,
    members: &[super::web_job::node::Member],
) -> Result<(), sea_orm::DbErr> {
    let payload = serde_json::to_value(members).expect("采集成员可序列化");
    let reported = i64::try_from(members.len()).expect("成员数在 i64 内");
    db.execute_raw(sea_orm::Statement::from_sql_and_values(
        sea_orm::DbBackend::Postgres,
        "INSERT INTO precision_speed_web_job_batches
         (source, generation, batch_id, classification, failure, attempts, raw_digest,
          content_digest, reported_nodes, accepted_nodes, observed_at_ms, recorded_at_ms,
          payload)
         VALUES ($1, $2, $3, 'complete', NULL,
          jsonb_build_array(jsonb_build_object('parameterSet','default','rawDigest',NULL,'outcome','ok')),
          sha256('a'), sha256('b'), $4, $4, $5, $5, $6)",
        [
            super::web_job::source::SOURCE.into(),
            generation.into(),
            batch_id.to_owned().into(),
            reported.into(),
            observed.into(),
            payload.into(),
        ],
    ))
    .await?;
    db.execute_raw(sea_orm::Statement::from_sql_and_values(
        sea_orm::DbBackend::Postgres,
        "INSERT INTO precision_speed_web_job_heads (source, generation, updated_at_ms)
         VALUES ($1, $2, $3)",
        [
            super::web_job::source::SOURCE.into(),
            generation.into(),
            observed.into(),
        ],
    ))
    .await?;
    Ok(())
}

struct EndpointFactRow {
    catalog_revision: String,
    fact: EndpointFactRecord,
}

impl EndpointFactRow {
    fn node_id(&self) -> &str {
        &self.fact.node_id
    }
}

async fn endpoint_fact_rows(
    db: &DatabaseConnection,
    app: &Binding,
) -> Result<Vec<EndpointFactRow>, sea_orm::DbErr> {
    db.query_all_raw(sea_orm::Statement::from_sql_and_values(
        sea_orm::DbBackend::Postgres,
        "SELECT catalog_revision, evidence FROM precision_speed_endpoint_facts
         WHERE app_id = $1 ORDER BY member_key",
        [app.id().as_uuid().into()],
    ))
    .await?
    .into_iter()
    .map(|row| {
        Ok(EndpointFactRow {
            catalog_revision: row.try_get("", "catalog_revision")?,
            fact: serde_json::from_value(row.try_get::<serde_json::Value>("", "evidence")?)
                .map_err(|_| sea_orm::DbErr::RecordNotFound("端点事实不可读".into()))?,
        })
    })
    .collect()
}

fn member_endpoints(member: &super::web_job::node::Member) -> super::publication_gate::Endpoints {
    super::publication_gate::Endpoints {
        socket_url: member.socket_url.clone(),
        download_url: member.download_url.clone(),
        upload_url: member.upload_url.clone(),
        control: ControlFact::Socket.into_control(),
    }
}

/// 直接写一行端点事实，绕过写口的强类型编码。
async fn write_raw_endpoint_fact(
    db: &DatabaseConnection,
    app: &Binding,
    catalog_revision: &str,
    key: &str,
    evidence: serde_json::Value,
) -> Result<(), sea_orm::DbErr> {
    db.execute_raw(sea_orm::Statement::from_sql_and_values(
        sea_orm::DbBackend::Postgres,
        "INSERT INTO precision_speed_endpoint_facts
         (app_id, member_key, catalog_revision, evidence) VALUES ($1,$2,$3,$4)
         ON CONFLICT (app_id, member_key) DO UPDATE
         SET catalog_revision = excluded.catalog_revision, evidence = excluded.evidence",
        [
            app.id().as_uuid().into(),
            key.to_owned().into(),
            catalog_revision.to_owned().into(),
            evidence.into(),
        ],
    ))
    .await?;
    Ok(())
}

/// 线上故障的回归：健康表里有一条旧 schema 残留行（缺 `evidence` 等字段），
/// 它既不属于当前目录，也永远不会被覆盖写入。修复前 `read_records` 把这一行
/// 升级成整表 `Inconsistent`，全部候选 503；现在它只淘汰自己并留下 warn。
#[tokio::test]
async fn legacy_schema_health_row_never_blocks_the_batch() {
    db::Scope::run(async |scope| {
        let app = binding();
        seed_catalog(scope.db(), &app)
            .await
            .map_err(|_| fixture_error())?;
        let revisions = revisions(scope.db(), &app).await;
        seed_evidence(
            scope.db(),
            &app,
            NOW + 240_000,
            NOW + 240_000,
            Capacity::Available,
            revisions.fingerprint,
        )
        .await
        .map_err(|_| fixture_error())?;
        write_raw_evidence(
            scope.db(),
            "precision_speed_node_health",
            &app,
            "node-legacy",
            legacy_health_row(&app),
        )
        .await
        .map_err(|_| fixture_error())?;

        let capture = LogCapture::default();
        let output = project(
            publication(scope.db(), &app)
                .with_subscriber(log_subscriber(&capture))
                .await
                .map_err(|_| fixture_error())?,
        )
        .expect("一条残留行不得让整批候选不可用");
        assert_eq!(output["candidates"].as_array().unwrap().len(), 1);
        assert_eq!(output["candidates"][0]["id"], "node-a");
        let logs = capture.text();
        assert!(
            logs.contains("precision_speed_evidence_row_unreadable"),
            "跳过必须留痕：{logs}"
        );
        assert!(logs.contains("precision_speed_node_health"), "{logs}");
        assert!(logs.contains("\"member_key\":\"node-legacy\""), "{logs}");
        assert!(logs.contains("\"reason\":\"schema\""), "{logs}");

        // 桥接按当前目录成员清理后，残留行从表里消失，读侧不再需要跳过它。
        let removed = prune_stale_evidence(scope.db(), app.id(), &["node-a".to_owned()])
            .await
            .map_err(|_| fixture_error())?;
        assert_eq!(removed, 1);
        let capture = LogCapture::default();
        let output = project(
            publication(scope.db(), &app)
                .with_subscriber(log_subscriber(&capture))
                .await
                .map_err(|_| fixture_error())?,
        )
        .expect("清理后仍应下发");
        assert_eq!(output["candidates"][0]["id"], "node-a");
        assert!(!capture.text().contains("row_unreadable"), "残留行已删除");
        Ok(())
    })
    .await
    .unwrap();
}

/// 三张证据表逐行隔离：任一表里某节点的一行读不出来，只淘汰该节点，
/// 同批其它节点照常下发，且 warn 指向具体表与节点键。
#[tokio::test]
async fn unreadable_row_only_evicts_its_own_node() {
    for table in [
        "precision_speed_endpoint_facts",
        "precision_speed_node_health",
        "precision_speed_node_metering",
    ] {
        db::Scope::run(async |scope| {
            let app = binding();
            seed_catalog_members(scope.db(), &app, &["node-a", "node-b"])
                .await
                .map_err(|_| fixture_error())?;
            let revisions = revisions(scope.db(), &app).await;
            for node in ["node-a", "node-b"] {
                seed_node_evidence(
                    scope.db(),
                    &app,
                    node,
                    NOW + 240_000,
                    NOW + 240_000,
                    Capacity::Available,
                    revisions.fingerprint,
                )
                .await
                .map_err(|_| fixture_error())?;
            }
            // 半写入/旧 schema 的形状：合法 jsonb 对象，但缺必填字段。
            let broken = serde_json::json!({"binding": {}});
            if table == "precision_speed_endpoint_facts" {
                write_raw_endpoint_fact(scope.db(), &app, &revisions.catalog, "node-b", broken)
                    .await
                    .map_err(|_| fixture_error())?;
            } else {
                write_raw_evidence(scope.db(), table, &app, "node-b", broken)
                    .await
                    .map_err(|_| fixture_error())?;
            }

            let capture = LogCapture::default();
            let output = project(
                publication(scope.db(), &app)
                    .with_subscriber(log_subscriber(&capture))
                    .await
                    .map_err(|_| fixture_error())?,
            )
            .expect("单个节点证据损坏不得让整批不可用");
            let candidates = output["candidates"].as_array().unwrap();
            assert_eq!(candidates.len(), 1, "{table}");
            assert_eq!(candidates[0]["id"], "node-a", "{table}");
            let logs = capture.text();
            assert!(
                logs.contains("precision_speed_evidence_row_unreadable"),
                "{table}: {logs}"
            );
            assert!(logs.contains(table), "{table}: {logs}");
            assert!(
                logs.contains("\"member_key\":\"node-b\""),
                "{table}: {logs}"
            );
            Ok(())
        })
        .await
        .unwrap();
    }
}

/// 表级故障不做行级降级：查询本身读不出 `evidence` 列时，整次读取仍是
/// 不可用，而不是把所有行当成「这个节点没证据」后悄悄继续。
#[tokio::test]
async fn missing_evidence_column_is_a_table_level_failure() {
    db::Scope::run(async |scope| {
        let app = binding();
        seed_catalog(scope.db(), &app)
            .await
            .map_err(|_| fixture_error())?;
        let revisions = revisions(scope.db(), &app).await;
        seed_evidence(
            scope.db(),
            &app,
            NOW + 240_000,
            NOW + 240_000,
            Capacity::Available,
            revisions.fingerprint,
        )
        .await
        .map_err(|_| fixture_error())?;
        assert!(
            publication(scope.db(), &app)
                .await
                .map_err(|_| fixture_error())?
                .is_some()
        );
        scope
            .db()
            .execute_unprepared(
                "ALTER TABLE precision_speed_node_health RENAME COLUMN evidence TO evidence_moved",
            )
            .await
            .map_err(|_| fixture_error())?;
        assert!(
            publication(scope.db(), &app).await.is_err(),
            "列缺失属于表级故障，必须让整次读取失败"
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 写入侧清理：目录里移除的节点其证据行既不会被覆盖也不会被删除，桥接按当前
/// 成员键清理后三张表都不再留下它们；空成员集合（目录被撤销）不删任何东西。
///
/// 直接调用 `prune_stale_evidence`，不经桥接：调用点在桥接里，但清理规则本身
/// 要能单独验收。
#[tokio::test]
async fn pruning_removes_evidence_outside_the_current_catalog() {
    db::Scope::run(async |scope| {
        let app = binding();
        seed_catalog_members(scope.db(), &app, &["node-a", "node-old"])
            .await
            .map_err(|_| fixture_error())?;
        let revisions = revisions(scope.db(), &app).await;
        for node in ["node-a", "node-old"] {
            seed_node_evidence(
                scope.db(),
                &app,
                node,
                NOW + 240_000,
                NOW + 240_000,
                Capacity::Available,
                revisions.fingerprint,
            )
            .await
            .map_err(|_| fixture_error())?;
        }
        let tables = [
            "precision_speed_endpoint_facts",
            "precision_speed_node_health",
            "precision_speed_node_metering",
        ];
        let seeded = ["node-a".to_owned(), "node-old".to_owned()];
        for table in tables {
            assert_eq!(
                evidence_keys(scope.db(), table, &app)
                    .await
                    .map_err(|_| fixture_error())?,
                seeded,
                "{table} 应有三张表各自的证据行"
            );
        }

        // 空成员集合不清理：无法区分「目录真的没有成员」与「本代成员没读出来」，
        // 删光证据的代价远大于留一行残留。
        assert_eq!(
            prune_stale_evidence(scope.db(), app.id(), &[])
                .await
                .map_err(|_| fixture_error())?,
            0
        );
        for table in tables {
            assert_eq!(
                evidence_row_count(scope.db(), table, &app)
                    .await
                    .map_err(|_| fixture_error())?,
                2,
                "{table} 在空成员集合下不得被删除"
            );
        }

        // 当前目录只剩 node-a：三张表各删一行，有效行保留。
        assert_eq!(
            prune_stale_evidence(scope.db(), app.id(), &["node-a".to_owned()])
                .await
                .map_err(|_| fixture_error())?,
            3
        );
        for table in tables {
            assert_eq!(
                evidence_keys(scope.db(), table, &app)
                    .await
                    .map_err(|_| fixture_error())?,
                vec!["node-a".to_owned()],
                "{table} 只应留下当前目录成员"
            );
        }
        let output = project(
            publication(scope.db(), &app)
                .await
                .map_err(|_| fixture_error())?,
        )
        .expect("清理不影响仍属当前目录的节点");
        assert_eq!(output["candidates"][0]["id"], "node-a");

        // 重跑幂等：没有残留时不再删任何行。
        assert_eq!(
            prune_stale_evidence(scope.db(), app.id(), &["node-a".to_owned()])
                .await
                .map_err(|_| fixture_error())?,
            0
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 两轮固定相位模拟：第二轮桥接与双栏只续期，修订号不变，候选没有空窗。
///
/// 本机没有真实微信凭证、不便长跑调度时，用固定相位在数据层模拟两轮：目录与双栏
/// 各再推进一个新的批次代次，内容与第一轮完全一致。健康证据的归属必须继续成立，
/// 候选从第一轮到第二轮始终可下发——这正是「稳态不出现空窗」要验证的行为。
#[tokio::test]
async fn republishing_identical_rounds_keeps_candidates_available() {
    db::Scope::run(async |scope| {
        let app = binding();
        seed_catalog_members(scope.db(), &app, &["node-a"])
            .await
            .map_err(|_| fixture_error())?;
        let before = revisions(scope.db(), &app).await;
        seed_evidence(
            scope.db(),
            &app,
            NOW + 240_000,
            NOW + 240_000,
            Capacity::Available,
            before.fingerprint,
        )
        .await
        .map_err(|_| fixture_error())?;
        assert!(
            project(
                publication(scope.db(), &app)
                    .await
                    .map_err(|_| fixture_error())?
            )
            .is_some(),
            "第一轮证据齐全时应可下发"
        );

        // 第二轮：同一份内容、新一代次（桥接与双栏的例行续期）。
        let a = authority(&app);
        let members = vec![member("node-a")];
        let second = NOW + 1_000;
        for (batch, input) in [
            (
                Batch {
                    generation: 2,
                    batch_id: "chain-catalog-2".into(),
                    observed_at_ms: second,
                    expires_at_ms: Some(NOW + 300_000),
                },
                ConfirmedInput::Catalog(&members),
            ),
            (
                Batch {
                    generation: 2,
                    batch_id: "chain-domains-2".into(),
                    observed_at_ms: second,
                    expires_at_ms: Some(NOW + 300_000),
                },
                ConfirmedInput::Domains(&columns()),
            ),
        ] {
            assert_eq!(
                publish(scope.db(), &a, Some(1), &batch, input, || Ok(second))
                    .await
                    .map_err(|_| fixture_error())?,
                Publication::Applied,
                "新一代次应能推进有效期"
            );
        }
        // 第二轮写入的观察时刻晚于 NOW，读侧也按那一刻读，避免把「未来批次」当成不可用。
        let after = with_current(scope.db(), &a, second, async |_, facts| {
            Ok((facts.catalog.revision(), facts.domains.revision()))
        })
        .await
        .map_err(|_| fixture_error())?
        .ok_or_else(fixture_error)?;
        assert_eq!(
            (before.catalog.as_str(), before.domains.as_str()),
            (after.0.as_str(), after.1.as_str()),
            "同内容续期不得换修订号"
        );
        let reread = current(scope.db(), &source(), &DatabaseEvidence, &app, None, second)
            .await
            .map_err(|_| fixture_error())?;
        assert!(
            project(reread).is_some(),
            "续期之后候选必须仍然可下发，不能出现空窗"
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 目录内容真的换了（新增一个从未测过的成员）时，端点没变的成员仍可下发。
///
/// 线上事故的形状：`catalog` 换版（17 → 15 个成员）后，全部健康证据的归属因
/// 修订号变化一起失效，候选立刻 `missing=health` 返回 503，要等下一个错峰相位
/// 的 `:02` 健康测量重写才恢复（实测空窗约 90 秒）。端点没变的节点上一轮测的
/// 就是现在要下发的端点，换版不得让它们下线；新增成员没有证据，按设计不进候选。
#[tokio::test]
async fn catalog_content_change_keeps_measured_members_available() {
    db::Scope::run(async |scope| {
        let app = binding();
        seed_catalog_members(scope.db(), &app, &["node-a"])
            .await
            .map_err(|_| fixture_error())?;
        let before = revisions(scope.db(), &app).await;
        seed_evidence(
            scope.db(),
            &app,
            NOW + 240_000,
            NOW + 240_000,
            Capacity::Available,
            before.fingerprint,
        )
        .await
        .map_err(|_| fixture_error())?;
        assert!(
            project(
                publication(scope.db(), &app)
                    .await
                    .map_err(|_| fixture_error())?
            )
            .is_some(),
            "换版前的证据应可下发"
        );

        // 新一代目录：node-a 原样保留，另加一个本轮才出现、还没测过的 node-b。
        let a = authority(&app);
        let second = NOW + 1_000;
        let members = vec![member("node-a"), member("node-b")];
        assert_eq!(
            publish(
                scope.db(),
                &a,
                Some(1),
                &Batch {
                    generation: 2,
                    batch_id: "chain-catalog-2".into(),
                    observed_at_ms: second,
                    expires_at_ms: Some(NOW + 300_000),
                },
                ConfirmedInput::Catalog(&members),
                || Ok(second),
            )
            .await
            .map_err(|_| fixture_error())?,
            Publication::Applied
        );
        let after = with_current(scope.db(), &a, second, async |_, facts| {
            Ok(facts.catalog.revision())
        })
        .await
        .map_err(|_| fixture_error())?
        .ok_or_else(fixture_error)?;
        assert_ne!(before.catalog, after, "成员变了，修订号必须变");
        // 桥接为新一代补写端点事实：同一端点，端点代次因此不变。
        write_endpoint_fact(
            scope.db(),
            app.id(),
            &after,
            &EndpointFactRecord {
                node_id: "node-a".into(),
                endpoint_revision: "endpoint-1".into(),
                adapter_id: ADAPTER.into(),
                endpoint_fingerprint: before.fingerprint,
                socket_port: 8443,
                payload_limits: BUDGET,
                expires_at_ms: second + 240_000,
            },
        )
        .await
        .map_err(|_| fixture_error())?;

        // 健康与计量证据仍是换版前写的那份（归属里的修订号还是旧的）。
        let reread = current(scope.db(), &source(), &DatabaseEvidence, &app, None, second)
            .await
            .map_err(|_| fixture_error())?;
        let publication = reread.ok_or_else(fixture_error)?;
        let projected = publication
            .snapshot
            .project_fixture(
                &publication.snapshot.app_id,
                &publication.hub_url,
                second,
                &DownloadPlan::Node,
            )
            .map_err(|_| fixture_error())?;
        let output = serde_json::to_value(projected).map_err(|_| fixture_error())?;
        let ids = output["candidates"]
            .as_array()
            .ok_or_else(fixture_error)?
            .iter()
            .map(|candidate| candidate["id"].as_str().unwrap_or_default().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            ids,
            vec!["node-a".to_owned()],
            "端点没变的成员换版后仍可下发，没测过的新成员不进候选"
        );
        Ok(())
    })
    .await
    .unwrap();
}
