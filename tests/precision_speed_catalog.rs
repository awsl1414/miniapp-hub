mod common;

use migration::{Migrator, MigratorTrait};
use miniapp_hub::miniapps::precision_speed::catalog::{
    ApprovalEvidence, Catalog, CatalogError, CatalogNode, EndpointUrls, Observation, ProbeResult,
    Suspension, SyncSnapshot,
};
use miniapp_hub::miniapps::precision_speed::ip_region::{Operator, RegionHint};
use miniapp_hub::platform::applications::{AppId, Binding, ensure_bindings};
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone as Timestamp, Uuid};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, SqlErr, Statement};

const FIRST_CATALOG: &str = "m20261129_042222_precision_speed_snapshots";
const LAST_CATALOG: &str = "m20261129_042326_precision_speed_admissions";

struct CatalogMigrator;

impl CatalogMigrator {
    fn range(migrations: &[Box<dyn migration::MigrationTrait>]) -> std::ops::RangeInclusive<usize> {
        let position = |name| {
            migrations
                .iter()
                .position(|migration| migration.name() == name)
                .expect("缺少目录迁移边界")
        };
        let first = position(FIRST_CATALOG);
        let last = position(LAST_CATALOG);
        assert!(first <= last);
        first..=last
    }
}

impl MigratorTrait for CatalogMigrator {
    fn migrations() -> Vec<Box<dyn migration::MigrationTrait>> {
        let mut migrations = Migrator::migrations();
        migrations.truncate(*Self::range(&migrations).end() + 1);
        migrations
    }
}
const SUCCESS: ProbeResult = ProbeResult::Success { latency_ms: 12 };

fn at(seconds: i64) -> Timestamp {
    DateTimeUtc::from_timestamp(1_700_000_000 + seconds, 0)
        .unwrap()
        .fixed_offset()
}

fn node(host: &str) -> CatalogNode {
    let origin = format!("https://{host}.example.invalid");
    CatalogNode {
        country_code: "CN".into(),
        province: Some("广东".into()),
        city: Some("深圳".into()),
        operator: Some("电信".into()),
        urls: EndpointUrls {
            ping_url: format!("{origin}/hello"),
            download_url: format!("{origin}/download"),
            upload_url: format!("{origin}/upload"),
        },
    }
}

fn input(content: &str, time: i64, nodes: &[(&str, CatalogNode)]) -> SyncSnapshot {
    SyncSnapshot::new(
        content.to_owned(),
        content.as_bytes(),
        at(time),
        nodes
            .iter()
            .map(|(id, node)| ((*id).to_owned(), node.clone())),
    )
    .unwrap()
}

fn evidence(expires: i64) -> ApprovalEvidence {
    ApprovalEvidence {
        mainland_exit_ref: "test-only-mainland".into(),
        free_operator_permission_ref: "test-only-permission".into(),
        max_probes_per_hour: 6,
        wechat_registration_ref: "test-only-wechat".into(),
        device_acceptance_ref: "test-only-device".into(),
        valid_until: at(expires),
    }
}

async fn approve(db: &DatabaseConnection, app: AppId, id: &str, node: &CatalogNode, expiry: i64) {
    Catalog::approve(db, app, id, &node.urls, evidence(expiry), at(0))
        .await
        .unwrap();
}

async fn eligible(db: &DatabaseConnection, app: AppId, time: i64) -> Vec<String> {
    let mut ids: Vec<_> = Catalog::read_candidates(db, app, at(time), None)
        .await
        .unwrap()
        .into_iter()
        .flat_map(|snapshot| snapshot.candidates)
        .map(|row| row.id.rsplit_once(':').unwrap().1.to_owned())
        .collect();
    ids.sort();
    ids
}

