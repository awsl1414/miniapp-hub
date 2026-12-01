use sea_orm_migration::{
    prelude::*,
    sea_orm::{ConnectionTrait, DbBackend, TransactionTrait},
};

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        apply(m, UP).await
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        apply(m, DOWN).await
    }
}

async fn apply(m: &SchemaManager<'_>, sql: &str) -> Result<(), DbErr> {
    let db = m.get_connection();
    if db.get_database_backend() != DbBackend::Postgres {
        return Err(DbErr::Custom("R4 CLEAN 迁移仅支持 PostgreSQL".into()));
    }
    let txn = db.begin().await?;
    let row = txn
        .query_one_raw(sea_orm_migration::sea_orm::Statement::from_string(
            DbBackend::Postgres,
            "SELECT pg_catalog.current_schema()::pg_catalog.text AS name,
                    pg_catalog.current_setting('search_path') AS path",
        ))
        .await?
        .ok_or_else(|| DbErr::Custom("缺少 R4 CLEAN 迁移 schema".into()))?;
    let schema: String = row.try_get("", "name")?;
    let path: String = row.try_get("", "path")?;
    // 只在迁移时绑定既有 K1 schema；例程不会使用会话的对象搜索路径。
    if schema.is_empty()
        || schema.starts_with("pg_")
        || !schema
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    {
        return Err(DbErr::Custom("R4 CLEAN 迁移 schema 名不受支持".into()));
    }
    txn.execute_unprepared("SET LOCAL search_path = pg_catalog, pg_temp")
        .await?;
    txn.execute_unprepared(&sql.replace("@schema@", &format!("\"{schema}\"")))
        .await?;
    txn.query_one_raw(sea_orm_migration::sea_orm::Statement::from_sql_and_values(
        DbBackend::Postgres,
        "SELECT pg_catalog.set_config('search_path', $1, true)",
        [path.into()],
    ))
    .await?;
    txn.commit().await
}

const UP: &str = r#"
ALTER TABLE @schema@.miniapp_customer_service_inboxes
    ADD COLUMN trusted_clean_lock boolean GENERATED ALWAYS AS (false) STORED;

-- 固定例程只承载 k1_clean / k1_expired_inbox；调用者不能用参数扩大动作或资源范围。
CREATE TABLE @schema@.trusted_clean_authority (
    app_id uuid PRIMARY KEY REFERENCES @schema@.miniapp_applications(id),
    generation bigint NOT NULL CHECK (generation > 0),
    revoked boolean NOT NULL DEFAULT true
);
CREATE TABLE @schema@.trusted_clean_logins (
    login_oid oid PRIMARY KEY,
    login_name name NOT NULL UNIQUE,
    capability text NOT NULL CHECK (capability IN ('run', 'revoke', 'observe')),
    app_id uuid NOT NULL REFERENCES @schema@.trusted_clean_authority(app_id),
    principal text COLLATE "C" NOT NULL CHECK (octet_length(principal) BETWEEN 1 AND 128),
    issuer text COLLATE "C" NOT NULL CHECK (octet_length(issuer) BETWEEN 1 AND 128),
    audience text COLLATE "C" NOT NULL CHECK (octet_length(audience) BETWEEN 1 AND 128)
);
CREATE TABLE @schema@.trusted_clean_issues (
    digest bytea PRIMARY KEY CHECK (octet_length(digest) = 32),
    app_id uuid NOT NULL REFERENCES @schema@.trusted_clean_authority(app_id),
    principal text COLLATE "C" NOT NULL CHECK (octet_length(principal) BETWEEN 1 AND 128),
    issuer text COLLATE "C" NOT NULL CHECK (octet_length(issuer) BETWEEN 1 AND 128),
    audience text COLLATE "C" NOT NULL CHECK (octet_length(audience) BETWEEN 1 AND 128),
    generation bigint NOT NULL CHECK (generation > 0),
    deadline timestamptz NOT NULL,
    issued_at timestamptz NOT NULL DEFAULT pg_catalog.statement_timestamp(),
    CHECK (pg_catalog.isfinite(issued_at) AND pg_catalog.isfinite(deadline)
        AND deadline >= issued_at AND deadline <= issued_at + interval '120 seconds')
);
CREATE INDEX trusted_clean_logins_app_idx ON @schema@.trusted_clean_logins (app_id);
CREATE INDEX trusted_clean_issues_app_idx ON @schema@.trusted_clean_issues (app_id);
CREATE TABLE @schema@.trusted_clean_claims (
    digest bytea PRIMARY KEY REFERENCES @schema@.trusted_clean_issues(digest),
    login_oid oid NOT NULL,
    login_name name NOT NULL,
    claim_xid xid8 NOT NULL,
    claimed_at timestamptz NOT NULL
);
CREATE TABLE @schema@.trusted_clean_effects (
    digest bytea PRIMARY KEY REFERENCES @schema@.trusted_clean_claims(digest),
    effect_xid xid8 NOT NULL,
    removed integer NOT NULL CHECK (removed BETWEEN 0 AND 100),
    UNIQUE (digest, effect_xid)
);
CREATE TABLE @schema@.trusted_clean_prepared (
    digest bytea PRIMARY KEY,
    effect_xid xid8 NOT NULL,
    ids bigint[] NOT NULL CHECK (cardinality(ids) <= 100),
    -- 提前检查可以拒绝准备，但只在同一事务完成删除时才允许提交。
    FOREIGN KEY (digest, effect_xid) REFERENCES @schema@.trusted_clean_effects(digest, effect_xid)
        DEFERRABLE INITIALLY DEFERRED
);

