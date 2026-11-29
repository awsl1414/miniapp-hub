use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();
        db.execute_unprepared(
            r#"
CREATE TABLE precision_speed_admissions (
    app_id uuid NOT NULL REFERENCES miniapp_applications (id) ON DELETE CASCADE,
    source text COLLATE "C" NOT NULL CHECK (source = 'speedtest-cn/CN.csv'),
    node_id text COLLATE "C" NOT NULL CHECK (btrim(node_id) <> ''),
    fingerprint text COLLATE "C" NOT NULL CHECK (fingerprint ~ '^[0-9a-f]{64}$'),
    approval_revision bigint NOT NULL CHECK (approval_revision > 0),
    status text NOT NULL CHECK (status IN ('approved', 'disabled', 'revoked')),
    evidence jsonb NOT NULL CHECK (jsonb_typeof(evidence) = 'object'),
    valid_until timestamptz NOT NULL,
    last_observed_at timestamptz,
    last_success_at timestamptz,
    latency_ms integer CHECK (latency_ms >= 0),
    consecutive_successes smallint NOT NULL DEFAULT 0 CHECK (consecutive_successes BETWEEN 0 AND 2),
    consecutive_failures smallint NOT NULL DEFAULT 0 CHECK (consecutive_failures BETWEEN 0 AND 3),
    probe_window integer NOT NULL DEFAULT 0 CHECK (probe_window BETWEEN 0 AND 4095),
    total_probes smallint NOT NULL DEFAULT 0 CHECK (total_probes BETWEEN 0 AND 12),
    healthy boolean NOT NULL DEFAULT false,
    CHECK ((last_success_at IS NULL) = (latency_ms IS NULL)),
    CHECK (last_success_at IS NULL OR (last_observed_at IS NOT NULL AND last_success_at <= last_observed_at)),
    CHECK (NOT healthy OR (last_success_at IS NOT NULL AND consecutive_failures < 3)),
    PRIMARY KEY (app_id, source, node_id, fingerprint)
)
"#,
        )
        .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.drop_table(
            Table::drop()
                .table(Alias::new("precision_speed_admissions"))
                .to_owned(),
        )
        .await
    }
}
