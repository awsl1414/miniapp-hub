use super::*;
use crate::miniapps::precision_speed::results::private_store::tests::{
    WithCohortSchema, WithDownloadOrderSchema, WithPublicationSchema, db,
};
use migration::MigratorTrait;
use serde_json::{Value, json};

const NOW: u64 = PUBLIC_WINDOW_MS + 10_000;
const COMPLETED: u64 = NOW - 100;

#[derive(Default)]
struct Authority;

impl ReadAuthority for Authority {
    async fn anchor(&self, tx: &DatabaseTransaction) -> ReadResult<TransactionTime> {
        let row = tx
            .query_one_raw(sql!(
                "SELECT now_ms, floor_ms, current_setting('transaction_isolation') AS isolation,
            current_setting('transaction_read_only') AS read_only FROM fixture_clock"
            ))
            .await
            .map_err(unavailable)?
            .ok_or(ReadError::Unavailable)?;
        assert_eq!(
            row.try_get::<String>("", "isolation").unwrap(),
            "repeatable read"
        );
        assert_eq!(row.try_get::<String>("", "read_only").unwrap(), "on");
        let read = |key| ms(row.try_get("", key).map_err(unavailable)?).map_err(unavailable);
        TransactionTime::new(read("now_ms")?, read("floor_ms")?).map_err(unavailable)
    }

    async fn qualification(
        &self,
        tx: &DatabaseTransaction,
        domain: Domain,
        at: TransactionTime,
        keys: &[Qualification<'_>],
    ) -> ReadResult<Vec<Eligibility>> {
        let keys = json!(
            keys.iter()
                .map(|key| json!([key.node, key.method, key.revision]))
                .collect::<Vec<_>>()
        );
        tx.query_all_raw(sql!(
            "SELECT CASE WHEN q.state = 1 AND q.ends_at_ms > $4 THEN 1::smallint
                WHEN q.state IN (1, 2) THEN 2::smallint ELSE 0::smallint END AS state
            FROM jsonb_array_elements($3::jsonb) WITH ORDINALITY k(value, ord)
            LEFT JOIN fixture_qualification q ON (q.deployment, q.app, q.node, q.method, q.rev)
                = ($1,$2,k.value->>0,k.value->>1,k.value->>2) ORDER BY k.ord",
            domain.deployment,
            domain.app.as_uuid(),
            keys,
            signed(at.ms())?
        ))
        .await
        .map_err(unavailable)?
        .iter()
        .map(|row| {
            Ok(
                match row.try_get::<i16>("", "state").map_err(unavailable)? {
                    1 => Eligibility::Current,
                    2 => Eligibility::Ended,
                    _ => Eligibility::Unknown,
                },
            )
        })
        .collect()
    }

    async fn comparison(
        &self,
        tx: &DatabaseTransaction,
        domain: Domain,
        at: TransactionTime,
        (node, method): (&str, &str),
    ) -> ReadResult<Option<[u64; 3]>> {
        let Some(row) = tx
            .query_one_raw(sql!(
                "SELECT state, ends_at_ms, max_download FROM fixture_comparison
            WHERE deployment=$1 AND app=$2 AND node=$3 AND method=$4",
                domain.deployment,
                domain.app.as_uuid(),
                node,
                method
            ))
            .await
            .map_err(unavailable)?
        else {
            return Ok(None);
        };
        let state: i16 = row.try_get("", "state").map_err(unavailable)?;
        if state == 0 {
            return Err(ReadError::Unavailable);
        }
        let end = ms(row.try_get("", "ends_at_ms").map_err(unavailable)?).map_err(unavailable)?;
        let max = ms(row.try_get("", "max_download").map_err(unavailable)?).map_err(unavailable)?;
        Ok((state == 1 && at.ms() < end).then_some([max, 200, 100]))
    }
}

async fn setup(db: &DatabaseConnection) -> Domain {
    db.execute_unprepared(include_str!("public_read_fixture.sql"))
        .await
        .unwrap();
    db.execute_raw(sql!("INSERT INTO fixture_clock VALUES ($1,$1)", NOW as i64))
        .await
        .unwrap();
    let domain = Domain {
        deployment: Uuid::new_v4(),
        app: AppId::new(Uuid::new_v4()).unwrap(),
    };
    approve(db, domain, "n", "m").await;
    db.execute_raw(sql!(
        "INSERT INTO fixture_comparison VALUES($1,$2,'n','m',1,$3,200)",
        domain.deployment,
        domain.app.as_uuid(),
        (NOW + PUBLIC_WINDOW_MS) as i64
    ))
    .await
    .unwrap();
    domain
}

async fn approve(db: &DatabaseConnection, domain: Domain, node: &str, method: &str) {
    db.execute_raw(sql!(
        "INSERT INTO fixture_qualification VALUES($1,$2,$3,$4,'v1',1,$5)",
        domain.deployment,
        domain.app.as_uuid(),
        node,
        method,
        (NOW + PUBLIC_WINDOW_MS) as i64
    ))
    .await
    .unwrap();
}

fn summary(node: &str, method: &str, completed: u64, down: u64, up: u64) -> Summary {
    serde_json::from_value(json!({"nodeId": node, "methodId": method, "completedAtMs": completed, "downloadBps":down, "uploadBps":up, "latencyMs": 10})).unwrap()
}

struct Sample {
    result: Uuid,
    key: Uuid,
    publication: Uuid,
}

async fn sample(
    db: &DatabaseConnection,
    domain: Domain,
    summary: &Summary,
    published: u64,
    retained: u64,
) -> Sample {
    let item = Sample {
        result: Uuid::new_v4(),
        key: Uuid::new_v4(),
        publication: Uuid::new_v4(),
    };
    db.execute_raw(sql!("WITH subject AS (
          INSERT INTO precision_speed_reporting_subjects (deployment_id,app_id,subject_kind,subject_id)
          VALUES ($1,$2,2,gen_random_uuid()) RETURNING id
        ), round AS (
          INSERT INTO precision_speed_private_rounds (deployment_id,app_id,origin_id,round_id,owner_id,result_id,
            summary_digest,summary,method_revision,comparison_key,saved_at_ms,
            retained_until_ms,replay_until_ms,receipt_until_ms)
          SELECT $1,$2,id,gen_random_uuid(),id,$3,$4,$5,'method',$6,$7,$8,$8,$8 FROM subject
          RETURNING private_revision
        ) INSERT INTO precision_speed_public_results (deployment_id,app_id,result_id,generation,publication_id,
             source_revision,material,completed_at_ms,published_at_ms)
          SELECT $1,$2,$3,gen_random_uuid(),$9,private_revision,$10,$7,$11 FROM round",
        domain.deployment, domain.app.as_uuid(), item.result, summary.digest().bytes().to_vec(), serde_json::to_value(summary).unwrap(),
        item.key, summary.completed_at_ms() as i64, retained as i64, item.publication,
        json!({"summary":summary,"node_label":"合成节点","registration":"v1"}), published as i64)).await.unwrap();
    item
}

