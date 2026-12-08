#[path = "common/db.rs"]
mod db;
#[path = "common/lock_order.rs"]
mod lock_order;
#[path = "fixtures/precision_speed/publication_facts_migrations.rs"]
mod migrations;
#[path = "../src/miniapps/precision_speed/catalog/publication_gate.rs"]
mod publication_gate;

use migration::MigratorTrait;
use miniapp_hub::{log_warn, miniapps, platform, telemetry};
use platform::applications::{AppId, Binding};
use publication_gate::publication_facts::{tests::stage_catalog_for_test, *};
use sea_orm::{ConnectionTrait, DatabaseConnection, TransactionTrait, prelude::Uuid};

const NOW: u64 = 1000;
const DEADLINE: u64 = 2000;

fn binding(n: u128, external: &str) -> Binding {
    Binding::new(
        AppId::new(Uuid::from_u128(n)).unwrap(),
        format!("fixture-{n}"),
        external.to_owned(),
    )
    .unwrap()
}

fn authority(binding: &Binding) -> Authority<'_> {
    Authority {
        binding,
        catalog_source: "fixture-catalog",
        domain_source: "fixture-domain",
    }
}

fn batch(id: &str, generation: i64, expires_at_ms: Option<u64>) -> Batch {
    Batch {
        generation,
        batch_id: id.to_owned(),
        observed_at_ms: NOW - 2 + u64::try_from(generation).unwrap(),
        expires_at_ms,
    }
}

fn member(path: &str) -> Member {
    Member {
        id: "fixture-node".into(),
        label: "合成站点".into(),
        operator: None,
        province: None,
        city: None,
        lat: None,
        lon: None,
        adapter_id: "fixture-adapter".into(),
        socket_url: format!("wss://node.example.invalid:8443/{path}"),
        download_url: "https://node.example.invalid:8443/download".into(),
        upload_url: "https://node.example.invalid:8443/upload".into(),
        control: ControlFact::HttpsRequest {
            url: "https://node.example.invalid:443/select".into(),
        },
    }
}

fn columns() -> DomainColumns {
    DomainColumns {
        requestdomain: vec!["https://node.example.invalid:443".into()],
        wsrequestdomain: vec!["wss://node.example.invalid".into()],
    }
}

async fn fresh(db: &DatabaseConnection, a: &Authority<'_>, time: u64) -> Option<CurrentFacts> {
    with_current(db, a, time, async |_, facts| Ok(facts))
        .await
        .unwrap()
}

#[tokio::test]
async fn atomic_scoped_publication() {
    db::Scope::run_with::<migrations::PublicationFacts, _>(async |scope| {
        let writer = scope.db();
        let reader = scope.reconnect().await?;
        scenario(writer, &reader).await;
        reader.close().await?;
        migrations::PublicationFacts::down(writer, Some(1)).await?;
        let removed = writer.query_one_raw(sea_orm::Statement::from_string(sea_orm::DbBackend::Postgres,
            "SELECT to_regclass('precision_speed_fact_heads') IS NULL AND to_regclass('precision_speed_fact_batches') IS NULL"))
            .await?.unwrap().try_get_by_index::<bool>(0)?;
        assert!(removed);
        Ok(())
    }).await.unwrap();
}

