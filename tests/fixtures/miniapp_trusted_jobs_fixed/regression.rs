use std::{cell::Cell, env, net::Ipv4Addr, time::Duration};

use loco_rs::{Error, Result};
use migration::{MigrationTrait, Migrator, MigratorTrait};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DbBackend, DbErr, SqlxPostgresConnector, Statement,
    TransactionTrait,
    prelude::Uuid,
    sqlx::{
        ConnectOptions,
        postgres::{PgConnectOptions, PgPoolOptions},
    },
};
use sha2::{Digest, Sha256};

use super::protocol::{redeem, redeem_with_commit};
use crate::{
    models::{
        miniapp_customer_service_inboxes::trusted_clean as inbox,
        miniapp_trusted_jobs::{self as ledger, Binding, Denied},
    },
    phone_db_fixture::Scope,
};

const A: &str = "00000000-0000-4000-8000-000000000001";
const B: &str = "00000000-0000-4000-8000-000000000002";
const APPS: &str = "INSERT INTO miniapp_applications VALUES
    ('00000000-0000-4000-8000-000000000001','r4-a','synthetic-a'),
    ('00000000-0000-4000-8000-000000000002','r4-b','synthetic-b')";
const MIGRATION: &str = "m20261130_120425_miniapp_trusted_job_clean";
const OWNER: &str = "r4_clean_owner";
const RUN_FUNCTIONS: &[&str] = &[
    "claim_trusted_clean(bytea,uuid,text,text,text,bigint)",
    "prepare_trusted_clean(bytea)",
    "finish_trusted_clean(bytea)",
    "confirm_trusted_clean(bytea)",
];
const REVOKE_FUNCTIONS: &[&str] = &["revoke_trusted_clean(boolean)"];
const OBSERVE_FUNCTIONS: &[&str] = &["observe_trusted_clean(bytea)"];
const ROLES: &[(&str, &[&str])] = &[
    ("run", RUN_FUNCTIONS),
    ("runner_b", RUN_FUNCTIONS),
    ("peer", RUN_FUNCTIONS),
    ("revoke", REVOKE_FUNCTIONS),
    ("observe", OBSERVE_FUNCTIONS),
    ("ordinary", &[]),
];
const HELPERS: &[&str] = &[
    "trusted_clean_login(text)",
    "trusted_clean_lock_ticket(bytea)",
];
const LEDGER: &[&str] = &[
    "trusted_clean_authority",
    "trusted_clean_logins",
    "trusted_clean_issues",
    "trusted_clean_claims",
    "trusted_clean_effects",
    "trusted_clean_prepared",
];

struct ThroughClean;
#[async_trait::async_trait]
impl MigratorTrait for ThroughClean {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut through = Migrator::migrations();
        let index = through
            .iter()
            .position(|m| m.name() == MIGRATION)
            .expect("缺少清理迁移");
        through.truncate(index + 1);
        through
    }
}

struct BeforeClean;
#[async_trait::async_trait]
impl MigratorTrait for BeforeClean {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut prior = ThroughClean::migrations();
        prior.pop();
        prior
    }
}

async fn exec(db: &impl ConnectionTrait, sql: &str, label: &str) {
    assert!(db.execute_unprepared(sql).await.is_ok(), "{label}");
}

async fn scalar<T: sea_orm::TryGetable>(db: &impl ConnectionTrait, sql: &str) -> T {
    db.query_one_raw(Statement::from_string(DbBackend::Postgres, sql))
        .await
        .ok()
        .flatten()
        .and_then(|r| r.try_get_by_index(0).ok())
        .expect("固定标量查询失败")
}

async fn ticket<T: sea_orm::TryGetable>(
    db: &impl ConnectionTrait,
    sql: &'static str,
    proof: Vec<u8>,
) -> T {
    db.query_one_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        [proof.into()],
    ))
    .await
    .ok()
    .flatten()
    .and_then(|r| r.try_get_by_index(0).ok())
    .expect("固定票据查询失败")
}

