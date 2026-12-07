use super::*;
use serde_json::json;

#[tokio::test]
async fn program_requires_enabled_app_and_a2_binding() {
    crate::common::db::Scope::run(async |scope| {
        let s = Isolation::open(scope).await;
        // 缺安全回调的程序收件只跳过装配，进程照常启动：本用例改为核对「推送不被受理」，
        // 而不是期待启动失败。
        let ctx = wire::context(&s, &["customer-k1-1"], false).await;
        if let Err(error) = boot::run_app::<App>(&StartMode::ServerOnly, ctx).await {
            panic!("缺回调只应跳过客服收件域，不应拒启：{error:?}");
        }
        // 停用的应用不得声明启用中的能力：这是配置错误，仍然拒启。
        let ctx = wire::context(&s, &["customer-k1-3"], true).await;
        assert!(
            boot::run_app::<App>(&StartMode::ServerOnly, ctx)
                .await
                .is_err()
        );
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
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn http_ack_requires_committed_program_text_or_durable_equivalent() {
    crate::common::db::Scope::run(async |scope| {
    let s = Isolation::open(scope).await;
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
    let row = persisted_inbox(db, app(1), id).await.unwrap();
    assert!(row.content.as_deref() == Some("程序首条合成正文"));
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
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn retired_tasks_are_unregistered_and_cannot_touch_inbox_rows() {
    crate::common::db::Scope::run(async |scope| {
        let db = scope.db();
        assert_eq!(count(db, "SELECT count(*) AS n FROM seaql_migrations WHERE version = 'm20261130_120425_miniapp_trusted_job_clean'").await, 1);
        for table in ["authority", "logins", "issues", "claims", "effects", "prepared"] {
            assert_eq!(count(db, &format!("SELECT count(*) AS n FROM trusted_clean_{table}")).await, 0);
        }
        let s = Isolation::open(scope).await;
        let ctx = wire::context(&s, &["customer-k1-1", "customer-k1-2"], true).await;
        App::before_run(&ctx).await.unwrap();
        let now = wire::now();
        for (app, msg, time) in [
            (1, 51, now),
            (1, 52, now - WEEK - 2),
            (2, 53, now - WEEK - 2),
        ] {
            assert_eq!(
                deliver(
                    &s.db,
                    &envelope(app, msg, time, time, "隔离收件合成正文"),
                    time
                )
                .await,
                Ok(ReceiveOutcome::Stored)
            );
        }
        let name = "miniapp_customer_service_inbox".to_owned();
        for args in [
            &["read"][..],
            &["read", "actor:operator"],
            &["read", "bearer:session"],
            &["clean"],
        ] {
            let vars = Vars::from_args(args.iter().map(|arg| (*arg).to_owned()).collect());
            assert!(matches!(
                boot::run_task::<App>(&ctx, Some(&name), &vars).await,
                Err(loco_rs::Error::TaskNotFound(task)) if task == name
            ));
        }
        for (application, message) in [(1, 51), (1, 52), (2, 53)] {
            let id = row_id(&s.db, application, message).await;
            let row = persisted_inbox(&s.db, app(application), id).await.unwrap();
            assert!(row.content.as_deref() == Some("隔离收件合成正文"));
        }
        Ok(())
    })
    .await
    .unwrap();
}
