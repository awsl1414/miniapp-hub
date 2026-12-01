use loco_rs::Result;
use migration::{DbErr, MigrationTrait, Migrator, MigratorTrait, SchemaManager};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, Statement, Value, prelude::Uuid};

use crate::{
    platform::applications::AppId,
    topics::reads::{Position, PublicPostKey, sql},
};

pub(super) struct QueryMigrator;

#[async_trait::async_trait]
impl MigratorTrait for QueryMigrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut migrations = Migrator::migrations();
        migrations.push(Box::new(B2));
        migrations
    }
}

struct B2;

impl migration::MigrationName for B2 {
    fn name(&self) -> &str {
        "m20261201_020019_precision_speed_community_topics"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for B2 {
    async fn up(&self, m: &SchemaManager) -> std::result::Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(include_str!(
                "../../../migration/src/m20261201_020019_precision_speed_community_topics.up.sql"
            ))
            .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> std::result::Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(include_str!(
                "../../../migration/src/m20261201_020019_precision_speed_community_topics.down.sql"
            ))
            .await?;
        Ok(())
    }
}

pub(super) async fn execute(db: &impl ConnectionTrait, sql: &str, args: Vec<Value>) -> Result<()> {
    db.execute_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        args,
    ))
    .await?;
    Ok(())
}

pub(super) async fn app(db: &DatabaseConnection, name: &str) -> Result<(AppId, Uuid)> {
    let app = Uuid::new_v4();
    let user = Uuid::new_v4();
    execute(
        db,
        "INSERT INTO miniapp_applications VALUES ($1,$2,$2)",
        vec![app.into(), name.into()],
    )
    .await?;
    execute(
        db,
        "INSERT INTO miniapp_identities (app_id,id,open_id) VALUES ($1,$2,'synthetic')",
        vec![app.into(), user.into()],
    )
    .await?;
    execute(
        db,
        "INSERT INTO precision_speed_community_text_profiles VALUES ($1,$2,'测试昵称')",
        vec![app.into(), user.into()],
    )
    .await?;
    Ok((AppId::new(app).unwrap(), user))
}

pub(super) async fn topic(
    db: &DatabaseConnection,
    app: AppId,
    name: &str,
    count: i64,
    time: i64,
) -> Result<Uuid> {
    let id = Uuid::new_v4();
    let key = crate::topics::normalize_query(name).unwrap().unwrap().key;
    execute(
        db,
        "INSERT INTO precision_speed_community_topic_names VALUES ($1, $2, $3, $4, $5, $6)",
        vec![
            app.as_uuid().into(),
            id.into(),
            key.into(),
            name.into(),
            count.into(),
            (count > 0).then_some(time).into(),
        ],
    )
    .await?;
    Ok(id)
}

pub(super) async fn post(
    db: &DatabaseConnection,
    actor: (AppId, Uuid),
    id: u128,
    time: i64,
    state: &str,
    category: &str,
) -> Result<PublicPostKey> {
    let post_id = Uuid::from_u128(id);
    execute(db, "INSERT INTO precision_speed_community_text_posts
        (app_id,id,user_id,draft_id,draft_digest,category,title,body,revision,state,submitted_at_ms,published_at_ms,reply_count,review_fields)
        VALUES ($1,$2,$3,$4,sha256(uuid_send($2)),$7,'标题','正文',1,$5,$6,$6,0,'[]')",
        vec![actor.0.as_uuid().into(), post_id.into(), actor.1.into(), post_id.to_string().into(), state.into(), time.into(), category.into()]).await?;
    Ok(PublicPostKey {
        post_id,
        revision: 1,
        published_at_ms: time,
    })
}

pub(super) async fn link(
    db: &DatabaseConnection,
    app: AppId,
    post: PublicPostKey,
    topic: Uuid,
    pos: i32,
) -> Result<()> {
    execute(
        db,
        "INSERT INTO precision_speed_community_topic_links VALUES ($1,$2,$3,$4,$5,$6)",
        vec![
            app.as_uuid().into(),
            post.post_id.into(),
            topic.into(),
            post.revision.into(),
            pos.into(),
            post.published_at_ms.into(),
        ],
    )
    .await
}

pub(super) async fn bulk_topics(
    db: &DatabaseConnection,
    app: AppId,
    prefix: &str,
    count: i32,
) -> Result<()> {
    execute(
        db,
        "INSERT INTO precision_speed_community_topic_names
        SELECT $1, gen_random_uuid(), $2 || lpad(i::text, 5, '0'), $2 || lpad(i::text, 5, '0'), 1, i
        FROM generate_series(1, $3) i",
        vec![app.as_uuid().into(), prefix.into(), count.into()],
    )
    .await
}

pub(super) async fn bulk_posts(
    db: &DatabaseConnection,
    actor: (AppId, Uuid),
    topic: Uuid,
    count: i32,
) -> Result<()> {
    execute(db, "WITH inserted AS (
        INSERT INTO precision_speed_community_text_posts
            (app_id,id,user_id,draft_id,draft_digest,category,title,body,revision,state,submitted_at_ms,published_at_ms,reply_count,review_fields)
        SELECT $1, id, $2, id::text, sha256(uuid_send(id)), 'experience', '标题', '正文', 1, 'published', i, i, 0, '[]'
        FROM (SELECT i, gen_random_uuid() AS id FROM generate_series(1, $4) i) keys
        RETURNING id, revision, published_at_ms
    ) INSERT INTO precision_speed_community_topic_links
        SELECT $1, id, $3, revision, 0, published_at_ms FROM inserted",
        vec![actor.0.as_uuid().into(), actor.1.into(), topic.into(), count.into()]).await
}

pub(super) async fn plans(
    db: &impl ConnectionTrait,
    app: AppId,
    topic: Uuid,
    key: PublicPostKey,
) -> Result<()> {
    for (query, index, rows) in [
        (sql::prefix(app, "za", "zb", 20), "ps_topic_active_keys", 2),
        (
            sql::probe(app, "za", true, 401),
            "ps_topic_active_keys",
            401,
        ),
        (
            sql::probe(app, "zb", false, 401),
            "ps_topic_active_keys",
            401,
        ),
        (sql::recent(app, 20), "ps_topic_active_recent", 20),
        (
            sql::candidates(app, topic, 6000, None, 6),
            "ps_topic_public_feed",
            6,
        ),
        (
            sql::candidates(
                app,
                topic,
                6000,
                Some(Position {
                    published_at_ms: 25,
                    post_id: Uuid::nil(),
                }),
                6,
            ),
            "ps_topic_public_feed",
            6,
        ),
        (sql::verify(app, &[key]), "ps_topic_post_revision", 1),
        (sql::labels(app, &[key]), "_app_id_post_id_position_key", 1),
    ] {
        let mut query = query;
        query.sql = format!("EXPLAIN (ANALYZE, BUFFERS, COSTS OFF) {}", query.sql);
        let plan = db
            .query_all_raw(query)
            .await?
            .into_iter()
            .map(|row| row.try_get_by_index::<String>(0))
            .collect::<std::result::Result<Vec<_>, _>>()?
            .join("\n");
        println!("{plan}\n");
        assert!(!plan.contains("Seq Scan"), "{plan}");
        assert!(plan.contains(index), "{plan}");
        assert!(plan.contains(&format!("rows={rows} loops=1")), "{plan}");
    }
    Ok(())
}