fn sql_state(err: &DbErr) -> Option<String> {
    if let DbErr::Exec(sea_orm::RuntimeErr::SqlxError(inner))
    | DbErr::Query(sea_orm::RuntimeErr::SqlxError(inner)) = err
    {
        inner
            .as_database_error()?
            .code()
            .map(|code| code.into_owned())
    } else {
        None
    }
}

async fn denied(db: &impl ConnectionTrait, sql: &str) {
    let result = db.execute_unprepared(sql).await;
    assert_eq!(
        result.err().as_ref().and_then(sql_state).as_deref(),
        Some("42501")
    );
}

async fn seed(db: &impl ConnectionTrait, app: &str, first: i32, last: i32, expiry: i64) {
    exec(
        db,
        &format!(
            "INSERT INTO miniapp_customer_service_inboxes
        (app_id, message_id, created_seconds, received_seconds, expires_seconds, sender, content)
        SELECT '{app}', n::text, 1, 1, {expiry}, 'synthetic', 'synthetic'
          FROM generate_series({first}, {last}) n"
        ),
        "种入合成收件",
    )
    .await;
}

fn app_a() -> Binding<'static> {
    Binding {
        app: Uuid::parse_str(A).unwrap(),
        principal: "synthetic",
        issuer: "issuer",
        audience: "audience",
        generation: 1,
    }
}

fn digest(proof: [u8; 32]) -> Vec<u8> {
    Sha256::digest(proof).to_vec()
}

async fn seed_ticket(admin: &DatabaseConnection, proof: [u8; 32]) {
    seed_ticket_for(admin, proof, 120).await;
}

async fn seed_ticket_for(admin: &DatabaseConnection, proof: [u8; 32], seconds: i32) {
    let txn = admin.begin().await.unwrap();
    let generation = scalar::<i64>(&txn, &format!("SELECT generation FROM trusted_clean_authority WHERE app_id = '{A}' AND NOT revoked FOR NO KEY UPDATE")).await;
    txn.execute_raw(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "INSERT INTO trusted_clean_issues
           (digest, app_id, principal, issuer, audience, generation, deadline)
           VALUES ($1, $2, 'synthetic', 'issuer', 'audience', $3, statement_timestamp() + make_interval(secs => $4::int))",
        [digest(proof).into(), Uuid::parse_str(A).unwrap().into(), generation.into(), seconds.into()],
    )).await.unwrap_or_else(|_| panic!("预置合成授权失败"));
    txn.commit()
        .await
        .unwrap_or_else(|_| panic!("提交合成授权失败"));
}

