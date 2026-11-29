use super::*;
use serde_json::json;

#[test]
fn ci_database_guard_requires_literal_loopback_and_no_query() {
    use reqwest::Url;
    for input in [
        "postgres://127.0.0.1/miniapp_hub_test",
        "postgres://[::1]/miniapp_hub_test",
    ] {
        assert_eq!(
            fixture::allowed_database(&Url::parse(input).unwrap()),
            Some("miniapp_hub_test")
        );
    }
    for input in [
        "postgres://192.0.2.1/miniapp_hub_test",
        "postgres://localhost/miniapp_hub_test",
        "postgres://127.0.0.1/miniapp_hub_test?sslmode=disable",
        "postgres://127.0.0.1/miniapp_hub_test?",
        "postgres://127.0.0.1/miniapp_hub_customer_k1_implementation_test",
        "postgres://127.0.0.1/miniapp_hub_customer_k1_clean_implementation_test?host=192.0.2.1",
    ] {
        assert!(fixture::allowed_database(&Url::parse(input).unwrap()).is_none());
    }
}

#[tokio::test]
async fn program_requires_enabled_app_and_a2_binding() {
    let s = Isolation::open().await;
    for (programs, bind) in [
        (vec!["customer-k1-1"], false),
        (vec!["customer-k1-3"], true),
        (vec!["customer-k1-1", "customer-k1-1"], true),
    ] {
        let ctx = wire::context(&s, &programs, bind).await;
        assert!(
            boot::run_app::<App>(&StartMode::ServerOnly, ctx)
                .await
                .is_err()
        );
    }
    let ctx = wire::context(&s, &[], true).await;
    let server = wire::Server::start(wire::router(&ctx).await).await;
    let now = wire::now();
    assert_eq!(
        server
            .push(1, &envelope(1, 100, now, now, "合成原生模式"))
            .await,
        (503, String::new())
    );
    assert_eq!(
        count(
            &s.db,
            "SELECT count(*) AS n FROM miniapp_customer_service_inboxes"
        )
        .await,
        0
    );
    drop(server);
    s.close().await;
}

#[tokio::test]
async fn http_ack_requires_committed_program_text_or_durable_equivalent() {
    let s = Isolation::open().await;
    let db = &s.db;
    let ctx = wire::context(&s, &["customer-k1-1"], true).await;
    let server = wire::Server::start(wire::router(&ctx).await).await;
    let now = wire::now();
    let original = envelope(1, u64::MAX, now, now, "程序首条合成正文");
    let native = envelope(2, u64::MAX, now, now, "另一应用保持原生");
    assert_eq!(server.push(2, &native).await, (503, String::new()));
    assert_eq!(server.push(2, &original).await, (403, String::new()));
    for (kind, extra) in [
        ("image", json!({})),
        ("miniprogrampage", json!({})),
        ("event", json!({"Event":"user_enter_tempsession"})),
    ] {
        let mut payload = extra;
        payload["MsgType"] = json!(kind);
        payload["ToUserName"] = json!("gh_synthetic");
        assert_eq!(
            server
                .push(1, &fixture::signed_payload(1, now, payload))
                .await,
            (503, String::new())
        );
    }
    assert_eq!(
        server
            .push(1, &envelope(1, 7, now + 600, now, "未来不能 ACK"))
            .await,
        (400, String::new())
    );
    let resigned_too_early = envelope(1, 9, now, now - 1, "源时钟晚于验签时钟");
    assert_eq!(
        server.push(1, &resigned_too_early).await,
        (400, String::new())
    );
    let (a, b) = tokio::join!(server.push(1, &original), server.push(1, &original));
    assert_eq!(a, (200, "success".into()));
    assert_eq!(b, a);
    assert_eq!(
        count(
            db,
            "SELECT count(*) AS n FROM miniapp_customer_service_inboxes WHERE content IS NOT NULL"
        )
        .await,
        1
    );
    assert_eq!(
        server
            .push(1, &envelope(1, u64::MAX, now, now, "冲突不能替换"))
            .await,
        (400, String::new())
    );
    let id = row_id(db, 1, u64::MAX).await;
    let row = read_unexpired(db, app(1), id, wire::now())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.content_for_authorized_delivery(), "程序首条合成正文");
    assert_eq!(count(db, "SELECT count(*) AS n FROM miniapp_customer_service_inboxes WHERE conflict_seconds IS NOT NULL").await, 1);

    db.execute_unprepared("CREATE TABLE wire_commit_gate (id text PRIMARY KEY);
        INSERT INTO wire_commit_gate VALUES ('7'), ('9'), ('18446744073709551615');
        ALTER TABLE miniapp_customer_service_inboxes ADD CONSTRAINT wire_commit_fk FOREIGN KEY (message_id)
        REFERENCES wire_commit_gate(id) DEFERRABLE INITIALLY DEFERRED").await.unwrap();
    let retry = envelope(1, 8, now, now, "提交失败不得 ACK");
    assert_eq!(server.push(1, &retry).await, (503, String::new()));
    assert_eq!(
        count(
            db,
            "SELECT count(*) AS n FROM miniapp_customer_service_inboxes WHERE message_id = '8'"
        )
        .await,
        0
    );
    db.execute_unprepared("INSERT INTO wire_commit_gate VALUES ('8')")
        .await
        .unwrap();
    assert_eq!(server.push(1, &retry).await, (200, "success".into()));
    drop(server);
    s.close().await;
}

