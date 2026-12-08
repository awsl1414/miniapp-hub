use sea_orm::{DbBackend, Statement, Value, prelude::Uuid};

use crate::platform::applications::AppId;

use super::{Position, PublicPostKey};

pub(super) fn head(app: AppId, topic: Uuid) -> Statement {
    stmt(
        "SELECT id AS topic_id, display_name AS name, public_post_count
         FROM precision_speed_community_topic_names WHERE app_id = $1 AND id = $2",
        [app.as_uuid().into(), topic.into()],
    )
}

pub(crate) fn recent(app: AppId, limit: i64) -> Statement {
    stmt(
        "SELECT id AS topic_id, display_name AS name, public_post_count
         FROM precision_speed_community_topic_names WHERE app_id = $1 AND public_post_count > 0
         ORDER BY last_published_at_ms DESC, id DESC LIMIT $2",
        [app.as_uuid().into(), limit.into()],
    )
}

pub(crate) fn prefix(app: AppId, key: &str, upper: &str, limit: i64) -> Statement {
    stmt(
        "SELECT id AS topic_id, display_name AS name, public_post_count, normalized_name
         FROM precision_speed_community_topic_names WHERE app_id = $1 AND public_post_count > 0
           AND normalized_name >= $2 AND normalized_name < $3
         ORDER BY normalized_name LIMIT $4",
        [app.as_uuid().into(), key.into(), upper.into(), limit.into()],
    )
}

pub(crate) fn probe(app: AppId, bound: &str, before: bool, limit: i64) -> Statement {
    let operator = if before { "<" } else { ">=" };
    stmt(
        format!(
            "SELECT id AS topic_id, display_name AS name, public_post_count, normalized_name
         FROM precision_speed_community_topic_names WHERE app_id = $1 AND public_post_count > 0
           AND normalized_name {operator} $2
         ORDER BY normalized_name LIMIT $3"
        ),
        [app.as_uuid().into(), bound.into(), limit.into()],
    )
}

pub(crate) fn candidates(
    app: AppId,
    topic: Uuid,
    as_of: i64,
    after: Option<Position>,
    limit: i64,
) -> Statement {
    let mut args = vec![
        app.as_uuid().into(),
        topic.into(),
        as_of.into(),
        limit.into(),
    ];
    let seek = if let Some(after) = after {
        args.extend([Value::from(after.published_at_ms), after.post_id.into()]);
        "AND (published_at_ms, post_id) < ($5, $6)"
    } else {
        ""
    };
    stmt(
        format!(
            "SELECT post_id, revision, published_at_ms
         FROM precision_speed_community_topic_links
         WHERE app_id = $1 AND topic_id = $2 AND published_at_ms <= $3 {seek}
         ORDER BY published_at_ms DESC, post_id DESC LIMIT $4"
        ),
        args,
    )
}

const KEYS: &str = "unnest($2::uuid[], $3::bigint[], $4::bigint[])
    AS k(post_id, revision, published_at_ms)";

pub(crate) fn verify(app: AppId, keys: &[PublicPostKey]) -> Statement {
    stmt(
        format!(
            "SELECT k.* FROM {KEYS}
         JOIN LATERAL (
           SELECT 1 FROM precision_speed_community_text_posts p
           WHERE p.app_id = $1 AND p.id = k.post_id AND p.revision = k.revision
             AND p.state = 'published' AND p.published_at_ms = k.published_at_ms
           LIMIT 1
         ) p ON true"
        ),
        key_args(app, keys),
    )
}

pub(crate) fn labels(app: AppId, keys: &[PublicPostKey]) -> Statement {
    stmt(
        format!(
            "SELECT k.*, n.id AS topic_id, n.display_name AS name, n.public_post_count
         FROM {KEYS}
         JOIN LATERAL (
           SELECT topic_id, position FROM precision_speed_community_topic_links
           WHERE app_id = $1 AND post_id = k.post_id
             AND revision = k.revision AND published_at_ms = k.published_at_ms
           ORDER BY position LIMIT 5
         ) l ON true
         JOIN LATERAL (
           SELECT id, display_name, public_post_count FROM precision_speed_community_topic_names
           WHERE app_id = $1 AND id = l.topic_id LIMIT 1
         ) n ON true
         ORDER BY k.post_id, l.position"
        ),
        key_args(app, keys),
    )
}

fn key_args(app: AppId, keys: &[PublicPostKey]) -> [Value; 4] {
    [
        app.as_uuid().into(),
        keys.iter()
            .map(|key| key.post_id)
            .collect::<Vec<_>>()
            .into(),
        keys.iter()
            .map(|key| key.revision)
            .collect::<Vec<_>>()
            .into(),
        keys.iter()
            .map(|key| key.published_at_ms)
            .collect::<Vec<_>>()
            .into(),
    ]
}

fn stmt(sql: impl Into<String>, values: impl IntoIterator<Item = Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, sql, values)
}
