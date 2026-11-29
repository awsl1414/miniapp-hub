use migration::{Migrator, MigratorTrait};
use miniapp_hub::miniapps::precision_speed::catalog::{
    ApprovalEvidence, Catalog, CatalogError, CatalogNode, EndpointUrls, Observation, ProbeResult,
    Suspension, SyncSnapshot,
};
use miniapp_hub::platform::applications::{AppId, Binding, ensure_bindings};
use reqwest::Url;
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone as Timestamp, Uuid};
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, SqlErr, Statement,
};

const TEST_DBS: [&str; 2] = ["miniapp_hub_precision_catalog_test", "miniapp_hub_test"];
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
    let mut ids: Vec<_> = Catalog::read_candidates(db, app, at(time))
        .await
        .unwrap()
        .unwrap()
        .eligible
        .into_iter()
        .map(|row| row.node_id)
        .collect();
    ids.sort();
    ids
}

async fn test_catalog(db: DatabaseConnection) {
    CatalogMigrator::up(&db, None)
        .await
        .expect("独立 schema 迁移失败");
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
        Catalog::read_candidates(&db, a, at(0))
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
            if let Some(current) = Catalog::read_candidates(&db, a, at(1)).await.unwrap() {
                let ids = current
                    .snapshot
                    .nodes
                    .keys()
                    .map(String::as_str)
                    .collect::<Vec<_>>();
                assert!(ids == ["001", "002", "pending"] || ids == ["other"]);
                assert!(current.eligible.is_empty());
            }
            tokio::task::yield_now().await;
        }
    };
    let (first, second, ()) = tokio::join!(left, right, observe_during_publish);
    let visible = Catalog::read_candidates(&db, a, at(1))
        .await
        .unwrap()
        .unwrap();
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
            assert_eq!(visible.snapshot.info.version, first.version.unwrap());
            assert_eq!(
                visible
                    .snapshot
                    .nodes
                    .clone()
                    .into_iter()
                    .collect::<Vec<_>>(),
                rows.iter()
                    .map(|(id, node)| ((*id).into(), node.clone()))
                    .collect::<Vec<_>>()
            );
            first
        }
        (Err(CatalogError::Conflict), Ok(second)) => {
            assert_eq!(visible.snapshot.info.version, second.version.unwrap());
            assert_eq!(
                visible.snapshot.nodes.into_iter().collect::<Vec<_>>(),
                [("other".into(), node("other"))]
            );
            Catalog::publish(&db, second.revision, input("original", 1, &rows))
                .await
                .unwrap()
        }
        other => panic!("预期一个 CAS 胜者和一个冲突：{other:?}"),
    };
    assert!(visible.eligible.is_empty());
    let original_version = head.version.unwrap();
    let duplicate = Catalog::publish(&db, head.revision, input("original", 2, &rows))
        .await
        .unwrap();
    assert_eq!(duplicate.version, head.version);
    assert_eq!(duplicate.last_synced_at, Some(at(2)));
    let stored = Catalog::read_candidates(&db, a, at(2))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.snapshot.info.synced_at, at(1));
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
    let candidate = &Catalog::read_candidates(&db, a, at(1825))
        .await
        .unwrap()
        .unwrap()
        .eligible[0];
    assert_eq!(
        (candidate.successful_probes, candidate.total_probes),
        (11, 12)
    );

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

#[tokio::test]
async fn postgres_catalog_contract() {
    let uri =
        std::env::var("TEST_DATABASE_URL").expect("必须显式提供目录测试专库 TEST_DATABASE_URL");
    let parsed = Url::parse(&uri).expect("测试专库连接格式无效");
    let declared_name = parsed
        .path()
        .strip_prefix('/')
        .filter(|name| TEST_DBS.contains(name))
        .expect("TEST_DATABASE_URL 必须指向目录测试专库");
    assert!(
        matches!(parsed.scheme(), "postgres" | "postgresql")
            && !parsed
                .query_pairs()
                .any(|(key, _)| matches!(key.as_ref(), "dbname" | "database" | "options")),
        "TEST_DATABASE_URL 必须指向目录测试专库"
    );
    let mut options = ConnectOptions::new(uri);
    options.sqlx_logging(false);
    let admin = Database::connect(options.clone())
        .await
        .unwrap_or_else(|_| panic!("无法连接目录测试专库"));
    let name: String = admin
        .query_one_raw(Statement::from_string(
            DbBackend::Postgres,
            "SELECT current_database() AS name",
        ))
        .await
        .expect("无法确认目录测试专库名")
        .unwrap()
        .try_get("", "name")
        .unwrap();
    assert_eq!(name, declared_name, "连接的数据库不是声明的目录测试专库");
    let schema = format!("catalog_{}", Uuid::new_v4().simple());
    admin
        .execute_unprepared(&format!("CREATE SCHEMA {schema}"))
        .await
        .expect("无法创建隔离 schema");
    options.set_schema_search_path(&schema);
    let result = tokio::spawn(async move {
        let db = Database::connect(options)
            .await
            .unwrap_or_else(|_| panic!("无法连接目录隔离 schema"));
        test_catalog(db).await;
    })
    .await;
    admin
        .execute_unprepared(&format!("DROP SCHEMA {schema} CASCADE"))
        .await
        .expect("无法清理隔离 schema");
    if let Err(err) = result {
        std::panic::resume_unwind(err.into_panic());
    }
}
