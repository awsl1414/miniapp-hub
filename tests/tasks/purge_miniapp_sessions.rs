use loco_rs::{
    app::Hooks,
    task::{Tasks, Vars},
    testing::prelude::boot_test,
};
use miniapp_hub::{
    app::App,
    models::{
        _entities::{miniapp_identities, miniapp_sessions},
        miniapp_sessions::Model as Session,
    },
    platform::applications::{AppId, Binding, ensure_bindings},
};
use sea_orm::{ConnectionTrait, EntityTrait, PaginatorTrait, prelude::Uuid};
use serial_test::serial;

#[tokio::test]
#[serial]
async fn registered_cleanup_is_bounded_and_repeatable_without_removing_active_sessions() {
    assert!(std::env::var("TEST_DATABASE_URL").is_ok_and(|url| !url.trim().is_empty()));
    let ctx = boot_test::<App>().await.unwrap().app_context;
    ctx.db
        .execute_unprepared("TRUNCATE precision_speed_admissions, miniapp_sessions, miniapp_identities, miniapp_applications")
        .await
        .unwrap();
    let app = AppId::new(Uuid::from_u128(1)).unwrap();
    ensure_bindings(
        &ctx.db,
        &[Binding::new(app, "cleanup".into(), "wxCleanup".into()).unwrap()],
    )
    .await
    .unwrap();
    let active_digest = [0; 32];
    let active = Session::issue(&ctx.db, app, "cleanup-subject", active_digest)
        .await
        .unwrap();
    ctx.db.execute_unprepared(
        "INSERT INTO miniapp_sessions (app_id, user_id, digest, issued_at, expires_at, revoked_at)
         SELECT app_id, user_id, decode(lpad(to_hex(i), 64, '0'), 'hex'),
                now() - interval '200 hours',
                CASE WHEN i % 2 = 0 THEN now() - interval '1 hour' ELSE now() + interval '1 hour' END,
                CASE WHEN i % 2 = 1 THEN now() ELSE NULL END
         FROM miniapp_sessions CROSS JOIN generate_series(1, 1002) AS i",
    ).await.unwrap();
    let mut tasks = Tasks::default();
    App::register_tasks(&mut tasks);
    for remaining in [3, 1, 1] {
        tasks
            .run(&ctx, "purge_miniapp_sessions", &Vars::from_args(vec![]))
            .await
            .unwrap();
        assert_eq!(
            miniapp_sessions::Entity::find()
                .count(&ctx.db)
                .await
                .unwrap(),
            remaining
        );
        assert_eq!(
            miniapp_identities::Entity::find()
                .count(&ctx.db)
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            Session::find_active(&ctx.db, app, active_digest)
                .await
                .unwrap(),
            Some(active.user_id)
        );
    }
}