CREATE FUNCTION @schema@.trusted_clean_login(needed text)
RETURNS @schema@.trusted_clean_logins LANGUAGE sql STABLE
SET search_path = pg_catalog, pg_temp
BEGIN ATOMIC
    SELECT m.* FROM @schema@.trusted_clean_logins m
      JOIN pg_catalog.pg_roles r ON r.oid = m.login_oid AND r.rolname = m.login_name
     WHERE r.rolname = session_user AND r.rolcanlogin AND m.capability = needed;
END;

CREATE FUNCTION @schema@.trusted_clean_lock_ticket(proof bytea)
RETURNS @schema@.trusted_clean_issues LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp AS $body$
DECLARE
    m @schema@.trusted_clean_logins;
    ticket @schema@.trusted_clean_issues;
    auth @schema@.trusted_clean_authority;
BEGIN
    IF pg_catalog.octet_length(proof) IS DISTINCT FROM 32 THEN RETURN NULL; END IF;
    m := @schema@.trusted_clean_login('run');
    IF m.login_oid IS NULL THEN RETURN NULL; END IF;
    SELECT a.* INTO auth FROM @schema@.trusted_clean_authority a
      WHERE a.app_id = m.app_id FOR NO KEY UPDATE;
    IF NOT FOUND OR auth.revoked THEN RETURN NULL; END IF;
    m := @schema@.trusted_clean_login('run');
    SELECT i.* INTO ticket FROM @schema@.trusted_clean_issues i
      WHERE i.issued_at <= pg_catalog.clock_timestamp() AND i.digest = pg_catalog.sha256(proof) AND i.app_id = auth.app_id
        AND i.app_id = m.app_id AND i.principal = m.principal AND i.issuer = m.issuer
        AND i.audience = m.audience AND i.generation = auth.generation
        AND pg_catalog.clock_timestamp() < i.deadline;
    RETURN ticket;
END;
$body$;

CREATE FUNCTION @schema@.revoke_trusted_clean(advance boolean)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $body$
DECLARE
    m @schema@.trusted_clean_logins;
    auth @schema@.trusted_clean_authority;
BEGIN
    IF advance IS NULL THEN RETURN false; END IF;
    m := @schema@.trusted_clean_login('revoke');
    SELECT a.* INTO auth FROM @schema@.trusted_clean_authority a
      WHERE a.app_id = m.app_id FOR NO KEY UPDATE;
    IF NOT FOUND THEN RETURN false; END IF;
    m := @schema@.trusted_clean_login('revoke');
    IF m.app_id IS DISTINCT FROM auth.app_id THEN RETURN false; END IF;
    UPDATE @schema@.trusted_clean_authority
       SET generation = CASE WHEN advance THEN auth.generation + 1 ELSE auth.generation END,
           revoked = NOT advance
     WHERE app_id = auth.app_id;
    RETURN FOUND;
