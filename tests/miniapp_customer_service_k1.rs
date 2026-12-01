mod common;

#[path = "fixtures/miniapp_customer_service_k1/inbox.rs"]
mod fixture;
#[path = "fixtures/miniapp_customer_service_k1/wire.rs"]
mod wire;
#[path = "fixtures/miniapp_customer_service_k1/wire_cases.rs"]
mod wire_cases;

use fixture::{Envelope, Isolation, NOW, WEEK, app, envelope, text};
use loco_rs::{
    app::Hooks,
    boot::{self, StartMode},
    task::Vars,
};
use miniapp_hub::{
    app::App,
    platform::{
        applications::AppId,
        customer_service::inbox::{InboxError, ReceiveOutcome, receive},
    },
};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, FromQueryResult, Statement};

async fn deliver(
    db: &DatabaseConnection,
    envelope: &Envelope,
    now: u64,
) -> Result<ReceiveOutcome, InboxError> {
    let verified = envelope.verify(now);
    receive(db, text(verified)).await
}

async fn row_id(db: &DatabaseConnection, application: u8, message: u64) -> i64 {
    db.query_one_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT id FROM miniapp_customer_service_inboxes WHERE app_id = $1 AND message_id = $2",
        [
            app(application).as_uuid().into(),
            message.to_string().into(),
        ],
    ))
    .await
    .unwrap()
    .unwrap()
    .try_get("", "id")
    .unwrap()
}

#[derive(FromQueryResult)]
struct SeenInbox {
    message_id: String,
    created_seconds: Option<i64>,
    received_seconds: i64,
    expires_seconds: i64,
    content: Option<String>,
}

async fn persisted_inbox(db: &DatabaseConnection, app: AppId, id: i64) -> Option<SeenInbox> {
    db.query_one_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT message_id, created_seconds, received_seconds, expires_seconds, content
         FROM miniapp_customer_service_inboxes WHERE app_id = $1 AND id = $2",
        [app.as_uuid().into(), id.into()],
    ))
    .await
    .unwrap()
    .map(|row| SeenInbox::from_query_result(&row, "").unwrap())
}

async fn simulate_removal(db: &DatabaseConnection, app: AppId, id: i64) {
    assert_eq!(
        db.execute_raw(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM miniapp_customer_service_inboxes WHERE app_id = $1 AND id = $2",
            [app.as_uuid().into(), id.into()],
        ))
        .await
        .unwrap()
        .rows_affected(),
        1
    );
}

async fn count(db: &DatabaseConnection, sql: &str) -> i64 {
    db.query_one_raw(Statement::from_string(DbBackend::Postgres, sql))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "n")
        .unwrap()
}