async fn test_catalog(db: DatabaseConnection) {
    let a = AppId::new(Uuid::from_u128(1)).unwrap();
    let b = AppId::new(Uuid::from_u128(2)).unwrap();
    let unknown = AppId::new(Uuid::from_u128(3)).unwrap();
    ensure_bindings(
        &db,
        &[
            Binding::new(a, "fixture-a".into(), "fixture-a".into()).unwrap(),
            Binding::new(b, "fixture-b".into(), "fixture-b".into()).unwrap(),
        ],
    )
    .await
    .unwrap();
    let head = Catalog::head(&db).await.unwrap();
    assert!(head.version.is_none());
    assert!(
        Catalog::read_candidates(&db, a, at(0), None)
            .await
            .unwrap()
            .is_none()
    );
    let old = node("old");
    let removable = node("removable");
    let mut http = node("pending");
    http.urls.ping_url = "http://pending.example.invalid/hello".into();
    let rows = [
        ("001", old.clone()),
        ("002", removable.clone()),
        ("pending", http.clone()),
    ];
    let left = Catalog::publish(&db, head.revision, input("original", 1, &rows));
    let right = Catalog::publish(
        &db,
        head.revision,
        input("alternate", 1, &[("other", node("other"))]),
    );
    let observe_during_publish = async {
        for _ in 0..8 {
            assert!(
                Catalog::read_candidates(&db, a, at(1), None)
                    .await
                    .unwrap()
                    .is_none()
            );
            tokio::task::yield_now().await;
        }
    };
    let (first, second, ()) = tokio::join!(left, right, observe_during_publish);
    let visible = db
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT id, nodes FROM precision_speed_snapshots",
        ))
        .await
        .unwrap()
        .unwrap();
    let visible_version: i64 = visible.try_get("", "id").unwrap();
    let visible_nodes: serde_json::Value = visible.try_get("", "nodes").unwrap();
    let versions = db
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT count(*) AS n FROM precision_speed_snapshots",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(versions.try_get::<i64>("", "n").unwrap(), 1);
    let head = match (first, second) {
        (Ok(first), Err(CatalogError::Conflict)) => {
            assert_eq!(
                visible_version.to_string(),
                first.version.unwrap().to_string()
            );
            assert_eq!(
                visible_nodes,
                serde_json::to_value(
                    rows.iter()
                        .map(|(id, node)| (*id, node))
                        .collect::<std::collections::BTreeMap<_, _>>()
                )
                .unwrap()
            );
            first
        }
        (Err(CatalogError::Conflict), Ok(second)) => {
            assert_eq!(
                visible_version.to_string(),
                second.version.unwrap().to_string()
            );
            assert_eq!(visible_nodes, serde_json::json!({"other": node("other")}));
            Catalog::publish(&db, second.revision, input("original", 1, &rows))
                .await
                .unwrap()
        }
        other => panic!("预期一个 CAS 胜者和一个冲突：{other:?}"),
    };
    let original_version = head.version.unwrap();
    let duplicate = Catalog::publish(&db, head.revision, input("original", 2, &rows))
        .await
        .unwrap();
    assert_eq!(duplicate.version, head.version);
    assert_eq!(duplicate.last_synced_at, Some(at(2)));
    let stored = db
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT synced_at FROM precision_speed_snapshots WHERE source_ref = 'original'",
        ))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.try_get::<Timestamp>("", "synced_at").unwrap(), at(1));
    assert!(matches!(
        Catalog::publish(
            &db,
            duplicate.revision,
            input("original", 2, &[("002", removable.clone())])
        )
        .await,
        Err(CatalogError::DigestMismatch)
    ));
    let duplicate_sql = db.execute_raw(Statement::from_sql_and_values(DbBackend::Postgres,
        "INSERT INTO precision_speed_snapshots (source, content_sha256, source_ref, synced_at, nodes)
         SELECT source, content_sha256, source_ref, synced_at, nodes FROM precision_speed_snapshots
         WHERE id = $1", [original_version.to_string().parse::<i64>().unwrap().into()])).await.unwrap_err();
    assert!(matches!(
        duplicate_sql.sql_err(),
        Some(SqlErr::UniqueConstraintViolation(_))
    ));
    assert!(matches!(
        SyncSnapshot::new(
            "duplicate".into(),
            b"dup",
            at(2),
            [
                ("001".into(), old.clone()),
                ("001".into(), removable.clone())
            ]
        ),
        Err(CatalogError::DuplicateNode)
    ));
    let fk = Catalog::approve(&db, unknown, "001", &old.urls, evidence(5000), at(2))
        .await
        .unwrap_err();
    assert!(
        matches!(fk, CatalogError::Storage(err) if matches!(err.sql_err(), Some(SqlErr::ForeignKeyConstraintViolation(_))))
    );
    assert!(matches!(
        Catalog::approve(&db, a, "pending", &http.urls, evidence(5000), at(2)).await,
        Err(CatalogError::NotCurrentEndpoint)
    ));
    assert!(matches!(
        Catalog::approve(
            &db,
            a,
            "001",
            &old.urls,
            ApprovalEvidence {
                device_acceptance_ref: " ".into(),
                ..evidence(5000)
            },
            at(2)
        )
        .await,
        Err(CatalogError::InvalidEvidence)
    ));
    approve(&db, a, "001", &old, 5000).await;
    approve(&db, a, "002", &removable, 200).await;
    assert!(eligible(&db, a, 2).await.is_empty());
    let targets = Catalog::probe_targets(&db, a, at(2)).await.unwrap();
    assert_eq!(targets.len(), 2);
    assert!(
        Catalog::probe_targets(&db, b, at(2))
            .await
            .unwrap()
            .is_empty()
    );
    let old_target = targets.iter().find(|t| t.node_id() == "001").unwrap();
    assert_eq!(old_target.max_probes_per_hour(), 6);
    for target in &targets {
        assert_eq!(
            Catalog::record_probe(&db, target, at(3), at(3), SUCCESS)
                .await
                .unwrap(),
            Observation::Recorded
        );
    }
    assert_eq!(eligible(&db, a, 3).await, ["001", "002"]);
    assert!(eligible(&db, b, 3).await.is_empty());
    assert_eq!(
        Catalog::record_probe(&db, old_target, at(3), at(4), ProbeResult::Failure)
            .await
            .unwrap(),
        Observation::Stale
    );

    let mut changed = old.clone();
    changed.urls.upload_url = "https://old.example.invalid:443/upload".into();
    let changed_head = Catalog::publish(
        &db,
        duplicate.revision,
        input("changed", 4, &[("001", changed.clone())]),
    )
    .await
    .unwrap();
    assert!(eligible(&db, a, 4).await.is_empty());
    assert!(
        Catalog::probe_targets(&db, a, at(4))
            .await
            .unwrap()
            .is_empty()
    );
    approve(&db, a, "001", &changed, 5000).await;
    assert_eq!(
        Catalog::record_probe(&db, old_target, at(5), at(5), SUCCESS)
            .await
            .unwrap(),
        Observation::Stale
    );
    assert!(eligible(&db, a, 5).await.is_empty());
    let new_target = Catalog::probe_targets(&db, a, at(5))
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(new_target.urls(), &changed.urls);
    Catalog::record_probe(&db, &new_target, at(6), at(6), SUCCESS)
        .await
        .unwrap();
    assert_eq!(eligible(&db, a, 6).await, ["001"]);
    for time in 7..=9 {
        Catalog::record_probe(&db, &new_target, at(time), at(time), ProbeResult::Failure)
            .await
            .unwrap();
        assert_eq!(eligible(&db, a, time).await.len(), usize::from(time < 9));
    }
    for time in 10..=11 {
        Catalog::record_probe(&db, &new_target, at(time), at(time), SUCCESS)
            .await
            .unwrap();
        assert_eq!(eligible(&db, a, time).await.len(), usize::from(time == 11));
    }
    assert_eq!(eligible(&db, a, 1811).await, ["001"]);
    assert!(eligible(&db, a, 1812).await.is_empty());
    Catalog::record_probe(&db, &new_target, at(1812), at(1812), SUCCESS)
        .await
        .unwrap();
    assert!(eligible(&db, a, 1812).await.is_empty());
    Catalog::record_probe(&db, &new_target, at(1813), at(1813), SUCCESS)
        .await
        .unwrap();
    assert_eq!(eligible(&db, a, 1813).await, ["001"]);
    for time in 1814..1826 {
        Catalog::record_probe(
            &db,
            &new_target,
            at(time),
            at(time),
            if time == 1820 {
                ProbeResult::Failure
            } else {
                SUCCESS
            },
        )
        .await
        .unwrap();
    }
    let health = db.query_one_raw(Statement::from_string(DbBackend::Postgres,
        "SELECT probe_window, total_probes FROM precision_speed_admissions WHERE healthy AND node_id = '001' AND total_probes = 12"))
        .await.unwrap().unwrap();
    assert_eq!(
        health
            .try_get::<i32>("", "probe_window")
            .unwrap()
            .count_ones(),
        11
    );
    assert_eq!(health.try_get::<i16>("", "total_probes").unwrap(), 12);

    assert!(
        Catalog::suspend(&db, a, "001", &old.urls, Suspension::Revoked)
            .await
            .unwrap()
    );
    let rollback = Catalog::rollback(&db, changed_head.revision, original_version)
        .await
        .unwrap();
    assert_eq!(rollback.last_synced_at, changed_head.last_synced_at);
    assert_eq!(eligible(&db, a, 20).await, ["002"]);
    assert!(eligible(&db, a, 200).await.is_empty());
    assert_eq!(
        Catalog::record_probe(&db, old_target, at(200), at(200), SUCCESS)
            .await
            .unwrap(),
        Observation::Stale
    );
    assert!(matches!(
        Catalog::publish(&db, head.revision, input("stale", 201, &rows)).await,
        Err(CatalogError::Conflict)
    ));
    assert!(
        Catalog::suspend(&db, a, "002", &removable.urls, Suspension::Disabled)
            .await
            .unwrap()
    );
    assert!(eligible(&db, a, 21).await.is_empty());
    approve(&db, a, "001", &old, 5000).await;
    assert!(eligible(&db, a, 22).await.is_empty());
    let reapproved = Catalog::probe_targets(&db, a, at(22))
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(
        Catalog::record_probe(&db, &reapproved, at(22), at(22), SUCCESS)
            .await
            .unwrap(),
        Observation::Recorded
    );
    assert_eq!(eligible(&db, a, 22).await, ["001"]);
    Catalog::suspend(&db, a, "001", &old.urls, Suspension::Disabled)
        .await
        .unwrap();
    approve(&db, a, "001", &old, 5000).await;
    assert_eq!(
        Catalog::record_probe(&db, &reapproved, at(23), at(23), SUCCESS)
            .await
            .unwrap(),
        Observation::Stale
    );
    assert!(eligible(&db, a, 23).await.is_empty());

    let mut current = rollback;
    for i in 1..=11 {
        current = Catalog::publish(
            &db,
            current.revision,
            input(&format!("retention-{i}"), 2000 + i, &rows),
        )
        .await
        .unwrap();
    }
    assert!(matches!(
        Catalog::rollback(&db, current.revision, original_version).await,
        Err(CatalogError::UnknownVersion)
    ));
    let steps =
        u32::try_from(CatalogMigrator::range(&CatalogMigrator::migrations()).count()).unwrap();
    CatalogMigrator::down(&db, Some(steps))
        .await
        .expect("目录迁移无法回退");
    CatalogMigrator::up(&db, None)
        .await
        .expect("目录迁移无法重建");
    assert!(Catalog::head(&db).await.unwrap().version.is_none());
}

async fn test_candidate_projection(db: &DatabaseConnection) {
    let a = AppId::new(Uuid::from_u128(11)).unwrap();
    let b = AppId::new(Uuid::from_u128(12)).unwrap();
    ensure_bindings(
        db,
        &[
            Binding::new(a, "candidate-a".into(), "candidate-a".into()).unwrap(),
            Binding::new(b, "candidate-b".into(), "candidate-b".into()).unwrap(),
        ],
    )
    .await
    .unwrap();

    let local = node("local");
    let mut alias = local.clone();
    alias.urls.ping_url = "https://LOCAL.example.invalid:443/hello".into();
    let mut provincial = node("provincial");
    provincial.city = Some("广州市".into());
    let mut remote = node("remote");
    remote.province = Some("四川".into());
    remote.city = Some("成都".into());
    let mut alternate = node("alternate");
    alternate.operator = Some("中国移动".into());
    alternate.province = Some(" ".into());
    alternate.city = None;
    let b_only = node("b-only");
    let mut incompatible = node("incompatible");
    incompatible.urls.upload_url = "https://incompatible.example.invalid:0443/upload".into();
    let first_rows = [
        ("01", local),
        ("02", alias),
        ("03", provincial),
        ("04", remote),
        ("05", alternate),
        ("06", b_only),
        ("07", incompatible),
        ("pending", node("pending")),
    ];
    let empty = Catalog::head(db).await.unwrap();
    let first = Catalog::publish(
        db,
        empty.revision,
        input("projection-first", 1, &first_rows),
    )
    .await
    .unwrap();
    for (id, node) in &first_rows[..7] {
        let app = if *id == "06" { b } else { a };
        approve(db, app, id, node, 5000).await;
    }
    for app in [a, b] {
        for target in Catalog::probe_targets(db, app, at(2)).await.unwrap() {
            let ms = match target.node_id() {
                "07" => 0,
                "04" => 1,
                _ => 12,
            };
            Catalog::record_probe(
                db,
                &target,
                at(3),
                at(3),
                ProbeResult::Success { latency_ms: ms },
            )
            .await
            .unwrap();
        }
    }
    let hint = RegionHint {
        province: Some("广东省".into()),
        city: Some("深圳市".into()),
        operator: Some(Operator::Telecom),
    };
    let projected = Catalog::read_candidates(db, a, at(3), Some(&hint))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::to_value(projected).unwrap(),
        serde_json::json!({
            "snapshot_version": first.version.unwrap().to_string(),
            "candidates": [
                {"id": "speedtest-cn/CN.csv:01", "province": "广东", "city": "深圳", "operator": "电信", "ping_url": "https://local.example.invalid/hello", "download_url": "https://local.example.invalid/download", "upload_url": "https://local.example.invalid/upload"},
                {"id": "speedtest-cn/CN.csv:03", "province": "广东", "city": "广州", "operator": "电信", "ping_url": "https://provincial.example.invalid/hello", "download_url": "https://provincial.example.invalid/download", "upload_url": "https://provincial.example.invalid/upload"},
                {"id": "speedtest-cn/CN.csv:05", "province": null, "city": null, "operator": "中国移动", "ping_url": "https://alternate.example.invalid/hello", "download_url": "https://alternate.example.invalid/download", "upload_url": "https://alternate.example.invalid/upload"},
            ]
        })
    );
    let ordered_ids =
        |snapshot: miniapp_hub::miniapps::precision_speed::catalog::CandidateSnapshot| {
            snapshot
                .candidates
                .into_iter()
                .map(|candidate| candidate.id)
                .collect::<Vec<_>>()
        };
    let generic = Catalog::read_candidates(db, a, at(3), None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        ordered_ids(generic),
        [
            "speedtest-cn/CN.csv:04",
            "speedtest-cn/CN.csv:05",
            "speedtest-cn/CN.csv:01"
        ]
    );
    let partial = RegionHint {
        city: None,
        operator: None,
        ..hint.clone()
    };
    let provincial = Catalog::read_candidates(db, a, at(3), Some(&partial))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        ordered_ids(provincial),
        [
            "speedtest-cn/CN.csv:01",
            "speedtest-cn/CN.csv:03",
            "speedtest-cn/CN.csv:04"
        ]
    );
    assert_eq!(eligible(db, b, 3).await, ["06"]);

    let second_rows = [first_rows[3].clone()];
    let second = Catalog::publish(
        db,
        first.revision,
        input("projection-second", 4, &second_rows),
    )
    .await
    .unwrap();
    let first_version = first.version.unwrap();
    let second_version = second.version.unwrap();
    let switch = async {
        let mut head = second;
        for version in [first_version, second_version].into_iter().cycle().take(16) {
            head = Catalog::rollback(db, head.revision, version).await.unwrap();
        }
        head
    };
    let read = async {
        for _ in 0..16 {
            let projection = Catalog::read_candidates(db, a, at(4), Some(&hint))
                .await
                .unwrap()
                .unwrap();
            let expected = if projection.snapshot_version == first_version.to_string() {
                vec![
                    "speedtest-cn/CN.csv:01",
                    "speedtest-cn/CN.csv:03",
                    "speedtest-cn/CN.csv:05",
                ]
            } else {
                assert_eq!(projection.snapshot_version, second_version.to_string());
                vec!["speedtest-cn/CN.csv:04"]
            };
            assert_eq!(ordered_ids(projection), expected);
        }
    };
    let (head, ()) = tokio::join!(switch, read);
    Catalog::suspend(db, a, "01", &first_rows[0].1.urls, Suspension::Revoked)
        .await
        .unwrap();
    Catalog::rollback(db, head.revision, first_version)
        .await
        .unwrap();
    let after_revocation = ["02", "04", "05"];
    assert_eq!(eligible(db, a, 4).await, after_revocation);
    let no_region = RegionHint::default();
    let fallback = Catalog::read_candidates(db, a, at(4), Some(&no_region))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        ordered_ids(fallback),
        [
            "speedtest-cn/CN.csv:04",
            "speedtest-cn/CN.csv:05",
            "speedtest-cn/CN.csv:02"
        ]
    );
    assert!(
        Catalog::read_candidates(db, a, at(1804), Some(&hint))
            .await
            .unwrap()
            .is_none()
    );
    assert!(eligible(db, a, 1804).await.is_empty());
    assert!(eligible(db, b, 1804).await.is_empty());
}

#[tokio::test]
async fn postgres_candidate_projection() {
    common::db::Scope::run_with::<CatalogMigrator, _>(async |scope| {
        test_candidate_projection(scope.db()).await;
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_catalog_contract() {
    common::db::Scope::run_with::<CatalogMigrator, _>(async |scope| {
        test_catalog(scope.db().clone()).await;
        Ok(())
    })
    .await
    .unwrap();
}