END;
$body$;

CREATE FUNCTION @schema@.observe_trusted_clean(ticket_digest bytea)
RETURNS TABLE (generation bigint, revoked boolean, claimed boolean, removed integer)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp
BEGIN ATOMIC
    SELECT a.generation, a.revoked, c.digest IS NOT NULL, e.removed
      FROM @schema@.trusted_clean_login('observe') m
      JOIN @schema@.trusted_clean_authority a ON a.app_id = m.app_id
      LEFT JOIN @schema@.trusted_clean_issues i ON i.app_id = m.app_id
        AND i.principal = m.principal AND i.issuer = m.issuer AND i.audience = m.audience
        AND i.digest = ticket_digest
      LEFT JOIN @schema@.trusted_clean_claims c ON c.digest = i.digest
      LEFT JOIN @schema@.trusted_clean_effects e ON e.digest = c.digest;
END;

CREATE FUNCTION @schema@.claim_trusted_clean(proof bytea, expected_app uuid, expected_principal text,
    expected_issuer text, expected_audience text, expected_generation bigint)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $body$
DECLARE
    ticket @schema@.trusted_clean_issues;
    at_time timestamptz;
BEGIN
    ticket := @schema@.trusted_clean_lock_ticket(proof);
    IF ticket.digest IS NULL OR expected_app IS DISTINCT FROM ticket.app_id
       OR expected_principal COLLATE pg_catalog."C" IS DISTINCT FROM ticket.principal
       OR expected_issuer COLLATE pg_catalog."C" IS DISTINCT FROM ticket.issuer
       OR expected_audience COLLATE pg_catalog."C" IS DISTINCT FROM ticket.audience
       OR expected_generation IS DISTINCT FROM ticket.generation THEN RETURN false; END IF;
    at_time := pg_catalog.clock_timestamp();
    IF at_time >= ticket.deadline THEN RETURN false; END IF;
    INSERT INTO @schema@.trusted_clean_claims (digest, login_oid, login_name, claim_xid, claimed_at)
    SELECT ticket.digest, m.login_oid, m.login_name, pg_catalog.pg_current_xact_id(), at_time
      FROM @schema@.trusted_clean_login('run') m
     WHERE (m.app_id, m.principal, m.issuer, m.audience) =
           (ticket.app_id, ticket.principal, ticket.issuer, ticket.audience)
    ON CONFLICT (digest) DO NOTHING;
    RETURN FOUND;
END;
$body$;

CREATE FUNCTION @schema@.prepare_trusted_clean(proof bytea)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $body$
DECLARE
    ticket @schema@.trusted_clean_issues;
    prepared_ids bigint[];
    expired_at bigint;
    visible_wal pg_lsn;
    prior_xid xid8;