#[tokio::test]
async fn concurrent_duplicates_and_conflicts_do_not_change_first_row_or_cross_app() {
    crate::common::db::Scope::run(async |scope| {
    let s = Isolation::open(scope).await;
    let db = &s.db;
    let original = envelope(1, u64::MAX, NOW, NOW, "合成首条正文");
    let (a, b, c) = tokio::join!(
        deliver(db, &original, NOW),
        deliver(db, &original, NOW),
        deliver(db, &original, NOW)
    );
    let outcomes = [a.unwrap(), b.unwrap(), c.unwrap()];
    assert_eq!(
        outcomes
            .iter()
            .filter(|&&x| x == ReceiveOutcome::Stored)
            .count(),
        1
    );
    assert_eq!(
        outcomes
            .iter()
            .filter(|&&x| x == ReceiveOutcome::Equivalent)
            .count(),
        2
    );
    assert_eq!(
        count(
            db,
            "SELECT count(*) AS n FROM miniapp_customer_service_inboxes"
        )
        .await,
        1
    );
    assert_eq!(
        deliver(db, &original, NOW + 100).await,
        Ok(ReceiveOutcome::Equivalent)
    );
    let conflict = envelope(1, u64::MAX, NOW + 10, NOW + 10, "冲突正文不可持久化");
    assert_eq!(
        deliver(db, &conflict, NOW + 10).await,
        Ok(ReceiveOutcome::Conflict)
    );
    assert_eq!(
        deliver(db, &conflict, NOW + 200).await,
        Ok(ReceiveOutcome::Conflict)
    );
    let other = envelope(2, u64::MAX, NOW, NOW, "另一个应用的正文");
    assert_eq!(deliver(db, &other, NOW).await, Ok(ReceiveOutcome::Stored));
    let id = row_id(db, 1, u64::MAX).await;
    let read = persisted_inbox(db, app(1), id).await.unwrap();
    assert_eq!(read.message_id, u64::MAX.to_string());
    assert_eq!(read.created_seconds, Some(NOW as i64));
    assert_eq!(read.received_seconds, NOW as i64);
    assert_eq!(read.expires_seconds, (NOW + WEEK) as i64);
    assert!(read.content.as_deref() == Some("合成首条正文"));
    assert!(persisted_inbox(db, app(2), id).await.is_none());
    assert_eq!(count(db, "SELECT count(*) AS n FROM miniapp_customer_service_inboxes WHERE conflict_seconds = 1750000010").await, 1);
    assert_eq!(count(db, "SELECT count(*) AS n FROM miniapp_customer_service_inboxes WHERE sender = 'synthetic-k1-sender'").await, 2);
    assert_eq!(
        count(db, "SELECT count(*) AS n FROM miniapp_identities").await,
        0
    );
    assert_eq!(
        count(db, "SELECT count(*) AS n FROM miniapp_sessions").await,
        0
    );
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn original_envelope_expires_at_exact_source_deadline_even_after_removal() {
    crate::common::db::Scope::run(async |scope| {
        let s = Isolation::open(scope).await;
        let db = &s.db;
        let prior = NOW - 49 * 3600;
        let message = envelope(1, 7, prior, NOW, "较早的持久来源");
        assert_eq!(deliver(db, &message, NOW).await, Ok(ReceiveOutcome::Stored));
        let seq = row_id(db, 1, 7).await;
        let row = persisted_inbox(db, app(1), seq).await.unwrap();
        assert_eq!(row.created_seconds, Some(prior as i64));
        assert_eq!(row.received_seconds, NOW as i64);
        assert_eq!(row.expires_seconds, (prior + WEEK) as i64);
        assert_eq!(
            deliver(db, &message, prior + WEEK - 1).await,
            Ok(ReceiveOutcome::Equivalent)
        );
        assert_eq!(
            deliver(db, &message, prior + WEEK).await,
            Ok(ReceiveOutcome::Expired)
        );
        simulate_removal(db, app(1), seq).await;
        assert_eq!(
            deliver(db, &message, prior + WEEK).await,
            Ok(ReceiveOutcome::Expired)
        );
        assert!(persisted_inbox(db, app(1), seq).await.is_none());
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn future_envelope_is_not_readable_or_promoted_by_replay() {
    crate::common::db::Scope::run(async |scope| {
    let s = Isolation::open(scope).await;
    let db = &s.db;
    let future = envelope(1, 9, NOW + 2 * WEEK, NOW, "拒绝存储此正文");
    assert_eq!(
        deliver(db, &future, NOW).await,
        Ok(ReceiveOutcome::RejectedTime)
    );
    let short_future = envelope(1, 10, NOW + 250, NOW + 300, "拒收签名领先的正文");
    assert_eq!(
        deliver(db, &short_future, NOW).await,
        Ok(ReceiveOutcome::RejectedTime)
    );
    assert_eq!(
        deliver(db, &short_future, NOW + 300).await,
        Ok(ReceiveOutcome::RejectedTime)
    );
    let corrected = envelope(1, 9, NOW + 300, NOW + 300, "墓碑仍在时不可替换");
    assert_eq!(
        deliver(db, &corrected, NOW + 300).await,
        Ok(ReceiveOutcome::RejectedTime)
    );
    assert_eq!(count(db, "SELECT count(*) AS n FROM miniapp_customer_service_inboxes WHERE sender IS NULL AND content IS NULL AND created_seconds IS NULL").await, 2);
    for message in [9, 10] {
        let id = row_id(db, 1, message).await;
        let row = persisted_inbox(db, app(1), id).await.unwrap();
        assert!(row.content.is_none() && row.created_seconds.is_none());
        simulate_removal(db, app(1), id).await;
    }
    assert_eq!(
        deliver(db, &future, NOW + 2 * WEEK).await,
        Ok(ReceiveOutcome::RejectedTime)
    );
    assert_eq!(
        deliver(db, &short_future, NOW + WEEK).await,
        Ok(ReceiveOutcome::Expired)
    );
    assert_eq!(
        count(
            db,
            "SELECT count(*) AS n FROM miniapp_customer_service_inboxes"
        )
        .await,
        0
    );
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn commit_failure_and_missing_app_return_storage_error_without_success() {
    crate::common::db::Scope::run(async |scope| {
    let s = Isolation::open(scope).await;
    let db = &s.db;
    let message = envelope(1, 81, NOW, NOW, "只允许确认已提交数据");
    db.execute_unprepared("CREATE TABLE synthetic_commit_targets (id text PRIMARY KEY);
        ALTER TABLE miniapp_customer_service_inboxes ADD CONSTRAINT synthetic_commit_fk FOREIGN KEY (message_id)
        REFERENCES synthetic_commit_targets(id) DEFERRABLE INITIALLY DEFERRED").await.unwrap();
    assert_eq!(deliver(db, &message, NOW).await, Err(InboxError::Storage));
    assert_eq!(
        count(
            db,
            "SELECT count(*) AS n FROM miniapp_customer_service_inboxes"
        )
        .await,
        0
    );
    db.execute_unprepared(
        "ALTER TABLE miniapp_customer_service_inboxes DROP CONSTRAINT synthetic_commit_fk",
    )
    .await
    .unwrap();
    assert_eq!(deliver(db, &message, NOW).await, Ok(ReceiveOutcome::Stored));
    let id = row_id(db, 1, 81).await;
    let entry = persisted_inbox(db, app(1), id).await.unwrap();
    assert_eq!(entry.created_seconds, Some(NOW as i64));
    assert_eq!(entry.received_seconds, NOW as i64);
    assert_eq!(entry.expires_seconds, (NOW + WEEK) as i64);
    assert_eq!(
        deliver(db, &envelope(3, 81, NOW, NOW, "未登记应用"), NOW).await,
        Err(InboxError::Storage)
    );
        Ok(())
    }).await.unwrap();
}