async fn connect(scope: &Scope, role: &str) -> DatabaseConnection {
    let url = env::var("TEST_DATABASE_URL")
        .ok()
        .and_then(|v| reqwest::Url::parse(&v).ok())
        .expect("缺专库 URL");
    assert_eq!(url.host_str(), Some("127.0.0.1"));
    let port = url.port().expect("缺端口");
    let admin = role == "admin";
    let login = if admin {
        "r4_fixture_admin".to_owned()
    } else {
        format!("r4_clean_{role}")
    };
    let options = PgConnectOptions::new_without_pgpass()
        .host(&Ipv4Addr::LOCALHOST.to_string())
        .port(port)
        .username(&login)
        .database("miniapp_hub_test")
        .disable_statement_logging()
        .options([("search_path", "pg_catalog"), ("lock_timeout", "5000")]);
    let options = if admin {
        let socket = env::var("R4_LOCAL_ADMIN_SOCKET").expect("缺本轮私有管理员 socket");
        assert!(socket.starts_with("/private/tmp/hub-r4-fixed-") && socket.ends_with("/socket"));
        options.socket(socket)
    } else {
        options.password(
            &env::var(format!("R4_LOCAL_{}", role.to_ascii_uppercase())).expect("缺独立角色凭据"),
        )
    };
    let db = SqlxPostgresConnector::from_sqlx_postgres_pool(
        PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(3))
            .connect_with(options)
            .await
            .unwrap_or_else(|_| panic!("独立连接失败")),
    );
    let addr = if admin {
        "inet_server_addr() IS NULL"
    } else {
        "inet_server_addr() = '127.0.0.1'::inet AND inet_server_port() = current_setting('port')::int"
    };
    let attrs = if admin {
        "true"
    } else {
        "EXISTS (SELECT FROM pg_roles r WHERE r.rolname = current_user
        AND r.rolcanlogin AND NOT (r.rolinherit OR r.rolsuper OR r.rolcreatedb OR r.rolcreaterole OR r.rolreplication OR r.rolbypassrls)
        AND NOT EXISTS (SELECT FROM pg_auth_members WHERE member=r.oid) AND NOT pg_has_role('r4_clean_owner','MEMBER')
        AND has_database_privilege(current_database(),'CONNECT') AND NOT has_database_privilege(current_database(),'CREATE,TEMP')
        AND NOT EXISTS (SELECT FROM pg_namespace WHERE has_schema_privilege(oid,'CREATE')))"
    };
    assert!(scalar::<bool>(&db, &format!("SELECT current_database() = 'miniapp_hub_test' AND session_user = '{login}'
       AND current_user = session_user AND current_setting('server_version_num') = '170012' AND current_setting('port')::int = {port}
       AND NOT pg_is_in_recovery() AND {addr} AND {attrs}")).await);
    exec(
        &db,
        &format!("SET search_path = pg_catalog, {}", scope.schema()),
        "固定测试连接路径",
    )
    .await;
    db
}

async fn assemble(scope: &Scope, admin: &DatabaseConnection) {
    let txn = admin
        .begin()
        .await
        .unwrap_or_else(|_| panic!("发布事务失败"));
    let s = scope.schema();
    exec(
        &txn,
        &format!(
            "GRANT USAGE ON SCHEMA {s} TO {OWNER};
      GRANT SELECT(app_id,id,expires_seconds), UPDATE(trusted_clean_lock), DELETE
      ON {s}.miniapp_customer_service_inboxes TO {OWNER};"
        ),
        "例程所有者的窄 K1 ACL",
    )
    .await;
    for table in LEDGER {
        exec(
            &txn,
            &format!("ALTER TABLE {s}.{table} OWNER TO {OWNER}"),
            "转移专属表所有权",
        )
        .await;
    }
    for function in RUN_FUNCTIONS
        .iter()
        .chain(REVOKE_FUNCTIONS)
        .chain(OBSERVE_FUNCTIONS)
        .chain(HELPERS)
    {
        exec(
            &txn,
            &format!("ALTER FUNCTION {s}.{function} OWNER TO {OWNER}"),
            "转移专属例程所有权",
        )
        .await;
    }
    exec(
        &txn,
        &format!(
            "INSERT INTO {s}.trusted_clean_authority(app_id,generation,revoked) VALUES ('{A}',1,false),('{B}',1,false);"
        ),
        "预置合成授权范围",
    )
    .await;
    for (role, signatures) in ROLES {
        let login = format!("r4_clean_{role}");
        exec(
            &txn,
            &format!("GRANT USAGE ON SCHEMA {s} TO {login}"),
            "授予 schema USAGE",
        )
        .await;
        for signature in *signatures {
            exec(
                &txn,
                &format!("GRANT EXECUTE ON FUNCTION {s}.{signature} TO {login}"),
                "授予固定签名",
            )
            .await;
        }
        if *role == "ordinary" {
            continue;
        }
        let capability = if matches!(*role, "peer" | "runner_b") {
            "run"
        } else {
            role
        };
        let app = if *role == "peer" { B } else { A };
        exec(
            &txn,
            &format!(
                "INSERT INTO {s}.trusted_clean_logins
           SELECT oid, rolname, '{capability}', '{app}', 'synthetic', 'issuer', 'audience'
             FROM pg_roles WHERE rolname = '{login}'"
            ),
            "批准真实登录范围",
        )
        .await;
    }
    assert!(txn.commit().await.is_ok());
}

#[tokio::test]
#[ignore = "需要由本轮隔离脚本核验并装配独立登录和私有管理员通道"]
async fn formal_clean_authority() -> Result<()> {
    let socket = env::var("R4_LOCAL_ADMIN_SOCKET").expect("缺本轮私有管理员 socket");
    assert!(socket.starts_with("/private/tmp/hub-r4-fixed-") && socket.ends_with("/socket"));
    Scope::run_with::<ThroughClean, _>(async |scope| {
        let db = scope.reconnect().await?;
        ThroughClean::down(&db, Some(1))
            .await
            .map_err(|_| Error::string("空 schema 下迁移失败"))?;
        ThroughClean::up(&db, Some(1))
            .await
            .map_err(|_| Error::string("空 schema 再上迁移失败"))?;
        Ok(())
    })
    .await?;
    Scope::run_with::<BeforeClean, _>(async |scope| {
        exec(scope.db(), APPS, "建立两个合成应用").await;
        seed(scope.db(), A, 1, 205, 2).await;
        seed(scope.db(), A, 206, 206, 253402300799).await;
        seed(scope.db(), B, 1, 1, 2).await;
        let db = scope.reconnect().await?;
        for up in [true, false, true] {
            let result = if up {
                ThroughClean::up(&db, Some(1)).await
            } else {
                ThroughClean::down(&db, Some(1)).await
            };
            assert!(
                result.is_ok(),
                "已有合成收件的迁移失败：{}",
                result
                    .err()
                    .as_ref()
                    .and_then(sql_state)
                    .unwrap_or_default()
            );
            assert_eq!(
                scalar::<i64>(&db, "SELECT count(*) FROM miniapp_customer_service_inboxes").await,
                207
            );
        }
        let admin = connect(scope, "admin").await;
        let ordinary = connect(scope, "ordinary").await;
        let s = scope.schema();
        exec(
            &admin,
            &format!("GRANT USAGE ON SCHEMA {s} TO r4_clean_ordinary"),
            "仅用于核验默认 EXECUTE",
        )
        .await;
        denied(&ordinary, "SELECT prepare_trusted_clean(NULL::bytea)").await;
        assert!(
            scalar::<bool>(
                &admin,
                &format!(
                    "SELECT count(*)=8 AND bool_and(NOT EXISTS
             (SELECT FROM aclexplode(p.proacl) a WHERE a.grantee=0)) FROM pg_proc p
             JOIN pg_namespace n ON n.oid=p.pronamespace WHERE n.nspname='{s}'
             AND p.proname LIKE '%trusted_clean%'"
                )
            )
            .await
        );
        assemble(scope, &admin).await;
        verify_cases(scope, &admin, &db).await;
        exec(
            &admin,
            &format!("SET search_path = {s}, pg_catalog"),
            "固定下迁移 schema",
        )
        .await;
        let down = ThroughClean::down(&admin, Some(1)).await;
        assert_eq!(
            down.err().as_ref().and_then(sql_state).as_deref(),
            Some("P0001")
        );
        Ok(())
    })
    .await
}

async fn wait_for_edge(admin: &DatabaseConnection, edge: &str) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while !scalar::<bool>(admin, edge).await {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("未观测到等待授权行的实际边");
}

async fn verify_claims(
    scope: &Scope,
    admin: &DatabaseConnection,
    run: &DatabaseConnection,
    observe: &DatabaseConnection,
) {
    const CLAIMED: &str = "SELECT claimed FROM observe_trusted_clean($1)";
    const REMOVED: &str = "SELECT removed FROM observe_trusted_clean($1)";
    for (proof, outcome) in [
        ([31; 32], Denied::RolledBack),
        ([32; 32], Denied::CommitUnknown),
    ] {
        seed_ticket(admin, proof).await;
        let result = if outcome == Denied::RolledBack {
            redeem_with_commit(run, proof, app_a(), async |txn| {
                txn.rollback().await.map_err(|_| Denied::CommitUnknown)?;
                Err(Denied::RolledBack)
            })
            .await
        } else {
            redeem_with_commit(run, proof, app_a(), async |txn| {
                ledger::commit(txn).await?;
                Err(Denied::CommitUnknown)
            })
            .await
        };
        assert!(matches!(result, Err(err) if err == outcome));
        assert_eq!(
            ticket::<bool>(observe, CLAIMED, digest(proof)).await,
            outcome == Denied::CommitUnknown
        );
        assert_eq!(
            ticket::<Option<i32>>(observe, REMOVED, digest(proof)).await,
            None
        );
        if outcome == Denied::CommitUnknown {
            let fresh = connect(scope, "run").await;
            assert!(matches!(
                redeem(&fresh, proof, app_a()).await,
                Err(Denied::Rejected)
            ));
        }
    }

    let proof = [33; 32];
    seed_ticket(admin, proof).await;
    let contender = connect(scope, "runner_b").await;
    let first = ledger::begin(run).await.unwrap();
    let first_pid = scalar::<i32>(&first, "SELECT pg_backend_pid()").await;
    let second_pid = scalar::<i32>(&contender, "SELECT pg_backend_pid()").await;
    ledger::claim(&first, &proof, app_a()).await.unwrap();
    let edge = format!("SELECT {first_pid} = ANY (pg_blocking_pids({second_pid}))");
    let (loser, ()) = tokio::join!(redeem(&contender, proof, app_a()), async {
        wait_for_edge(admin, &edge).await;
        assert!(!ticket::<bool>(observe, CLAIMED, digest(proof)).await);
        ledger::commit(first).await.unwrap();
    });
    assert!(matches!(loser, Err(Denied::Rejected)));
    assert!(ticket::<bool>(observe, CLAIMED, digest(proof)).await);
    assert_eq!(
        ticket::<Option<i32>>(observe, REMOVED, digest(proof)).await,
        None
    );
}

async fn verify_cases(scope: &Scope, admin: &DatabaseConnection, db: &DatabaseConnection) {
    let run = connect(scope, "run").await;
    let peer = connect(scope, "peer").await;
    let revoke = connect(scope, "revoke").await;
    let observe = connect(scope, "observe").await;
    for sql in [
        "SELECT sender, content FROM miniapp_customer_service_inboxes",
        "DELETE FROM miniapp_customer_service_inboxes",
        "TRUNCATE miniapp_customer_service_inboxes",
        "UPDATE miniapp_customer_service_inboxes SET id=DEFAULT",
        "INSERT INTO trusted_clean_claims DEFAULT VALUES",
        "UPDATE trusted_clean_authority SET revoked=false",
        "INSERT INTO trusted_clean_issues DEFAULT VALUES",
        "SELECT trusted_clean_login('run')",
        "CREATE TABLE disallowed(i int)",
        "SET ROLE r4_clean_owner",
    ] {
        denied(&run, sql).await;
    }
    denied(&revoke, "INSERT INTO trusted_clean_issues DEFAULT VALUES").await;
    denied(&revoke, "UPDATE trusted_clean_issues SET deadline=now()").await;
    denied(
        &observe,
        "SELECT digest FROM trusted_clean_claims FOR UPDATE",
    )
    .await;
    denied(
        &observe,
        "SELECT content FROM miniapp_customer_service_inboxes",
    )
    .await;
    assert!(scalar::<bool>(admin, &format!("SELECT NOT has_column_privilege('{OWNER}', '{}.miniapp_customer_service_inboxes','id','UPDATE') AND NOT has_column_privilege('{OWNER}', '{}.miniapp_customer_service_inboxes','content','SELECT')", scope.schema(), scope.schema())).await);

    for missing in [
        "SELECT claim_trusted_clean(NULL::bytea, NULL::uuid, NULL::text, NULL::text, NULL::text, NULL::bigint, 'k1_read'::text)",
        "SELECT prepare_trusted_clean(NULL::bytea, 'another_inbox'::text)",
    ] {
        let err = run.execute_unprepared(missing).await.err();
        assert_eq!(err.as_ref().and_then(sql_state).as_deref(), Some("42883"));
    }

    let proof = [1; 32];
    let prepared = "SELECT prepare_trusted_clean($1)";
    let finished = "SELECT finish_trusted_clean($1)";
    let observed = "SELECT removed FROM observe_trusted_clean($1)";
    seed_ticket(admin, proof).await;
    assert!(!ticket::<bool>(&run, prepared, proof.to_vec()).await);
    assert!(matches!(
        redeem(&peer, proof, app_a()).await,
        Err(Denied::Rejected)
    ));
    for bad in [
        Binding {
            app: Uuid::parse_str(B).unwrap(),
            ..app_a()
        },
        Binding {
            principal: "other",
            ..app_a()
        },
        Binding {
            audience: "other",
            ..app_a()
        },
        Binding {
            issuer: "other",
            ..app_a()
        },
        Binding {
            generation: 2,
            ..app_a()
        },
    ] {
        assert!(matches!(
            redeem(&run, proof, bad).await,
            Err(Denied::Rejected)
        ));
    }
    let txn = ledger::begin(&run).await.unwrap();
    exec(&txn, "SAVEPOINT clean_claim", "认领保存点").await;
    ledger::claim(&txn, &proof, app_a()).await.unwrap();
    exec(&txn, "RELEASE SAVEPOINT clean_claim", "释放保存点").await;
    assert_eq!(inbox::prepare(&txn, &proof).await, Err(Denied::Rejected));
    txn.rollback().await.unwrap();
    assert!(
        !ticket::<bool>(
            &observe,
            "SELECT claimed FROM observe_trusted_clean($1)",
            digest(proof)
        )
        .await
    );
    let qual = redeem(&run, proof, app_a()).await.expect("确认认领");
    assert!(
        ticket::<bool>(
            &observe,
            "SELECT claimed FROM observe_trusted_clean($1)",
            digest(proof)
        )
        .await
    );
    assert!(!ticket::<bool>(&peer, prepared, proof.to_vec()).await);
    let runner_b = connect(scope, "runner_b").await;
    assert!(!ticket::<bool>(&runner_b, prepared, proof.to_vec()).await);

    verify_claims(scope, admin, &run, &observe).await;
    exec(admin, "CHECKPOINT", "同步合成认领 WAL").await;
    let txn = ledger::begin(&run).await.unwrap();
    inbox::prepare(&txn, &proof).await.unwrap();
    assert_eq!(ledger::commit(txn).await, Err(Denied::RolledBack));
    assert_eq!(
        ticket::<Option<i32>>(&run, finished, proof.to_vec()).await,
        None
    );
    exec(admin, "CHECKPOINT", "同步回滚准备后的合成 WAL").await;
    let txn = ledger::begin(&run).await.unwrap();
    exec(&txn, "SET CONSTRAINTS ALL IMMEDIATE", "约束立即检查").await;
    assert_eq!(inbox::prepare(&txn, &proof).await, Err(Denied::Storage));
    txn.rollback().await.unwrap();

    let locked = db.begin().await.unwrap();
    exec(&locked, &format!("SELECT id FROM miniapp_customer_service_inboxes WHERE app_id='{A}' AND message_id='1' FOR UPDATE"), "锁最老收件").await;
    // 域行锁也可能产生 WAL；先用显式同步的合成写入推进刷盘位置。
    exec(admin, "CHECKPOINT", "同步合成测试 WAL").await;
    assert_eq!(qual.clean(|| false).await, Ok(100));
    locked.rollback().await.unwrap();
    assert_eq!(
        ticket::<Option<i32>>(&observe, observed, digest(proof)).await,
        Some(100)
    );
    assert_eq!(scalar::<i64>(db, &format!("SELECT count(*) FROM miniapp_customer_service_inboxes WHERE app_id='{A}' AND message_id::int BETWEEN 2 AND 101")).await, 0);
    assert_eq!(
        scalar::<i64>(db, "SELECT count(*) FROM miniapp_customer_service_inboxes").await,
        107
    );
    assert!(!ticket::<bool>(&run, prepared, proof.to_vec()).await);
    assert!(matches!(
        redeem(&run, proof, app_a()).await,
        Err(Denied::Rejected)
    ));

    for (n, cancel_at) in [(2, 2), (3, 3)] {
        let proof = [n; 32];
        seed_ticket(admin, proof).await;
        let qual = redeem(&run, proof, app_a()).await.expect("确认取消用认领");
        exec(admin, "CHECKPOINT", "同步合成取消用认领 WAL").await;
        let polls = Cell::new(0);
        assert_eq!(
            qual.clean(|| {
                polls.set(polls.get() + 1);
                polls.get() == cancel_at
            })
            .await,
            Err(Denied::Rejected)
        );
        assert_eq!(polls.get(), cancel_at);
        assert_eq!(
            ticket::<Option<i32>>(&observe, observed, digest(proof)).await,
            None
        );
        assert!(matches!(
            redeem(&run, proof, app_a()).await,
            Err(Denied::Rejected)
        ));
    }
    assert_eq!(
        scalar::<i64>(db, "SELECT count(*) FROM miniapp_customer_service_inboxes").await,
        107
    );
    let proof = [5; 32];
    seed_ticket(admin, proof).await;
    let _qualification = redeem(&run, proof, app_a()).await.expect("确认竞态认领");
    let second = connect(scope, "run").await;
    exec(admin, "CHECKPOINT", "同步竞态用合成认领 WAL").await;
    let first = ledger::begin(&run).await.unwrap();
    inbox::prepare(&first, &proof).await.unwrap();
    let first_pid = scalar::<i32>(&first, "SELECT pg_backend_pid()").await;
    exec(admin, "CHECKPOINT", "同步双方竞争前的合成 WAL").await;
    let waiting = ledger::begin(&second).await.unwrap();
    let waiting_pid = scalar::<i32>(&waiting, "SELECT pg_backend_pid()").await;
    let edge = format!("SELECT {first_pid} = ANY (pg_blocking_pids({waiting_pid}))");
    let (result, ()) = tokio::join!(inbox::prepare(&waiting, &proof), async {
        wait_for_edge(admin, &edge).await;
        assert_eq!(
            ticket::<Option<i32>>(&observe, observed, digest(proof)).await,
            None
        );
        assert_eq!(inbox::finish(&first, &proof).await, Ok(100));
        inbox::confirm(&first, &proof).await.unwrap();
        ledger::commit(first).await.unwrap();
    });
    assert_eq!(result, Err(Denied::Rejected));
    waiting.rollback().await.unwrap();
    assert_eq!(
        ticket::<Option<i32>>(&observe, observed, digest(proof)).await,
        Some(100)
    );
    assert_eq!(
        scalar::<i64>(db, "SELECT count(*) FROM miniapp_customer_service_inboxes").await,
        7
    );

    let tail = [6; 32];
    let zero = [7; 32];
    for (proof, expected) in [(tail, 5), (zero, 0)] {
        seed_ticket(admin, proof).await;
        let qual = redeem(&run, proof, app_a()).await.expect("确认独立认领");
        exec(admin, "CHECKPOINT", "同步合成独立认领 WAL").await;
        assert_eq!(qual.clean(|| false).await, Ok(expected));
        assert_eq!(
            ticket::<Option<i32>>(&observe, observed, digest(proof)).await,
            Some(expected)
        );
    }
    seed(db, A, 207, 207, 2).await;
    assert!(!ticket::<bool>(&run, prepared, zero.to_vec()).await);
    assert_eq!(
        scalar::<i64>(db, "SELECT count(*) FROM miniapp_customer_service_inboxes").await,
        3
    );

    let expires_after_prepare = [11; 32];
    seed_ticket_for(admin, expires_after_prepare, 3).await;
    let _qualification = redeem(&run, expires_after_prepare, app_a())
        .await
        .expect("认领短时合成票");
    exec(admin, "CHECKPOINT", "同步短时票认领 WAL").await;
    let txn = ledger::begin(&run).await.unwrap();
    inbox::prepare(&txn, &expires_after_prepare).await.unwrap();
    let expiry_elapsed =
        "SELECT clock_timestamp() >= deadline FROM trusted_clean_issues WHERE digest = $1";
    tokio::time::timeout(Duration::from_secs(5), async {
        while !ticket::<bool>(admin, expiry_elapsed, digest(expires_after_prepare)).await {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("已准备的真实库时钟未到截止");
    assert_eq!(
        inbox::finish(&txn, &expires_after_prepare).await,
        Err(Denied::Rejected)
    );
    txn.rollback().await.unwrap();
    assert_eq!(
        ticket::<Option<i32>>(&observe, observed, digest(expires_after_prepare)).await,
        None
    );
    assert_eq!(
        scalar::<i64>(db, "SELECT count(*) FROM miniapp_customer_service_inboxes").await,
        3
    );

    let effect_first = [9; 32];
    seed_ticket(admin, effect_first).await;
    assert!(redeem(&run, effect_first, app_a()).await.is_ok());
    exec(admin, "CHECKPOINT", "同步撤销排序用合成 WAL").await;
    let effect = ledger::begin(&run).await.unwrap();
    inbox::prepare(&effect, &effect_first).await.unwrap();
    let effect_pid = scalar::<i32>(&effect, "SELECT pg_backend_pid()").await;
    let revoke_pid = scalar::<i32>(&revoke, "SELECT pg_backend_pid()").await;
    let edge = format!("SELECT {effect_pid} = ANY (pg_blocking_pids({revoke_pid}))");
    let (revoked, ()) = tokio::join!(
        scalar::<bool>(&revoke, "SELECT revoke_trusted_clean(false)"),
        async {
            wait_for_edge(admin, &edge).await;
            assert_eq!(
                ticket::<Option<i32>>(&observe, observed, digest(effect_first)).await,
                None
            );
            assert_eq!(inbox::finish(&effect, &effect_first).await, Ok(1));
            inbox::confirm(&effect, &effect_first).await.unwrap();
            ledger::commit(effect).await.unwrap();
        }
    );
    assert!(revoked);
    assert_eq!(
        ticket::<Option<i32>>(&observe, observed, digest(effect_first)).await,
        Some(1)
    );
    assert!(scalar::<bool>(&revoke, "SELECT revoke_trusted_clean(true)").await);

    let old = [8; 32];
    seed_ticket(admin, old).await;
    let qual = redeem(
        &run,
        old,
        Binding {
            generation: 2,
            ..app_a()
        },
    )
    .await
    .expect("认领待撤销票");
    let management = ledger::begin(&revoke).await.unwrap();
    assert!(scalar::<bool>(&management, "SELECT revoke_trusted_clean(false)").await);
    let management_pid = scalar::<i32>(&management, "SELECT pg_backend_pid()").await;
    let run_pid = scalar::<i32>(&run, "SELECT pg_backend_pid()").await;
    let edge = format!("SELECT {management_pid} = ANY (pg_blocking_pids({run_pid}))");
    exec(admin, "CHECKPOINT", "同步撤销用合成认领 WAL").await;
    let (result, ()) = tokio::join!(qual.clean(|| false), async {
        wait_for_edge(admin, &edge).await;
        assert_eq!(
            ticket::<Option<i32>>(&observe, observed, digest(old)).await,
            None
        );
        ledger::commit(management).await.unwrap();
    });
    assert_eq!(result, Err(Denied::Rejected));
    assert_eq!(
        ticket::<Option<i32>>(&observe, observed, digest(old)).await,
        None
    );
    assert!(scalar::<bool>(&revoke, "SELECT revoke_trusted_clean(true)").await);
    assert!(!ticket::<bool>(&run, prepared, old.to_vec()).await);
    let expired = [10; 32];
    let old_digest = digest(expired);
    let hex = old_digest.iter().fold(String::new(), |mut acc, byte| {
        use std::fmt::Write;
        write!(&mut acc, "{byte:02x}").unwrap();
        acc
    });
    exec(
        admin,
        &format!(
            "INSERT INTO trusted_clean_issues
            (digest, app_id, principal, issuer, audience, generation, deadline, issued_at)
        VALUES (decode('{hex}', 'hex'), '{A}', 'synthetic', 'issuer', 'audience', 3, statement_timestamp(), statement_timestamp())"
        ),
        "预置已到期的不可变合成发行",
    )
    .await;
    assert!(matches!(
        redeem(
            &run,
            expired,
            Binding {
                generation: 3,
                ..app_a()
            }
        )
        .await,
        Err(Denied::Rejected)
    ));
    assert!(
        !ticket::<bool>(
            &observe,
            "SELECT claimed FROM observe_trusted_clean($1)",
            old_digest
        )
        .await
    );
    assert!(scalar::<bool>(&revoke, "SELECT revoke_trusted_clean(false)").await);
    assert_eq!(
        scalar::<i64>(db, "SELECT count(*) FROM miniapp_customer_service_inboxes").await,
        2
    );
}