BEGIN
    IF pg_catalog.octet_length(proof) IS DISTINCT FROM 32 THEN RETURN false; END IF;
    SELECT c.claim_xid INTO prior_xid FROM @schema@.trusted_clean_claims c
      JOIN @schema@.trusted_clean_login('run') m USING (login_oid, login_name)
     WHERE c.digest = pg_catalog.sha256(proof) AND c.claim_xid <> pg_catalog.pg_current_xact_id();
    IF NOT FOUND THEN RETURN false; END IF;
    -- 这里只做无行锁的持久性预检。MVCC 可见不等于 WAL 已刷盘；授权锁本身可能写 WAL，所以先取样。
    -- 等到授权锁后必须重新读取同一认领；并发 WAL 导致无法确认时拒绝，不降级到仅凭可见性判断。
    visible_wal := pg_catalog.pg_current_wal_insert_lsn();
    IF visible_wal > pg_catalog.pg_current_wal_flush_lsn() THEN RETURN false; END IF;
    ticket := @schema@.trusted_clean_lock_ticket(proof);
    IF ticket.digest IS NULL OR NOT EXISTS (
        SELECT FROM @schema@.trusted_clean_claims c
          JOIN @schema@.trusted_clean_login('run') m USING (login_oid, login_name)
         WHERE c.digest = ticket.digest AND c.claim_xid = prior_xid
           AND (m.app_id, m.principal, m.issuer, m.audience) =
               (ticket.app_id, ticket.principal, ticket.issuer, ticket.audience)
    ) OR EXISTS (SELECT FROM @schema@.trusted_clean_effects e WHERE e.digest = ticket.digest)
      OR EXISTS (SELECT FROM @schema@.trusted_clean_prepared p WHERE p.digest = ticket.digest)
    THEN RETURN false; END IF;
    expired_at := pg_catalog.floor(EXTRACT(EPOCH FROM pg_catalog.clock_timestamp()))::bigint;
    SELECT ARRAY(
        SELECT i.id FROM @schema@.miniapp_customer_service_inboxes i
         WHERE i.app_id = ticket.app_id
           AND i.expires_seconds <= expired_at
         ORDER BY i.expires_seconds, i.id LIMIT 100 FOR UPDATE SKIP LOCKED
    ) INTO prepared_ids;
    IF pg_catalog.clock_timestamp() >= ticket.deadline THEN RETURN false; END IF;
    INSERT INTO @schema@.trusted_clean_prepared (digest, effect_xid, ids)
    VALUES (ticket.digest, pg_catalog.pg_current_xact_id(), prepared_ids);
    RETURN true;
END;
$body$;

CREATE FUNCTION @schema@.finish_trusted_clean(proof bytea)
RETURNS integer LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $body$
DECLARE
    ticket @schema@.trusted_clean_issues;
    prepared_ids bigint[];
    removed_count integer;
BEGIN
    ticket := @schema@.trusted_clean_lock_ticket(proof);
    IF ticket.digest IS NULL THEN RETURN NULL; END IF;
    SELECT p.ids INTO prepared_ids FROM @schema@.trusted_clean_prepared p
     WHERE p.digest = ticket.digest AND p.effect_xid = pg_catalog.pg_current_xact_id();
    IF NOT FOUND OR NOT EXISTS (
        SELECT FROM @schema@.trusted_clean_claims c
          JOIN @schema@.trusted_clean_login('run') m USING (login_oid, login_name)
         WHERE c.digest = ticket.digest AND c.claim_xid <> pg_catalog.pg_current_xact_id()
           AND (m.app_id, m.principal, m.issuer, m.audience) =
               (ticket.app_id, ticket.principal, ticket.issuer, ticket.audience)
    ) THEN RETURN NULL; END IF;
    DELETE FROM @schema@.miniapp_customer_service_inboxes i
     WHERE i.app_id = ticket.app_id AND i.id = ANY (prepared_ids)
       AND i.expires_seconds <= EXTRACT(EPOCH FROM pg_catalog.clock_timestamp())
       AND pg_catalog.clock_timestamp() < ticket.deadline;
    GET DIAGNOSTICS removed_count = ROW_COUNT;
    INSERT INTO @schema@.trusted_clean_effects (digest, effect_xid, removed)
    VALUES (ticket.digest, pg_catalog.pg_current_xact_id(), removed_count);
    DELETE FROM @schema@.trusted_clean_prepared WHERE digest = ticket.digest;
    IF pg_catalog.clock_timestamp() >= ticket.deadline THEN
        RAISE EXCEPTION 'R4 CLEAN 授权已到期' USING ERRCODE = 'P0001';
    END IF;
    RETURN removed_count;
END;
$body$;

CREATE FUNCTION @schema@.confirm_trusted_clean(proof bytea)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $body$
DECLARE
    ticket @schema@.trusted_clean_issues;
BEGIN
    ticket := @schema@.trusted_clean_lock_ticket(proof);
    RETURN ticket.digest IS NOT NULL AND EXISTS (
        SELECT FROM @schema@.trusted_clean_effects e
          JOIN @schema@.trusted_clean_claims c USING (digest)
          JOIN @schema@.trusted_clean_login('run') m USING (login_oid, login_name)
         WHERE e.digest = ticket.digest AND e.effect_xid = pg_catalog.pg_current_xact_id()
           AND c.claim_xid <> e.effect_xid
           AND (m.app_id, m.principal, m.issuer, m.audience) =
               (ticket.app_id, ticket.principal, ticket.issuer, ticket.audience)
           AND pg_catalog.clock_timestamp() < ticket.deadline
    );
