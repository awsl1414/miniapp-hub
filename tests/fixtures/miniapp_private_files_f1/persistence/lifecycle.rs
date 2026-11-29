use super::*;

struct BeforeReferences;

#[loco_rs::prelude::async_trait]
impl MigratorTrait for BeforeReferences {
    fn migrations() -> Vec<Box<dyn migration::MigrationTrait>> {
        migration::Migrator::migrations()
            .into_iter()
            .take_while(|m| m.name() != "m20261129_154444_private_file_references")
            .collect()
    }
}

#[tokio::test]
async fn old_sealed_pair_is_quarantined_not_deleted() {
    db_guard::Scope::run_with::<BeforeReferences, _>(async |scope| {
        let f = Fixture::new(scope).await;
        let files = f.files(f.db.clone());
        f.reserve(&files).await;
        let staged = files.stage(f.upload, Bytes::from_static(JPEG)).await.unwrap();
        let work = files.claim_seal(f.upload, staged).await.unwrap();
        let (full, thumb) = materialize(&files, work).await;
        let generation = full.record.key().generation();
        let txn = f.db.begin().await.unwrap();
        change(&txn,"UPDATE miniapp_private_file_generations SET object_a=$2,length_a=$3,format_a=$4,object_b=$5,length_b=$6,format_b=$7,reap_at=NULL WHERE id=$1",
            vec![generation.into(),full.record.sha256().to_vec().into(),i32_len(full.record).unwrap().into(),format_value(full.format).into(),thumb.record.sha256().to_vec().into(),i32_len(thumb.record).unwrap().into(),format_value(thumb.format).into()]).await.unwrap();
        change(&txn, "UPDATE miniapp_private_files SET sealed=$1,staged=NULL,lease=NULL,lease_until=NULL", vec![generation.into()]).await.unwrap();
        txn.commit().await.unwrap();
        migration::Migrator::up(&f.db, None).await.unwrap();
        f.advance(UNBOUND_MS + 1);
        assert!(row(&f.db,"SELECT id FROM miniapp_private_file_generations WHERE legacy_unknown AND reap_at IS NULL",vec![]).await.unwrap().is_some());
        assert_eq!(files.reap(8).await.unwrap().removed, 1);
        assert!(f.path(full.record.key()).exists());
        let txn = f.db.begin().await.unwrap();
        assert_eq!(files.bind_in(&txn, f.reference(generation)).await,Err(FileError::Missing));
        txn.rollback().await.unwrap();
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn unbound_expiry_rollback_and_retry() {
    db_guard::Scope::run(async |scope| {
        let f = Fixture::new(scope).await;
        let mut files = f.another().await;
        files.test_clock = None;
        let control = scope.reconnect().await.unwrap();
        f.reserve(&files).await;
        let staged = files
            .stage(f.upload, Bytes::from_static(JPEG))
            .await
            .unwrap();
        assert_eq!(
            files.stage(f.upload, Bytes::from_static(JPEG)).await,
            Ok(staged)
        );
        let generation = files.seal(f.upload, staged).await.unwrap();
        let reference = f.reference(generation);
        let key = ObjectKey::from_record(f.upload.slot.scope(), generation, ObjectKind::Full);
        let txn = control.begin().await.unwrap();
        txn.execute_unprepared("CREATE TABLE synthetic_business_reference (id uuid PRIMARY KEY)")
            .await
            .unwrap();
        change(
            &txn,
            "INSERT INTO synthetic_business_reference VALUES ($1)",
            vec![reference.id.into()],
        )
        .await
        .unwrap();
        files.bind_in(&txn, reference).await.unwrap();
        txn.rollback().await.unwrap();
        assert_eq!(files.reference_state(reference).await, Ok(None));
        assert_eq!(
            get::<Option<String>>(
                &row(
                    &control,
                    "SELECT to_regclass('synthetic_business_reference')::text AS rel",
                    vec![]
                )
                .await
                .unwrap()
                .unwrap(),
                "rel"
            )
            .unwrap(),
            None
        );
        let txn = control.begin().await.unwrap();
        let now = files.time(&txn, None).await.unwrap();
        change(
            &txn,
            "UPDATE miniapp_private_file_generations SET unbound_until=$2,reap_at=$2 WHERE id=$1",
            vec![generation.into(), now.into()],
        )
        .await
        .unwrap();
        txn.commit().await.unwrap();
        let txn = control.begin().await.unwrap();
        assert_eq!(
            files.bind_in(&txn, reference).await,
            Err(FileError::Missing)
        );
        txn.rollback().await.unwrap();
        assert_eq!(
            files
                .read_variant(
                    reference.file,
                    references::ReadAccess::Evidence {
                        expires_at_ms: i64::MAX
                    },
                    ObjectKind::Full
                )
                .await,
            Err(FileError::Missing)
        );
        assert!(f.path(key).exists());
        assert_eq!(files.reap(8).await.unwrap().removed, 2);
        assert!(!f.path(key).parent().unwrap().exists());
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_clock_rechecks_session_after_slot_wait() {
    db_guard::Scope::run(async |scope| {
        let f = Fixture::new(scope).await;
        let mut files = f.another().await;
        files.test_clock = None;
        f.reserve(&files).await;
        change(&f.db, "UPDATE miniapp_sessions SET issued_at=clock_timestamp()-interval '1 minute', expires_at=clock_timestamp()+interval '1 second' WHERE id=$1", vec![f.upload.session_id.into()]).await.unwrap();
        let control = scope.reconnect().await.unwrap();
        let blocker = control.begin().await.unwrap();
        lock_slot(&blocker, f.upload.slot).await.unwrap();
        let claim = files.claim_stage(f.upload, JPEG.len(), None);
        let order = async {
            lock_order::wait_for_blocker(&control, &blocker, "SELECT released, session_id, expires_at").await;
            blocker.execute_unprepared("SELECT pg_sleep(GREATEST(0,extract(epoch FROM (max(expires_at)-clock_timestamp())))) FROM miniapp_sessions").await.unwrap();
            blocker.rollback().await.unwrap();
        };
        let (result, ()) = tokio::join!(claim, order);
        assert!(matches!(result, Err(FileError::Missing)));
        assert!(row(&control,"SELECT id FROM miniapp_private_file_generations",vec![]).await.unwrap().is_none());
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn binding_readback_and_release_survive_disconnect_and_ignore_wrong_scope() {
    db_guard::Scope::run(async |scope| {
        let f = Fixture::new(scope).await;
        let first = f.another().await;
        f.reserve(&first).await;
        let staged = first
            .stage(f.upload, Bytes::from_static(JPEG))
            .await
            .unwrap();
        let winner = first.seal(f.upload, staged).await.unwrap();
        let reference = f.reference(winner);
        let txn = first.db.begin().await.unwrap();
        first.bind_in(&txn, reference).await.unwrap();
        txn.commit().await.unwrap();
        drop(first);
        let next = f.another().await;
        assert_eq!(
            next.reference_state(reference).await,
            Ok(Some(ReferenceState::Bound))
        );
        f.advance(UNBOUND_MS + 1);
        assert_eq!(next.reap(8).await.unwrap().removed, 1);
        let txn = next.db.begin().await.unwrap();
        next.bind_in(&txn, reference).await.unwrap();
        txn.commit().await.unwrap();
        let slot = reference.file.slot;
        for other in [
            SealedFile {
                slot: Slot {
                    app: AppId::new(Uuid::new_v4()).unwrap(),
                    ..slot
                },
                ..reference.file
            },
            SealedFile {
                slot: Slot {
                    subject: Uuid::new_v4(),
                    ..slot
                },
                ..reference.file
            },
            SealedFile {
                slot: Slot {
                    purpose: Purpose::Feedback,
                    ..slot
                },
                ..reference.file
            },
            SealedFile {
                generation: staged,
                ..reference.file
            },
        ] {
            assert_eq!(
                next.read_variant(
                    other,
                    references::ReadAccess::Bound(reference.id),
                    ObjectKind::Full
                )
                .await,
                Err(FileError::Missing)
            );
        }
        assert_eq!(
            next.read_variant(
                reference.file,
                references::ReadAccess::Bound(Uuid::new_v4()),
                ObjectKind::Full
            )
            .await,
            Err(FileError::Missing)
        );
        let txn = next.db.begin().await.unwrap();
        next.release_in(&txn, reference).await.unwrap();
        txn.rollback().await.unwrap();
        assert!(
            next.read_variant(
                reference.file,
                references::ReadAccess::Bound(reference.id),
                ObjectKind::Full
            )
            .await
            .is_ok()
        );
        let txn = next.db.begin().await.unwrap();
        next.release_in(&txn, reference).await.unwrap();
        txn.commit().await.unwrap();
        drop(next);
        let third = f.another().await;
        assert_eq!(
            third.reference_state(reference).await,
            Ok(Some(ReferenceState::Released))
        );
        assert_eq!(third.reap(8).await.unwrap().removed, 1);
        let txn = third.db.begin().await.unwrap();
        third.release_in(&txn, reference).await.unwrap();
        assert_eq!(
            third.bind_in(&txn, reference).await,
            Err(FileError::Missing)
        );
        txn.commit().await.unwrap();
        f.advance(7 * reap::RECHECK_MS);
        assert_eq!(third.reap(8).await.unwrap().removed, 0);
        assert_eq!(third.reference_state(reference).await, Ok(None));
        assert!(
            row(&f.db, "SELECT id FROM miniapp_private_files", vec![])
                .await
                .unwrap()
                .is_none()
        );
        Ok(())
    })
    .await
    .unwrap();
}
