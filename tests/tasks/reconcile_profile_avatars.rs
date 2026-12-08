use loco_rs::{
    app::Hooks,
    task::{Tasks, Vars},
};
use miniapp_hub::app::App;

#[tokio::test]
async fn registered_task_has_no_caller_selected_scope_and_is_idle_by_default() {
    crate::common::db::Scope::run(async |scope| {
        let ctx = crate::common::boot(scope.db().clone()).await?.app_context;
        let mut tasks = Tasks::default();
        App::register_tasks(&mut tasks);
        let run = async |vars| tasks.run(&ctx, "reconcile_profile_avatars", &vars).await;
        assert!(
            run(Vars::from_args(vec!["app:alpha".into()]))
                .await
                .is_err()
        );
        run(Vars::default()).await?;
        run(Vars::default()).await
    })
    .await
    .unwrap();
}