END;
$body$;

REVOKE ALL ON @schema@.trusted_clean_authority, @schema@.trusted_clean_logins,
    @schema@.trusted_clean_issues, @schema@.trusted_clean_claims,
    @schema@.trusted_clean_effects, @schema@.trusted_clean_prepared FROM PUBLIC;
REVOKE ALL ON FUNCTION @schema@.trusted_clean_login(text), @schema@.trusted_clean_lock_ticket(bytea),
    @schema@.revoke_trusted_clean(boolean),
    @schema@.observe_trusted_clean(bytea), @schema@.claim_trusted_clean(bytea, uuid, text, text, text, bigint),
    @schema@.prepare_trusted_clean(bytea), @schema@.finish_trusted_clean(bytea),
    @schema@.confirm_trusted_clean(bytea) FROM PUBLIC;

DO $body$ BEGIN
    IF EXISTS (
        SELECT FROM pg_catalog.pg_proc p, LATERAL pg_catalog.aclexplode(p.proacl) a
         WHERE p.oid IN (
            '@schema@.trusted_clean_login(text)'::regprocedure,
            '@schema@.trusted_clean_lock_ticket(bytea)'::regprocedure,
            '@schema@.revoke_trusted_clean(boolean)'::regprocedure,
            '@schema@.observe_trusted_clean(bytea)'::regprocedure,
            '@schema@.claim_trusted_clean(bytea,uuid,text,text,text,bigint)'::regprocedure,
            '@schema@.prepare_trusted_clean(bytea)'::regprocedure,
            '@schema@.finish_trusted_clean(bytea)'::regprocedure,
            '@schema@.confirm_trusted_clean(bytea)'::regprocedure)
           AND a.grantee <> p.proowner
    ) OR EXISTS (
        SELECT FROM pg_catalog.pg_class c, LATERAL pg_catalog.aclexplode(c.relacl) a
         WHERE c.oid IN (
            '@schema@.trusted_clean_authority'::regclass, '@schema@.trusted_clean_logins'::regclass,
            '@schema@.trusted_clean_issues'::regclass, '@schema@.trusted_clean_claims'::regclass,
            '@schema@.trusted_clean_effects'::regclass, '@schema@.trusted_clean_prepared'::regclass)
           AND a.grantee <> c.relowner
    ) THEN
        RAISE EXCEPTION 'R4 CLEAN 默认 ACL 向非所有者放权';
    END IF;
END $body$;
"#;

const DOWN: &str = r"
LOCK TABLE @schema@.trusted_clean_authority, @schema@.trusted_clean_logins,
    @schema@.trusted_clean_issues, @schema@.trusted_clean_claims,
    @schema@.trusted_clean_effects, @schema@.trusted_clean_prepared IN ACCESS EXCLUSIVE MODE NOWAIT;
DO $body$ BEGIN
    IF EXISTS (SELECT FROM @schema@.trusted_clean_authority) THEN
        RAISE EXCEPTION 'R4 CLEAN 账本非空，不允许下迁移';
    END IF;
END $body$;
DROP FUNCTION @schema@.confirm_trusted_clean(bytea), @schema@.finish_trusted_clean(bytea),
    @schema@.prepare_trusted_clean(bytea), @schema@.claim_trusted_clean(bytea, uuid, text, text, text, bigint),
    @schema@.observe_trusted_clean(bytea), @schema@.revoke_trusted_clean(boolean),
    @schema@.trusted_clean_lock_ticket(bytea),
    @schema@.trusted_clean_login(text);
DROP TABLE @schema@.trusted_clean_prepared, @schema@.trusted_clean_effects,
    @schema@.trusted_clean_claims, @schema@.trusted_clean_issues,
    @schema@.trusted_clean_logins, @schema@.trusted_clean_authority;
ALTER TABLE @schema@.miniapp_customer_service_inboxes DROP COLUMN trusted_clean_lock;
";