async fn withdraw(db: &DatabaseConnection, domain: Domain, item: &Sample) {
    let tx = db.begin().await.unwrap();
    publication::retire(
        &tx,
        Scope {
            deployment: domain.deployment,
            app: domain.app,
            subject: Subject::Account(Uuid::nil()),
        },
        item.result,
        Uuid::new_v4(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn stats(
    conn: &DatabaseConnection,
    domain: Domain,
    target: &Summary,
    round: Round<'_>,
) -> Value {
    serialize(
        anonymous_comparison(conn, &Authority, domain, target, round)
            .await
            .unwrap(),
    )
    .unwrap()
}

fn expected(at: u64, count: u64, down: Option<u64>, up: Option<u64>) -> Value {
    json!({"asOfMs":at,"sampleCount":count,"downloadPercentile":down,"uploadPercentile":up})
}

#[tokio::test]
async fn postgres_comparison_key_ends_at_private_retention_boundary() {
    db::Scope::run_with::<WithCohortSchema, _>(async |scope| {
        let reader = scope.db();
        let writer = scope.reconnect().await?;
        let domain = setup(reader).await;
        let target = summary("n", "m", COMPLETED, 100, 100);
        let own = sample(reader, domain, &target, NOW - 1, NOW + 1).await;
        let key = own.key.to_string();
        let old = Snapshot::begin(reader, domain, &Authority).await.unwrap();
        assert_eq!(
            stats(reader, domain, &target, Round::Key(&key)).await,
            expected(NOW, 0, None, None)
        );
        withdraw(&writer, domain, &own).await;
        assert_eq!(
            stats(reader, domain, &target, Round::Key(&key)).await,
            expected(NOW, 0, None, None)
        );
        writer
            .execute_unprepared("UPDATE fixture_clock SET now_ms=now_ms+1")
            .await?;
        assert_eq!(
            serialize(old.compare(&target, Round::Key(&key)).await.unwrap()).unwrap(),
            expected(NOW, 0, None, None)
        );
        old.finish(Ok(())).await.unwrap();
        assert_eq!(
            anonymous_comparison(reader, &Authority, domain, &target, Round::Key(&key)).await,
            Err(ReadError::InvalidComparison)
        );
        assert_eq!(
            stats(reader, domain, &target, Round::KnownLocal).await,
            expected(NOW + 1, 0, None, None)
        );
        writer.close().await?;
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_exact_comparison_and_purpose_binding() {
    db::Scope::run_with::<WithCohortSchema, _>(async |scope| {
        let conn = scope.db();
        let domain = setup(conn).await;
        let target = summary("n", "m", COMPLETED, 100, 100);
        assert_eq!(
            stats(conn, domain, &target, Round::KnownLocal).await,
            expected(NOW, 0, None, None)
        );
        approve(conn, domain, "other", "m").await;
        approve(conn, domain, "n", "other").await;
        let other_app = Domain {
            app: AppId::new(Uuid::new_v4()).unwrap(),
            ..domain
        };
        let other_deployment = Domain {
            deployment: Uuid::new_v4(),
            ..domain
        };
        let foreign = sample(conn, other_app, &target, NOW, NOW + 100).await;
        let foreign_deployment = sample(conn, other_deployment, &target, NOW, NOW + 100).await;
        sample(
            conn,
            domain,
            &summary("other", "m", COMPLETED, 1, 1),
            NOW,
            NOW + 100,
        )
        .await;
        sample(
            conn,
            domain,
            &summary("n", "other", COMPLETED, 1, 1),
            NOW,
            NOW + 100,
        )
        .await;
        sample(
            conn,
            domain,
            &summary("n", "m", NOW - PUBLIC_WINDOW_MS, 1, 1),
            NOW - 1,
            NOW + 100,
        )
        .await;
        sample(conn, domain, &target, NOW - 1, NOW).await;
        let mut low = Vec::new();
        for i in 0..19 {
            let reading = summary(
                "n",
                "m",
                COMPLETED,
                if i < 12 { 99 } else { 100 },
                if i < 8 { 99 } else { 100 },
            );
            low.push(sample(conn, domain, &reading, NOW - 1, NOW + 100).await);
        }
        assert_eq!(
            stats(conn, domain, &target, Round::KnownLocal).await,
            expected(NOW, 19, None, None)
        );
        let same_digest = sample(conn, domain, &target, NOW, NOW + 100).await;
        let frozen = expected(NOW, 20, Some(60), Some(40));
        assert_eq!(
            stats(conn, domain, &target, Round::KnownLocal).await,
            frozen
        );
        let own = sample(conn, domain, &target, NOW, NOW + 100).await;
        assert_eq!(
            stats(conn, domain, &target, Round::Key(&own.key.to_string())).await,
            frozen
        );
        assert_eq!(
            stats(
                conn,
                domain,
                &target,
                Round::Key(&same_digest.key.to_string())
            )
            .await,
            frozen
        );
        for bad in [
            "not-a-key".to_owned(),
            Uuid::new_v4().to_string(),
            foreign.key.to_string(),
            foreign_deployment.key.to_string(),
            own.publication.to_string(),
            low[0].key.to_string(),
        ] {
            assert_eq!(
                anonymous_comparison(conn, &Authority, domain, &target, Round::Key(&bad)).await,
                Err(ReadError::InvalidComparison)
            );
        }
        assert_eq!(
            anonymous_comparison(conn, &Authority, domain, &target, Round::Unresolved).await,
            Err(ReadError::Unavailable)
        );
        withdraw(conn, domain, &own).await;
        assert_eq!(
            stats(conn, domain, &target, Round::Key(&own.key.to_string())).await,
            frozen
        );
        withdraw(conn, domain, &same_digest).await;
        assert_eq!(
            stats(conn, domain, &target, Round::Key(&own.key.to_string())).await,
            expected(NOW, 19, None, None)
        );
        for rejected in [
            summary("other", "m", COMPLETED, 100, 100),
            summary("n", "m", NOW - PUBLIC_WINDOW_MS, 100, 100),
            summary("n", "m", NOW + 1, 100, 100),
            summary("n", "m", COMPLETED, 201, 100),
        ] {
            assert_eq!(
                anonymous_comparison(conn, &Authority, domain, &rejected, Round::KnownLocal).await,
                Err(ReadError::InvalidComparison)
            );
        }
        conn.execute_unprepared("UPDATE fixture_comparison SET state=0")
            .await?;
        assert_eq!(
            anonymous_comparison(conn, &Authority, domain, &target, Round::KnownLocal).await,
            Err(ReadError::Unavailable)
        );
        assert!(
            !leaderboard(conn, &Authority, domain, None, 20)
                .await
                .unwrap()
                .items
                .is_empty()
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_page_revalidates_keyset_and_terminal_states() {
    db::Scope::run_with::<WithCohortSchema, _>(async |scope| {
        let conn = scope.db();
        let domain = setup(conn).await;
        assert!(leaderboard(conn, &Authority, domain, None, 20).await.unwrap().items.is_empty());
        let tied = summary("n", "m", COMPLETED, 100, 100);
        let a = sample(conn, domain, &tied, NOW, NOW+100).await;
        let b = sample(conn, domain, &tied, NOW, NOW+100).await;
        let older_publish = sample(conn, domain, &tied, NOW-1, NOW+100).await;
        let older_finish = sample(conn, domain, &summary("n","m",COMPLETED-1,100,100), NOW, NOW+100).await;
        let first = leaderboard(conn, &Authority, domain, None, 1).await.unwrap();
        assert_eq!(first.as_of_ms, NOW);
        assert_eq!(first.items, vec![json!({"publicationId":a.publication.max(b.publication),"methodId":"m","completedAtMs":COMPLETED,"publishedAtMs":NOW,"expiresAtMs":COMPLETED+PUBLIC_WINDOW_MS,"source":"userShare","downloadBps":100,"uploadBps":100,"latencyMs":10})]);
        let later = sample(conn, domain, &summary("n","m",COMPLETED+1,100,100), NOW, NOW+100).await;
        let next_sample = if a.publication < b.publication { &a } else { &b };
        withdraw(conn, domain, next_sample).await;
        let second = leaderboard(conn, &Authority, domain, first.next, 50).await.unwrap();
        let ids = second.items.iter().map(|row| row["publicationId"].clone()).collect::<Vec<_>>();
        assert_eq!(ids, [json!(older_publish.publication), json!(older_finish.publication)]);
        assert!(second.next.is_none());
        let outside = Domain { deployment: Uuid::new_v4(), ..domain };
        assert!(matches!(leaderboard(conn, &Authority, outside, first.next, 50).await, Err(ReadError::Unavailable)));
        conn.execute_unprepared("UPDATE fixture_qualification SET ends_at_ms=(SELECT now_ms FROM fixture_clock)").await?;
        assert!(leaderboard(conn, &Authority, domain, None, 20).await.unwrap().items.is_empty());
        conn.execute_unprepared("DELETE FROM fixture_qualification").await?;
        assert!(matches!(leaderboard(conn, &Authority, domain, None, 20).await, Err(ReadError::Unavailable)));
        approve(conn, domain, "n", "m").await;
        conn.execute_raw(sql!("UPDATE precision_speed_public_results SET material=material #- '{summary,downloadBps}' WHERE result_id=$1", later.result)).await?;
        assert!(matches!(leaderboard(conn, &Authority, domain, None, 20).await, Err(ReadError::Unavailable)));
        assert_eq!(anonymous_comparison(conn, &Authority, domain, &tied, Round::KnownLocal).await, Err(ReadError::Unavailable));
        conn.execute_unprepared("UPDATE fixture_clock SET floor_ms=now_ms+1").await?;
        assert!(matches!(leaderboard(conn, &Authority, outside, None, 20).await, Err(ReadError::Unavailable)));
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn postgres_leaderboard_orders_by_download_before_time() {
    db::Scope::run_with::<WithCohortSchema, _>(async |scope| {
        let conn = scope.db();
        let domain = setup(conn).await;
        // 上行高、完成时间晚都不能把下行慢的一行推到前面：排序只看下行。
        let faster_older = sample(
            conn,
            domain,
            &summary("n", "m", COMPLETED - 2, 900, 1),
            NOW,
            NOW + 100,
        )
        .await;
        let slower_newer = sample(
            conn,
            domain,
            &summary("n", "m", COMPLETED, 100, 900),
            NOW,
            NOW + 100,
        )
        .await;
        let publication_ids = |page: &Page| {
            page.items
                .iter()
                .map(|row| row["publicationId"].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            publication_ids(
                &leaderboard(conn, &Authority, domain, None, 50)
                    .await
                    .unwrap()
            ),
            [
                json!(faster_older.publication),
                json!(slower_newer.publication)
            ]
        );
        // 下行相同才退回完成时间倒序：完成得更晚的 tied_older 排在 faster_older 之前。
        let tied_older = sample(
            conn,
            domain,
            &summary("n", "m", COMPLETED - 1, 900, 1),
            NOW,
            NOW + 100,
        )
        .await;
        let expected = [
            json!(tied_older.publication),
            json!(faster_older.publication),
            json!(slower_newer.publication),
        ];
        assert_eq!(
            publication_ids(
                &leaderboard(conn, &Authority, domain, None, 50)
                    .await
                    .unwrap()
            ),
            expected
        );
        // 每页一行逐条翻完：SQL 游标与内存排序键必须给出同一个顺序，不能重复或漏行。
        let mut seen = Vec::new();
        let mut next = None;
        loop {
            let page = leaderboard(conn, &Authority, domain, next, 1)
                .await
                .unwrap();
            seen.extend(publication_ids(&page));
            match page.next {
                Some(boundary) => next = Some(boundary),
                None => break,
            }
        }
        assert_eq!(seen, expected);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_download_order_migration_backfills_existing_rows() {
    db::Scope::run_with::<WithPublicationSchema, _>(async |scope| {
        let conn = scope.db();
        let domain = setup(conn).await;
        let live = sample(conn, domain, &summary("n", "m", COMPLETED, 512, 1), NOW, NOW + 100).await;
        let retired = sample(conn, domain, &summary("n", "m", COMPLETED, 1, 1), NOW, NOW + 100).await;
        withdraw(conn, domain, &retired).await;
        // 追加迁移在已有行上补算生成列；已撕回行的 material 为 NULL，结果必须是 NULL 而不是报错。
        WithDownloadOrderSchema::up(conn, None).await?;
        let row = conn
            .query_one_raw(sql!(
                "SELECT
                    (SELECT download_bps FROM precision_speed_public_results WHERE result_id=$1) AS live,
                    (SELECT download_bps FROM precision_speed_public_results WHERE result_id=$2) AS retired,
                    (SELECT download_bps IS NULL FROM precision_speed_public_results WHERE result_id=$2) AS retired_null,
                    to_regclass('precision_speed_public_results_download_order') IS NOT NULL AS indexed,
                    to_regclass('precision_speed_public_results_order') IS NULL AS legacy_dropped",
                live.result,
                retired.result
            ))
            .await?
            .unwrap();
        assert_eq!(row.try_get::<i64>("", "live")?, 512);
        assert!(row.try_get::<bool>("", "retired_null")?);
        assert!(row.try_get::<bool>("", "indexed")?);
        assert!(row.try_get::<bool>("", "legacy_dropped")?);
        // 回退后列和索引一起消失，旧索引回来，可以重跑。
        WithDownloadOrderSchema::down(conn, Some(1)).await?;
        let rolled = conn
            .query_one_raw(sql!(
                "SELECT
                    (SELECT count(*)::bigint FROM information_schema.columns
                        WHERE table_schema=current_schema() AND table_name='precision_speed_public_results'
                        AND column_name='download_bps') AS columns,
                    to_regclass('precision_speed_public_results_order') IS NOT NULL AS legacy_back"
            ))
            .await?
            .unwrap();
        assert_eq!(rolled.try_get::<i64>("", "columns")?, 0);
        assert!(rolled.try_get::<bool>("", "legacy_back")?);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_budget_fails_closed_without_using_a_page_for_statistics() {
    db::Scope::run_with::<WithCohortSchema, _>(async |scope| {
        let conn = scope.db();
        let domain = setup(conn).await;
        let target = summary("n", "m", COMPLETED, 100, 100);
        let template = sample(conn, domain, &target, NOW, NOW + 100).await;
        copy_samples(conn, &template, CANDIDATE_LIMIT - 1).await?;
        assert_eq!(
            stats(conn, domain, &target, Round::KnownLocal).await,
            expected(NOW, CANDIDATE_LIMIT as u64, Some(0), Some(0))
        );
        sample(conn, domain, &target, NOW, NOW + 100).await;
        assert_eq!(
            anonymous_comparison(conn, &Authority, domain, &target, Round::KnownLocal).await,
            Err(ReadError::Unavailable)
        );
        let page = leaderboard(conn, &Authority, domain, None, 50)
            .await
            .unwrap();
        assert_eq!(page.items.len(), 50);
        assert!(page.next.is_some());
        conn.execute_unprepared("UPDATE fixture_qualification SET state=2")
            .await?;
        assert!(matches!(
            leaderboard(conn, &Authority, domain, None, 50).await,
            Err(ReadError::Unavailable)
        ));
        Ok(())
    })
    .await
    .unwrap();
}

async fn copy_samples(
    conn: &DatabaseConnection,
    template: &Sample,
    copies: usize,
) -> std::result::Result<(), DbErr> {
    conn.execute_raw(sql!("WITH copied AS (
            INSERT INTO precision_speed_private_rounds (deployment_id,app_id,origin_id,round_id,owner_id,
                summary_digest,summary,method_revision,saved_at_ms,
                retained_until_ms,replay_until_ms,receipt_until_ms)
            SELECT deployment_id,app_id,origin_id,gen_random_uuid(),owner_id,
                summary_digest,summary,method_revision,saved_at_ms,retained_until_ms,replay_until_ms,receipt_until_ms
            FROM precision_speed_private_rounds CROSS JOIN generate_series(1,$2::int) WHERE result_id=$1
            RETURNING deployment_id,app_id,result_id,private_revision
        ) INSERT INTO precision_speed_public_results (deployment_id,app_id,result_id,generation,publication_id,
            source_revision,material,completed_at_ms,published_at_ms)
        SELECT c.deployment_id,c.app_id,c.result_id,gen_random_uuid(),gen_random_uuid(),c.private_revision,
            p.material,p.completed_at_ms,p.published_at_ms
        FROM copied c CROSS JOIN precision_speed_public_results p WHERE p.result_id=$1",
        template.result, i32::try_from(copies).unwrap())).await?;
    Ok(())
}

#[tokio::test]
async fn postgres_comparison_cohort_isolates_budget_without_skipping_bad_rows() {
    // 这个用例要读榜单，公开结果表必须已带排序键的生成列。
    db::Scope::run_with::<WithDownloadOrderSchema, _>(async |scope| {
        let conn = scope.db();
        let migrator = scope.reconnect().await?;
        let domain = setup(conn).await;
        let target = summary("n", "m", COMPLETED, 100, 100);
        let mut peers = Vec::new();
        for (node, method) in [("other", "m"), ("n", "other")] {
            approve(conn, domain, node, method).await;
            let other = sample(conn, domain, &summary(node, method, COMPLETED + 1, 1, 1), NOW, NOW + 100).await;
            copy_samples(conn, &other, CANDIDATE_LIMIT / 2).await?;
            peers.push(other);
        }
        for i in 0..19 {
            let item = summary("n", "m", COMPLETED, if i < 12 { 99 } else { 100 }, if i < 8 { 99 } else { 100 });
            sample(conn, domain, &item, NOW - 1, NOW + 100).await;
        }
        WithCohortSchema::up(&migrator, None).await?;
        assert_eq!(stats(conn, domain, &target, Round::KnownLocal).await, expected(NOW, 19, None, None));
        let page = leaderboard(conn, &Authority, domain, None, 50).await.unwrap();
        assert_eq!(page.items.len(), 50);
        // 匿名榜单行不再暴露测速节点；只保留口径与读数（D-06）。
        assert!(page.items.iter().all(|item| item.get("nodeId").is_none() && item.get("nodeLabel").is_none()));
        let twentieth = sample(conn, domain, &target, NOW, NOW + 100).await;
        assert_eq!(stats(conn, domain, &target, Round::KnownLocal).await, expected(NOW, 20, Some(60), Some(40)));
        explain(conn, domain, &target, "混口径 1026 + 20").await?;
        for other in &peers {
            copy_samples(conn, other, 8192).await?;
        }
        explain(conn, domain, &target, "偏斜口径 17410 + 20").await?;
        assert_eq!(stats(conn, domain, &target, Round::KnownLocal).await, expected(NOW, 20, Some(60), Some(40)));
        for corruption in [
            "source_revision=gen_random_uuid()",
            "material=jsonb_set(material,'{summary,downloadBps}','42')",
            "material=material #- '{summary,downloadBps}'",
        ] {
            conn.execute_raw(Statement::from_sql_and_values(DbBackend::Postgres,
                format!("UPDATE precision_speed_public_results SET {corruption} WHERE result_id=$1"),
                [twentieth.result.into()])).await?;
            assert_eq!(anonymous_comparison(conn, &Authority, domain, &target, Round::KnownLocal).await, Err(ReadError::Unavailable));
            conn.execute_raw(sql!("UPDATE precision_speed_public_results p SET source_revision=r.private_revision,
                material=jsonb_set(p.material,'{summary}',r.summary) FROM precision_speed_private_rounds r
                WHERE p.result_id=$1 AND p.result_id=r.result_id", twentieth.result)).await?;
        }
        withdraw(conn, domain, &twentieth).await;
        assert_eq!(stats(conn, domain, &target, Round::KnownLocal).await, expected(NOW, 19, None, None));
        conn.execute_unprepared("DELETE FROM fixture_qualification WHERE node='n' AND method='m'").await?;
        assert_eq!(anonymous_comparison(conn, &Authority, domain, &target, Round::KnownLocal).await, Err(ReadError::Unavailable));
        migrator.close().await?;
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn postgres_cohort_migration_rejects_dirty_legacy_rows_and_rolls_back() {
    db::Scope::run_with::<WithDownloadOrderSchema, _>(async |scope| {
        let conn = scope.db();
        let domain = setup(conn).await;
        let target = summary("n", "m", COMPLETED, 100, 100);
        let item = sample(conn, domain, &target, NOW, NOW + 100).await;
        let private = |cohort: Value| sql!("UPDATE precision_speed_private_rounds SET summary=$2 WHERE result_id=$1", item.result, cohort);
        let public = |summary: Value| sql!("UPDATE precision_speed_public_results SET material=jsonb_set(material,'{summary}',$2) WHERE result_id=$1", item.result, summary);
        let clean = serde_json::to_value(&target).unwrap();
        let variants = [json!(null), json!({}), json!({"nodeId":"n","methodId":null}),
            json!({"nodeId":123,"methodId":"m"}), json!({"nodeId":"n","methodId":true}),
            json!({"nodeId":"n","methodId":[]}), json!({"nodeId":"bad/node","methodId":"m"}),
            json!({"nodeId":"n","methodId":""}), json!({"nodeId":"n\n","methodId":"m"}),
            json!({"nodeId":"n","methodId":"x".repeat(129)})];
        let mut relabel = clean.clone();
        relabel["nodeId"] = json!("other");
        let mut method_relabel = clean.clone();
        method_relabel["methodId"] = json!("other");
        for (dirty, repair, code) in [
            (private(json!({"nodeId":"n"})), private(clean.clone()), "23514"),
            (public(json!({"methodId":"m"})), public(clean.clone()), "23514"),
            (public(relabel.clone()), public(clean.clone()), "23503"),
        ] {
            conn.execute_raw(dirty).await?;
            assert_sqlstate(WithCohortSchema::up(conn, None).await.unwrap_err(), code);
            assert_cohort_schema(conn, false).await?;
            conn.execute_raw(repair).await?;
        }
        WithCohortSchema::up(conn, None).await?;
        assert_cohort_schema(conn, true).await?;
        for malformed in variants {
            assert_sqlstate(conn.execute_raw(private(malformed.clone())).await.unwrap_err(), "23514");
            assert_sqlstate(conn.execute_raw(public(malformed)).await.unwrap_err(), "23514");
        }
        for relabel in [relabel, method_relabel] {
            assert_sqlstate(conn.execute_raw(private(relabel.clone())).await.unwrap_err(), "23503");
            assert_sqlstate(conn.execute_raw(public(relabel)).await.unwrap_err(), "23503");
        }
        for column in ["deployment_id", "app_id", "result_id"] {
            let invalid = Statement::from_sql_and_values(DbBackend::Postgres,
                format!("UPDATE precision_speed_public_results SET {column}=$2 WHERE result_id=$1"),
                [item.result.into(), Uuid::new_v4().into()]);
            assert_sqlstate(conn.execute_raw(invalid).await.unwrap_err(), "23503");
        }
        assert_eq!(stats(conn, domain, &target, Round::KnownLocal).await, expected(NOW, 1, None, None));
        WithCohortSchema::down(conn, Some(1)).await?;
        assert_cohort_schema(conn, false).await?;
        assert_eq!(leaderboard(conn, &Authority, domain, None, 20).await.unwrap().items.len(), 1);
        WithCohortSchema::up(conn, None).await?;
        assert_cohort_schema(conn, true).await?;
        assert_eq!(stats(conn, domain, &target, Round::KnownLocal).await, expected(NOW, 1, None, None));
        Ok(())
    }).await.unwrap();
}

fn assert_sqlstate(err: DbErr, code: &str) {
    let (DbErr::Exec(sea_orm::RuntimeErr::SqlxError(driver))
    | DbErr::Query(sea_orm::RuntimeErr::SqlxError(driver))) = &err
    else {
        panic!("缺少数据库错误码：{err:?}");
    };
    assert_eq!(
        driver
            .as_database_error()
            .and_then(sea_orm::sqlx::error::DatabaseError::code)
            .as_deref(),
        Some(code),
        "{err:?}"
    );
}

async fn assert_cohort_schema(
    conn: &DatabaseConnection,
    applied: bool,
) -> std::result::Result<(), DbErr> {
    let entries = conn
        .query_all_raw(sql!(
            "SELECT version FROM seaql_migrations ORDER BY version"
        ))
        .await?
        .iter()
        .map(|row| row.try_get_by_index::<String>(0))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    // 账本按版本升序；分组迁移夹在中间，成绩下行来源列是按时间最后的追加。
    let mut expected = [
        "m20261201_014642_create_precision_speed_private_results",
        "m20261201_021151_scope_precision_speed_private_claims",
        "m20261201_024618_store_precision_speed_public_results",
        "m20261202_030000_precision_speed_result_reporting_prefs",
        "m20261202_040000_drop_precision_speed_result_reporting_prefs",
        "m20261203_010000_precision_speed_public_results_download_order",
        "m20261203_020000_precision_speed_round_download_source",
        "m20261204_020000_precision_speed_download_source_kind",
    ]
    .to_vec();
    if applied {
        expected.insert(3, "m20261201_110000_scope_precision_speed_public_cohorts");
    }
    assert_eq!(entries, expected);
    let row = conn
        .query_one_raw(sql!(
            "SELECT count(*)::bigint AS columns,
        to_regclass('precision_speed_public_results_cohort_order') IS NOT NULL AS indexed
        FROM information_schema.columns WHERE table_schema=current_schema()
        AND table_name IN ('precision_speed_private_rounds','precision_speed_public_results')
        AND column_name IN ('sample_node','sample_method')"
        ))
        .await?
        .unwrap();
    assert_eq!(
        row.try_get::<i64>("", "columns")?,
        if applied { 4 } else { 0 }
    );
    assert_eq!(row.try_get::<bool>("", "indexed")?, applied);
    Ok(())
}

async fn explain(
    conn: &DatabaseConnection,
    domain: Domain,
    target: &Summary,
    label: &str,
) -> std::result::Result<(), DbErr> {
    conn.execute_unprepared(
        "ANALYZE precision_speed_public_results; ANALYZE precision_speed_private_rounds",
    )
    .await?;
    let mut query = cohort_query(
        domain,
        target.node_method(),
        TransactionTime::new(NOW, 0).unwrap(),
    )
    .unwrap();
    query.sql = format!(
        "EXPLAIN (ANALYZE, BUFFERS, COSTS OFF, TIMING OFF) {}",
        query.sql
    );
    let plan = conn
        .query_all_raw(query)
        .await?
        .iter()
        .map(|line| line.try_get_by_index::<String>(0))
        .collect::<std::result::Result<Vec<_>, _>>()?
        .join("\n");
    eprintln!("{label}：\n{plan}");
    Ok(())
}

#[tokio::test]
async fn postgres_key_registration_and_samples_share_the_snapshot() {
    db::Scope::run_with::<WithCohortSchema, _>(async |scope| {
        let reader = scope.db();
        let writer = scope.reconnect().await?;
        let domain = setup(reader).await;
        let target = summary("n","m",COMPLETED,100,100);
        let own = sample(reader, domain, &target, NOW-1, NOW+100).await;
        let peer = sample(reader, domain, &target, NOW-1, NOW+100).await;
        let snapshot = Snapshot::begin(reader, domain, &Authority).await.unwrap();
        let key = own.key.to_string();
        assert_eq!(snapshot.bound_result(&key, target.digest()).await.unwrap(), own.result);
        assert_eq!(Authority.comparison(&snapshot.tx, domain, snapshot.at, ("n","m")).await.unwrap(), Some([200,200,100]));
        let owner = writer.query_one_raw(sql!("SELECT s.subject_id,r.private_revision FROM precision_speed_private_rounds r
            JOIN precision_speed_reporting_subjects s ON s.id=r.owner_id WHERE r.result_id=$1", own.result)).await?.unwrap();
        let credential = CredentialFacts {
            scope: Scope { deployment: domain.deployment, app: domain.app, subject: Subject::Account(owner.try_get("", "subject_id")?) },
            expires_at_ms: NOW+100,
            revoked: false,
        };
        let revision = token(&owner.try_get::<Uuid>("", "private_revision")?.to_string()).unwrap();
        let action = Uuid::new_v4();
        let tx = writer.begin().await?;
        assert_eq!(on_subject_tx(&tx, &credential, domain.deployment, domain.app,
            Target::Delete(own.result, action), || NOW+1,
            async |locked| locked.delete(action, own.result, &revision, 20).await).await.unwrap(), Some(NOW+1));
        tx.execute_unprepared("UPDATE fixture_clock SET now_ms=now_ms+1; UPDATE fixture_comparison SET max_download=150; UPDATE fixture_qualification SET state=2").await?;
        tx.commit().await?;
        assert_eq!(serialize(snapshot.compare(&target, Round::Key(&key)).await.unwrap()).unwrap(), expected(NOW,1,None,None));
        let old_page = snapshot.page(None, 10).await.unwrap();
        assert_eq!(old_page.items.len(), 2);
        assert!(old_page.items.iter().any(|row| row["publicationId"] == json!(peer.publication)));
        snapshot.finish(Ok(())).await.unwrap();
        assert_eq!(anonymous_comparison(reader,&Authority,domain,&target,Round::Key(&key)).await, Err(ReadError::InvalidComparison));
        assert_eq!(stats(reader,domain,&target,Round::KnownLocal).await,expected(NOW+1,0,None,None));
        writer.execute_unprepared("UPDATE fixture_qualification SET state=1").await?;
        let fresh = leaderboard(reader,&Authority,domain,None,10).await.unwrap();
        assert_eq!(fresh.as_of_ms,NOW+1);
        assert_eq!(fresh.items.len(),1);
        assert_eq!(fresh.items[0]["publicationId"], json!(peer.publication));
        writer.close().await?;
        Ok(())
    }).await.unwrap();
}