struct Job {
    app: AppId,
    id: i64,
    action: Action,
    checks: AtomicUsize,
    allow_recheck: AtomicBool,
    deliveries: AtomicUsize,
}

#[async_trait::async_trait]
impl TrustedInboxJob for Job {
    fn app(&self) -> AppId {
        self.app
    }
    fn read_id(&self) -> Option<i64> {
        Some(self.id)
    }
    async fn authorized(&self, app: AppId, action: Action) -> bool {
        let count = self.checks.fetch_add(1, Ordering::SeqCst);
        self.app == app
            && self.action == action
            && (count == 0 || self.allow_recheck.load(Ordering::SeqCst))
    }
    async fn deliver(
        &self,
        entry: miniapp_hub::platform::customer_service::inbox::InboxEntry,
        deadline: tokio::time::Instant,
    ) -> bool {
        assert!(deadline > tokio::time::Instant::now());
        assert!(deadline <= tokio::time::Instant::now() + std::time::Duration::from_secs(5));
        assert_eq!(entry.app(), self.app);
        assert_eq!(entry.local_id(), self.id);
        assert!(entry.content_for_authorized_delivery() == "隔离输出合成正文");
        self.deliveries.fetch_add(1, Ordering::SeqCst);
        true
    }
}

async fn task(ctx: &loco_rs::app::AppContext, args: &[&str]) -> loco_rs::Result<()> {
    boot::run_task::<App>(
        ctx,
        Some(&"miniapp_customer_service_inbox".to_owned()),
        &Vars::from_args(args.iter().map(|arg| (*arg).to_owned()).collect()),
    )
    .await
}

fn bind(
    ctx: &loco_rs::app::AppContext,
    application: u8,
    id: i64,
    action: Action,
    recheck: bool,
) -> Arc<Job> {
    let job = Arc::new(Job {
        app: app(application),
        id,
        action,
        checks: 0.into(),
        allow_recheck: recheck.into(),
        deliveries: 0.into(),
    });
    ctx.shared_store
        .insert(Arc::new(JobBinding::new(job.clone())));
    job
}

#[tokio::test]
async fn tasks_require_current_app_action_and_expiry_before_isolated_delivery() {
    let s = Isolation::open().await;
    let ctx = wire::context(&s, &["customer-k1-1", "customer-k1-2"], true).await;
    App::before_run(&ctx).await.unwrap();
    let now = wire::now();
    for (app, id, time) in [
        (1, 51, now),
        (1, 52, now - WEEK - 2),
        (2, 53, now - WEEK - 2),
    ] {
        assert_eq!(
            deliver(
                &s.db,
                &envelope(app, id, time, time, "隔离输出合成正文"),
                time
            )
            .await,
            Ok(ReceiveOutcome::Stored)
        );
    }
    let id = row_id(&s.db, 1, 51).await;
    let expired = row_id(&s.db, 1, 52).await;
    assert!(task(&ctx, &["read"]).await.is_err());
    assert!(task(&ctx, &["read", "actor:operator"]).await.is_err());
    assert!(task(&ctx, &["read", "bearer:session"]).await.is_err());
    let cross = bind(&ctx, 2, id, Action::Read, true);
    assert!(task(&ctx, &["read"]).await.is_err());
    assert_eq!(cross.deliveries.load(Ordering::SeqCst), 0);
    let revoked = bind(&ctx, 1, id, Action::Read, false);
    assert!(task(&ctx, &["read"]).await.is_err());
    assert_eq!(revoked.checks.load(Ordering::SeqCst), 2);
    assert_eq!(revoked.deliveries.load(Ordering::SeqCst), 0);
    let old = bind(&ctx, 1, expired, Action::Read, true);
    assert!(task(&ctx, &["read"]).await.is_err());
    assert_eq!(old.deliveries.load(Ordering::SeqCst), 0);
    bind(&ctx, 1, id, Action::Read, true);
    assert!(task(&ctx, &["clean"]).await.is_err());
    let valid = bind(&ctx, 1, id, Action::Read, true);
    assert!(task(&ctx, &["read"]).await.is_ok());
    assert!(task(&ctx, &["read"]).await.is_err());
    assert_eq!(valid.deliveries.load(Ordering::SeqCst), 1);
    let clean = bind(&ctx, 1, 0, Action::Clean, true);
    assert!(task(&ctx, &["clean"]).await.is_ok());
    assert_eq!(clean.deliveries.load(Ordering::SeqCst), 0);
    assert_eq!(
        count(
            &s.db,
            "SELECT count(*) AS n FROM miniapp_customer_service_inboxes WHERE message_id = '52'"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &s.db,
            "SELECT count(*) AS n FROM miniapp_customer_service_inboxes WHERE message_id = '53'"
        )
        .await,
        1
    );
    s.close().await;
}
