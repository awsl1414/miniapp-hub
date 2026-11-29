use super::*;

#[tokio::test]
async fn bind_waiting_for_generation_loses_at_expiry_and_reap_claims_exact_pair() {
    db_guard::Scope::run(async |scope| {
        let f = Fixture::new(scope).await;
        let files = f.another().await;
        f.reserve(&files).await;
        let staged = files
            .stage(f.upload, Bytes::from_static(JPEG))
            .await
            .unwrap();
        let generation = files.seal(f.upload, staged).await.unwrap();
        let reference = f.reference(generation);
        let control = scope.reconnect().await.unwrap();
        let blocker = control.begin().await.unwrap();
        lock_generations(&blocker, f.upload.slot, generation, None)
            .await
            .unwrap();
        let txn = files.db.begin().await.unwrap();
        let bind = files.bind_in(&txn, reference);
        let order = async {
            lock_order::wait_for_blocker(
                &control,
                &blocker,
                "SELECT id FROM miniapp_private_file_generations WHERE slot_id=",
            )
            .await;
            f.advance(UNBOUND_MS);
            blocker.commit().await.unwrap();
        };
        let (result, ()) = tokio::join!(bind, order);
        assert_eq!(result, Err(FileError::Missing));
        txn.rollback().await.unwrap();
        assert_eq!(files.reference_state(reference).await, Ok(None));
        assert_eq!(files.reap(8).await.unwrap().removed, 2);
        let key = ObjectKey::from_record(f.upload.slot.scope(), generation, ObjectKind::Full);
        assert!(!f.path(key).exists());
        Ok(())
    })
    .await
    .unwrap();
}