async fn scenario(writer: &DatabaseConnection, reader: &DatabaseConnection) {
    let a_binding = binding(1, "fixture-wechat-a");
    let b_binding = binding(2, "fixture-wechat-b");
    let a = authority(&a_binding);
    let b = authority(&b_binding);
    let old = [member("old")];
    let mut another = member("second");
    another.id = "fixture-node-2".into();
    let new = [member("new"), another];
    let original = batch("c1", 1, Some(DEADLINE));
    let next = batch("c2", 2, Some(DEADLINE));
    let initial_domains = batch("d1", 1, Some(DEADLINE));
    assert_eq!(
        observed_generation(writer, &a, Stream::Catalog)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        publish(
            writer,
            &a,
            None,
            &original,
            ConfirmedInput::Catalog(&old),
            || Ok(NOW)
        )
        .await
        .unwrap(),
        Publication::Applied
    );
    assert_eq!(
        publish(
            writer,
            &a,
            None,
            &initial_domains,
            ConfirmedInput::Domains(&columns()),
            || Ok(NOW)
        )
        .await
        .unwrap(),
        Publication::Applied
    );
    assert!(fresh(reader, &b, NOW).await.is_none());
    assert_eq!(
        publish(
            writer,
            &b,
            None,
            &original,
            ConfirmedInput::Catalog(&new),
            || Ok(NOW)
        )
        .await
        .unwrap(),
        Publication::Applied
    );
    assert_eq!(
        publish(
            writer,
            &b,
            None,
            &initial_domains,
            ConfirmedInput::Domains(&columns()),
            || Ok(NOW)
        )
        .await
        .unwrap(),
        Publication::Applied
    );
    assert!(
        fresh(reader, &b, NOW).await.unwrap().members[0]
            .socket_url
            .ends_with("/new")
    );
    let initial = fresh(reader, &a, NOW).await.unwrap();
    assert!(initial.members[0].socket_url.ends_with("/old"));

    let txn = writer.begin().await.unwrap();
    assert_eq!(
        stage_catalog_for_test(&txn, &a, Some(1), &next, &new, NOW + 1)
            .await
            .unwrap(),
        Publication::Applied
    );
    assert_eq!(
        fresh(reader, &a, NOW + 1).await.unwrap().catalog,
        initial.catalog
    );
    txn.rollback().await.unwrap();
    assert_eq!(
        fresh(reader, &a, NOW + 1).await.unwrap().catalog,
        initial.catalog
    );

    let txn = writer.begin().await.unwrap();
    assert_eq!(
        stage_catalog_for_test(&txn, &a, Some(1), &next, &new, NOW + 1)
            .await
            .unwrap(),
        Publication::Applied
    );
    let late = batch("late", 3, Some(DEADLINE));
    let contender = publish(
        reader,
        &a,
        Some(1),
        &late,
        ConfirmedInput::Catalog(&old),
        || Ok(NOW + 1),
    );
    let (contender, ()) = tokio::join!(contender, async {
        lock_order::wait_for_blocker(writer, &txn, "INSERT INTO precision_speed_fact_heads").await;
        // 丢弃应用层回执后，只能用原批对账。
        txn.commit().await.unwrap();
    });
    assert_eq!(contender.unwrap(), Publication::Superseded);
    assert_eq!(
        publish(
            writer,
            &a,
            Some(1),
            &next,
            ConfirmedInput::Catalog(&new),
            || Ok(NOW + 2)
        )
        .await
        .unwrap(),
        Publication::Replay
    );
    let committed = fresh(reader, &a, NOW + 2).await.unwrap();
    assert_eq!(committed.catalog.recorded_at_ms, NOW + 1);
    assert_eq!(committed.catalog.batch, next);
    assert_eq!(committed.members.len(), 2);
    assert!(committed.members[1].socket_url.ends_with("/second"));
    let wrong_binding = binding(1, "fixture-wechat-rebound");
    assert!(
        fresh(reader, &authority(&wrong_binding), NOW + 2)
            .await
            .is_none()
    );
    let wrong_source = Authority {
        catalog_source: "fixture-untrusted",
        ..authority(&a_binding)
    };
    assert!(fresh(reader, &wrong_source, NOW + 2).await.is_none());
    assert_ne!(committed.catalog.fingerprint, initial.catalog.fingerprint);
    assert_ne!(
        committed.members[0].endpoints().fingerprint(),
        initial.members[0].endpoints().fingerprint()
    );
    assert_eq!(
        publish(
            writer,
            &a,
            Some(2),
            &next,
            ConfirmedInput::Catalog(&old),
            || Ok(NOW + 2)
        )
        .await
        .unwrap(),
        Publication::Conflict
    );
    let extended = batch("c2", 2, Some(DEADLINE + 5));
    assert_eq!(
        publish(
            writer,
            &a,
            Some(2),
            &extended,
            ConfirmedInput::Catalog(&new),
            || Ok(NOW + 2)
        )
        .await
        .unwrap(),
        Publication::Conflict
    );
    let replay_new_generation = batch("c2", 3, Some(DEADLINE + 5));
    assert_eq!(
        publish(
            writer,
            &a,
            Some(2),
            &replay_new_generation,
            ConfirmedInput::Catalog(&new),
            || Ok(NOW + 2)
        )
        .await
        .unwrap(),
        Publication::Conflict
    );

    let retagged = Batch {
        observed_at_ms: next.observed_at_ms,
        ..batch("retagged", 3, Some(DEADLINE + 5))
    };
    assert_eq!(
        publish(
            writer,
            &a,
            Some(2),
            &retagged,
            ConfirmedInput::Catalog(&new),
            || Ok(NOW + 2)
        )
        .await
        .unwrap(),
        Publication::Conflict
    );

    let domains_next = batch("d2", 2, Some(DEADLINE + 5));
    let invalid = DomainColumns {
        requestdomain: vec!["wss://node.example.invalid".into()],
        wsrequestdomain: vec![],
    };
    assert!(matches!(
        publish(
            writer,
            &a,
            Some(1),
            &domains_next,
            ConfirmedInput::Domains(&invalid),
            || Ok(NOW + 2)
        )
        .await,
        Err(StoreError::InvalidInput)
    ));
    let unchanged = fresh(reader, &a, NOW + 2).await.unwrap();
    assert_eq!(unchanged.domains, initial.domains);
    assert_eq!(
        unchanged.domain_evidence.requestdomain,
        columns().requestdomain
    );
    assert!(fresh(reader, &a, DEADLINE - 1).await.is_some());
    assert!(fresh(reader, &a, DEADLINE).await.is_none());
    assert_eq!(
        publish(
            writer,
            &a,
            Some(1),
            &initial_domains,
            ConfirmedInput::Domains(&columns()),
            || panic!("原批重放不得依赖当前授权时钟")
        )
        .await
        .unwrap(),
        Publication::Replay
    );
    assert!(fresh(reader, &a, DEADLINE).await.is_none());

    let empty = DomainColumns {
        requestdomain: columns().requestdomain,
        wsrequestdomain: vec![],
    };
    assert_eq!(
        publish(
            writer,
            &a,
            Some(1),
            &domains_next,
            ConfirmedInput::Domains(&empty),
            || Ok(NOW + 3)
        )
        .await
        .unwrap(),
        Publication::Applied
    );
    let current = fresh(reader, &a, NOW + 3).await.unwrap();
    assert_eq!(
        current.domain_evidence.requestdomain,
        columns().requestdomain
    );
    assert!(current.domain_evidence.wsrequestdomain.is_empty());
    assert_ne!(
        current.domain_evidence.revision,
        initial.domain_evidence.revision
    );
    assert_eq!(
        observed_generation(reader, &a, Stream::Domains)
            .await
            .unwrap(),
        Some(2)
    );
    let complete_empty = batch("c3", 3, Some(DEADLINE + 5));
    assert_eq!(
        publish(
            writer,
            &a,
            Some(2),
            &complete_empty,
            ConfirmedInput::Catalog(&[]),
            || Ok(NOW + 4)
        )
        .await
        .unwrap(),
        Publication::Applied
    );
    assert!(fresh(reader, &a, NOW + 4).await.unwrap().members.is_empty());
    let revoked = batch("d3", 3, None);
    assert_eq!(
        publish(
            writer,
            &a,
            Some(2),
            &revoked,
            ConfirmedInput::RevokeDomains,
            || Ok(NOW + 5)
        )
        .await
        .unwrap(),
        Publication::Applied
    );
    assert!(fresh(reader, &a, NOW + 5).await.is_none());
    let premature_restore = Batch {
        observed_at_ms: revoked.observed_at_ms,
        ..batch("d4", 4, Some(DEADLINE + 5))
    };
    assert_eq!(
        publish(
            writer,
            &a,
            Some(3),
            &premature_restore,
            ConfirmedInput::Domains(&columns()),
            || Ok(NOW + 5)
        )
        .await
        .unwrap(),
        Publication::Conflict
    );
    assert!(fresh(reader, &a, NOW + 5).await.is_none());
    assert!(fresh(reader, &b, NOW + 5).await.is_some());
    let revoked = batch("c4", 4, None);
    assert_eq!(
        publish(
            writer,
            &a,
            Some(3),
            &revoked,
            ConfirmedInput::RevokeCatalog,
            || Ok(NOW + 6)
        )
        .await
        .unwrap(),
        Publication::Applied
    );
    assert_eq!(
        observed_generation(reader, &a, Stream::Catalog)
            .await
            .unwrap(),
        Some(4)
    );
    assert!(fresh(reader, &a, NOW + 6).await.is_none());

    let new_app = binding(3, "fixture-wechat-clock");
    let new_authority = authority(&new_app);
    for final_sample in [Err(StoreError::ClockUnavailable), Ok(NOW - 1)] {
        let sample = std::cell::Cell::new(Some(final_sample));
        let called = std::cell::Cell::new(false);
        let result = publish(
            writer,
            &new_authority,
            None,
            &original,
            ConfirmedInput::Catalog(&old),
            || {
                if called.replace(true) {
                    sample.take().unwrap()
                } else {
                    Ok(NOW)
                }
            },
        )
        .await;
        assert!(matches!(result, Err(StoreError::ClockUnavailable)));
        assert!(
            observed_generation(reader, &new_authority, Stream::Catalog)
                .await
                .unwrap()
                .is_none()
        );
    }
}
