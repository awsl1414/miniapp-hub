use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::body::Bytes;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use loco_rs::{
    app::AppContext,
    config::{Config, LocalStorageConfig, StorageConfig},
    environment::Environment,
    storage::create_storage_provider,
};
use sea_orm::{ActiveModelTrait, ActiveValue::Set, ConnectionTrait, DbBackend, Statement};
use sha2::{Digest, Sha256};

use super::*;
use crate::{
    dtos::precision_speed_community::PostState,
    integrations::{
        storage::local::PrivateLocalObjects,
        wechat::{
            CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
            WechatCredentials,
            callback::{CallbackVerifier, VerifiedCallback},
            media_safety::{Submission, TraceId, tests::callback_wire},
        },
    },
    miniapps::precision_speed::community::{
        Community,
        policy::Viewer,
        posts::{
            Post,
            submission::{Category, Draft},
            topic_reads,
        },
        topics::SelectionInput,
        workflow::publication_fact::CommittedImagePublication,
        workflow::{
            Writes,
            admission::{Accepted, Images},
            claim::{self, ClaimKey},
            driver::{self, Outcome},
            reservation::{DraftSource, FileEnv, ImageInput, Intent, Reservations},
            topics::TopicSubmission,
        },
    },
    models::miniapp_sessions::Model as Session,
    phone_db_fixture::Scope,
    platform::{
        applications::AppId,
        auth::{Authenticated, Dependencies, EnabledApp, Sessions},
        content_safety::media::{
            CallbackStore, RecordedSubmission, ReviewVariant, read_claimed_variant,
            receive_verified, record_submission,
        },
        settings::PlatformSettings,
        storage::PrivateFiles,
    },
};

/// 附件用例才需要成绩域；其余用例只把它当 `Writes` 的必需依赖占位。
fn results()
-> Option<std::sync::Arc<crate::miniapps::precision_speed::results::production::Results>> {
    use crate::miniapps::precision_speed::results::production::{Deployment, Results};
    use crate::miniapps::precision_speed::startup::ResultsSettings;
    Some(std::sync::Arc::new(Results::new(
        Deployment::new(Uuid::from_u128(7)),
        ResultsSettings::default(),
        // 合成成绩运行时用不到下行来源；这里只是装配期必需的值。
        "node",
    )))
}

const JPEG: &[u8] = include_bytes!("../../../miniapp_private_files_f1/images/progressive.jpg");
const WECHAT_APP: &str = "wxFixtureM1App1";
const CALLBACK_TOKEN: &str = "SyntheticM1SigningToken1";

struct Review;

#[async_trait::async_trait]
impl crate::platform::content_safety::text::TextSafety for Review {
    async fn check(
        &self,
        _: &DatabaseConnection,
        _: &EnabledApp,
        _: &Authenticated,
        _: crate::platform::content_safety::text::TextScene,
        _: &str,
        _: tokio::time::Instant,
    ) -> crate::platform::content_safety::text::TextVerdict {
        crate::platform::content_safety::text::TextVerdict::Pass
    }
}

struct NoWechat;

impl SecretReader for NoWechat {
    fn read(&self, _: &str) -> std::result::Result<String, SecretReadError> {
        Ok("synthetic".into())
    }
}

#[async_trait::async_trait]
impl CodeSessionExchange for NoWechat {
    async fn exchange(
        &self,
        _: &WechatCredentials,
        _: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        panic!("收敛不能调用微信")
    }
}

fn app_id() -> AppId {
    AppId::new(Uuid::from_u128(1)).unwrap()
}

fn action(label: &str) -> Action {
    Action::for_test(label)
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis()
        .try_into()
        .unwrap()
}

fn sql(text: &str, args: impl IntoIterator<Item = sea_orm::Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, text, args)
}

async fn count(db: &impl ConnectionTrait, query: &str) -> i64 {
    db.query_one_raw(Statement::from_string(DbBackend::Postgres, query))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

async fn scalar<T: sea_orm::TryGetable>(
    db: &impl ConnectionTrait,
    query: &str,
    args: impl IntoIterator<Item = sea_orm::Value>,
) -> T {
    db.query_one_raw(sql(query, args))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

/// 只经唯一 A2 的合成签名向量产出判定；不直接写 verdict。
fn verified(trace: &str, verdict: &str) -> VerifiedCallback<AppId> {
    let mut payload: serde_json::Value = serde_json::from_str(include_str!(
        "../../../miniapp_media_safety_m1/media-result.json"
    ))
    .unwrap();
    payload["trace_id"] = serde_json::json!(trace);
    if verdict != "pass" {
        payload["result"] = serde_json::json!({"suggest": "risky", "label": 20001});
        payload["detail"] =
            serde_json::json!([{"errcode": 0, "suggest": "risky", "label": 20001, "prob": 90}]);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let (query, body) = callback_wire(1, 1, &payload.to_string(), now);
    let key = STANDARD.encode([1_u8; 32]);
    CallbackVerifier::new(
        app_id(),
        WECHAT_APP,
        CALLBACK_TOKEN,
        key.trim_end_matches('='),
    )
    .unwrap()
    .verify_post(&query, body.as_bytes(), now)
    .unwrap()
}

/// 共享装配：图票验收沿用同一条「受理 → M1 → 收敛 → 取图」路径，不另造第二套夹具。
pub(crate) struct Harness<'a> {
    pub(crate) db: &'a DatabaseConnection,
    pub(crate) app: &'a EnabledApp,
    pub(crate) actor: Authenticated,
    pub(crate) community: &'a Community,
    pub(crate) files: &'a PrivateFiles,
    pub(crate) env: FileEnv<'a>,
}

impl<'a> Harness<'a> {
    pub(crate) async fn boot(db: &'a DatabaseConnection, root: &std::path::Path) -> Self {
        let app = app_id();
        db.execute_raw(sql(
            "INSERT INTO miniapp_applications VALUES ($1,'alpha',$2)",
            [app.as_uuid().into(), WECHAT_APP.into()],
        ))
        .await
        .unwrap();
        let mut config = Config::new(&Environment::Test).unwrap();
        config.storage = StorageConfig::Local(LocalStorageConfig {
            path: Some(root.to_str().unwrap().into()),
        });
        config.settings = Some(
            serde_json::json!({"platform":{"apps":[{"key":"alpha","id":app.as_uuid(),"enabled":true,"wechat":{"app_id":WECHAT_APP,"secret_env":"FIXTURE"}}]}}),
        );
        let settings = PlatformSettings::parse(&config).unwrap();
        let deps = Dependencies {
            secrets: Arc::new(NoWechat),
            exchange: Arc::new(NoWechat),
            unix_millis: Arc::new(unix_ms),
        };
        // 夹具只活在本用例进程内：泄漏少量引用以避开测试结构体的生命周期互相借用。
        let sessions: &'static Sessions = Box::leak(Box::new(
            Sessions::prepare(
                &settings.enabled,
                Duration::from_secs(1),
                Some(&deps),
                &NoWechat,
                None,
            )
            .unwrap(),
        ));
        let storage = create_storage_provider(&config).unwrap();
        let ctx: &'static AppContext = Box::leak(Box::new(
            AppContext::builder(Environment::Test, db.clone(), config)
                .storage(Arc::new(storage))
                .build(),
        ));
        let files: &'static PrivateFiles = Box::leak(Box::new(PrivateFiles::new(
            db.clone(),
            PrivateLocalObjects::from_context(ctx).unwrap(),
        )));
        let app: &'static EnabledApp = sessions.resolve("alpha").unwrap();
        let community: &'static Community = Box::leak(Box::new(Community::new(
            Arc::new(unix_ms),
            Some(Arc::new(Review)),
            Duration::from_secs(1),
        )));
        Session::issue(
            db,
            app.id(),
            "synthetic-open-id",
            Sha256::digest(b"publication-author").into(),
        )
        .await
        .unwrap();
        let actor = app.authenticate(db, "publication-author").await.unwrap();
        Self {
            db,
            app,
            actor,
            community,
            files,
            env: FileEnv {
                ctx,
                files,
                sessions,
                key: "alpha",
            },
        }
    }

    pub(crate) fn writes(&self) -> Writes<'_> {
        Writes {
            db: self.db,
            community: self.community,
            app: self.app,
            session: self.actor,
            results: results(),
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn reserve(
    harness: &Harness<'_>,
    draft: &str,
    n: usize,
) -> (
    Vec<(String, crate::platform::storage::UploadForm)>,
    Vec<Uuid>,
) {
    let source = DraftSource {
        draft,
        expected_revision: None,
    };
    let names: Vec<_> = (0..n)
        .map(|index| format!("{draft}-local-{index}"))
        .collect();
    let inputs: Vec<_> = names
        .iter()
        .map(|name| ImageInput::new(name, 65536, "image/jpeg", None).unwrap())
        .collect();
    let action = action(&format!("reserve-{draft}"));
    let Reservations::First(forms) = harness
        .writes()
        .reserve_images(&harness.env, source, &action, Intent::Confirm, &inputs)
        .await
        .unwrap()
    else {
        panic!("期待原表单")
    };
    let mut ids = Vec::new();
    for (_, form) in &forms {
        let admitted = harness
            .files
            .admit_form(app_id(), form.slot.id, form.upload_grant.as_bytes())
            .await
            .unwrap();
        harness
            .files
            .stage_form(admitted, Bytes::from_static(JPEG))
            .await
            .unwrap();
        harness
            .writes()
            .complete_image(&harness.env, source, form.slot.id)
            .await
            .unwrap();
        ids.push(form.slot.id);
    }
    ids.reverse();
    (forms, ids)
}

/// 走真实受理与 B2 快照：1/2/9 图组都得到同版 `media_pending_v1`。
pub(crate) async fn pending_post(harness: &Harness<'_>, draft: &str, n: usize) -> Uuid {
    let (_, ids) = reserve(harness, draft, n).await;
    let topics = [SelectionInput::Name("合成话题")];
    let input = TopicSubmission::First(
        Draft::new(
            draft.into(),
            Category::NetworkExperience,
            "合成收敛",
            "合成收敛正文",
        )
        .unwrap(),
        &topics,
    );
    let images = Some(Images {
        env: &harness.env,
        ids: &ids,
    });
    let action = action(draft);
    match harness
        .writes()
        .submit_with_images(
            action,
            input,
            images,
            &crate::miniapps::precision_speed::community::posts::attachment::Change::Clear,
        )
        .await
        .unwrap()
    {
        Accepted::Pending(accepted) => {
            assert_eq!(accepted.data.revision, 1, "首提就是第 1 版");
            assert!(!accepted.replayed);
            assert_eq!(
                accepted.data.state,
                crate::dtos::precision_speed_community::PostState::Pending
            );
            assert!(accepted.data.published_at_ms.is_none());
            Uuid::parse_str(&accepted.data.post_id).unwrap()
        }
        _ => panic!("期待已提交待审"),
    }
}

async fn attempts(db: &impl ConnectionTrait, post: Uuid) -> Vec<(Uuid, Uuid, Uuid)> {
    db.query_all_raw(sql(
        "SELECT i.attempt_id,i.slot_id,i.generation
         FROM precision_speed_community_media_private_images i
         JOIN precision_speed_community_media_admissions a USING (work_id)
         WHERE a.post_id=$1 ORDER BY i.position",
        [post.into()],
    ))
    .await
    .unwrap()
    .iter()
    .map(|row| {
        (
            row.try_get("", "attempt_id").unwrap(),
            row.try_get("", "slot_id").unwrap(),
            row.try_get("", "generation").unwrap(),
        )
    })
    .collect()
}

async fn work(db: &impl ConnectionTrait, post: Uuid) -> Uuid {
    scalar(
        db,
        "SELECT work_id FROM precision_speed_community_media_admissions WHERE post_id=$1",
        [post.into()],
    )
    .await
}

/// 领取整组并让 M1 持久收下规范结果；是否通过仍由真实签名回调决定。
pub(crate) async fn claim_all(
    harness: &Harness<'_>,
    post: Uuid,
    case: &str,
    verdict: &str,
) -> Vec<(Uuid, Uuid, Uuid)> {
    let items = attempts(harness.db, post).await;
    claim_each(harness, post, case, &items).await;
    for index in 0..items.len() {
        verdict_at(harness, case, index, verdict).await;
    }
    items
}

/// 逐图领取并登记发送意图（拿到 trace），顺序与有序清单一一致。
async fn claim_each(harness: &Harness<'_>, post: Uuid, case: &str, items: &[(Uuid, Uuid, Uuid)]) {
    for (index, (attempt, _, _)) in items.iter().enumerate() {
        let claimed = claim::claim(
            harness.db,
            harness.app,
            ClaimKey {
                post,
                revision: 1,
                attempt: *attempt,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            record_submission(
                harness.db,
                *claimed.binding(),
                Submission::Accepted(TraceId::fixture(&format!("synthetic-{case}-{index}")))
            )
            .await
            .unwrap(),
            RecordedSubmission::Accepted
        );
    }
}

/// 让 M1 收下第 `index` 张图的规范判定。
async fn verdict_at(harness: &Harness<'_>, case: &str, index: usize, verdict: &str) {
    let trace = format!("synthetic-{case}-{index}");
    assert!(matches!(
        receive_verified(harness.db, verified(&trace, verdict)).await,
        CallbackStore::Durable(_)
    ));
}

async fn nothing_public(db: &impl ConnectionTrait, post: Uuid, author: Author) {
    assert!(
        CommittedImagePublication::read(db, author, post, 1)
            .await
            .unwrap()
            .is_none()
    );
    let work = work(db, post).await;
    let row = db
        .query_one_raw(sql(
            "SELECT p.state='media_pending_v1' AND p.published_at_ms IS NULL AS pending,
                EXISTS (SELECT 1 FROM precision_speed_community_topic_snapshots WHERE post_id=$1) AS snapshot,
                NOT EXISTS (SELECT 1 FROM precision_speed_community_topic_links WHERE post_id=$1) AS no_topics,
                NOT EXISTS (SELECT 1 FROM miniapp_media_review_attempts a
                    WHERE a.business_version=$2 AND a.published_at IS NOT NULL) AS no_marks,
                NOT EXISTS (SELECT 1 FROM miniapp_private_file_generations g
                    JOIN precision_speed_community_media_private_images i ON i.generation=g.id
                    WHERE i.work_id=$2 AND g.reference_id IS NOT NULL) AS no_refs,
                NOT EXISTS (SELECT 1 FROM precision_speed_community_image_publication_facts
                    WHERE post_id=$1) AS no_fact
             FROM precision_speed_community_text_posts p WHERE p.id=$1",
            [post.into(), work.into()],
        ))
        .await
        .unwrap()
        .unwrap();
    for field in [
        "pending",
        "snapshot",
        "no_topics",
        "no_marks",
        "no_refs",
        "no_fact",
    ] {
        assert!(row.try_get::<bool>("", field).unwrap(), "{field}");
    }
}

/// 失败版同样不得留下任何公开痕迹：无事实、无话题链接、无发布标记、无 F1 引用、零计数。
async fn never_public(db: &impl ConnectionTrait, post: Uuid, author: Author) {
    assert!(
        CommittedImagePublication::read(db, author, post, 1)
            .await
            .unwrap()
            .is_none()
    );
    let work = work(db, post).await;
    let row = db
        .query_one_raw(sql(
            "SELECT p.published_at_ms IS NULL AS unpublished, p.reply_count = 0 AS zero,
                NOT EXISTS (SELECT 1 FROM precision_speed_community_topic_links WHERE post_id=$1) AS no_topics,
                NOT EXISTS (SELECT 1 FROM miniapp_media_review_attempts a
                    WHERE a.business_version=$2 AND a.published_at IS NOT NULL) AS no_marks,
                NOT EXISTS (SELECT 1 FROM miniapp_media_review_attempts a
                    WHERE a.business_version=$2 AND a.revoked_at IS NULL) AS revoked,
                NOT EXISTS (SELECT 1 FROM miniapp_private_file_generations g
                    JOIN precision_speed_community_media_private_images i ON i.generation=g.id
                    WHERE i.work_id=$2 AND g.reference_id IS NOT NULL) AS no_refs
             FROM precision_speed_community_text_posts p WHERE p.id=$1",
            [post.into(), work.into()],
        ))
        .await
        .unwrap()
        .unwrap();
    for field in [
        "unpublished",
        "zero",
        "no_topics",
        "no_marks",
        "revoked",
        "no_refs",
    ] {
        assert!(row.try_get::<bool>("", field).unwrap(), "{field}");
    }
}

async fn published_at(db: &impl ConnectionTrait, post: Uuid) -> i64 {
    scalar(
        db,
        "SELECT published_at_ms FROM precision_speed_community_text_posts WHERE id=$1",
        [post.into()],
    )
    .await
}

async fn published_post(db: &impl ConnectionTrait, post: Uuid) -> bool {
    scalar(
        db,
        "SELECT state='published' FROM precision_speed_community_text_posts WHERE id=$1",
        [post.into()],
    )
    .await
}

#[tokio::test]
async fn exact_group_publication_and_independent_fact() {
    Scope::run(async |scope| {
        let db = scope.db();
        let observer = scope.reconnect().await?;
        let root = tempfile::tempdir().unwrap();
        let harness = Harness::boot(db, root.path()).await;
        let author = Author {
            app: app_id(),
            user: harness.actor.user_id(),
        };

        for (case, n) in [("one", 1), ("two", 2), ("nine", 9)] {
            let post = pending_post(&harness, case, n).await;
            assert_eq!(attempts(&observer, post).await.len(), n);
            nothing_public(&observer, post, author).await;
            claim_all(&harness, post, case, "pass").await;
            // R5 收件已提交，但末图尚未收敛：独立连接仍看不到任何公开。
            nothing_public(&observer, post, author).await;
            let submitted: i64 = scalar(
                &observer,
                "SELECT submitted_at_ms FROM precision_speed_community_text_posts WHERE id=$1",
                [post.into()],
            )
            .await;
            let fact = converge(db, harness.files, harness.app, post, 1)
                .await
                .unwrap();
            assert!(fact.occurred_at_ms + 1000 > submitted);
            assert_eq!(fact.occurred_at_ms % 1000, 0);
            assert_eq!(fact.author, author.user);
            assert_eq!(
                CommittedImagePublication::read(&observer, author, post, 1)
                    .await
                    .unwrap(),
                Some(CommittedImagePublication {
                    app: app_id(),
                    post,
                    revision: 1,
                    author: author.user,
                    occurred_at_ms: fact.occurred_at_ms,
                })
            );
            assert!(
                CommittedImagePublication::read(
                    &observer,
                    Author {
                        user: Uuid::from_u128(8),
                        ..author
                    },
                    post,
                    1
                )
                .await
                .unwrap()
                .is_none()
            );
            assert!(
                CommittedImagePublication::read(&observer, author, post, 2)
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                CommittedImagePublication::read_since(&observer, app_id(), 0, 16)
                    .await
                    .unwrap()
                    .iter()
                    .any(|row| row.post == post)
            );
            let work = work(&observer, post).await;
            assert_eq!(
                count(
                    &observer,
                    &format!(
                        "SELECT count(*) FROM miniapp_media_review_attempts
                         WHERE business_version='{work}' AND published_at IS NOT NULL"
                    )
                )
                .await,
                n as i64
            );
            assert_eq!(
                count(
                    &observer,
                    &format!(
                        "SELECT count(*) FROM precision_speed_community_media_private_images i
                         JOIN miniapp_private_file_generations g ON g.id=i.generation
                         WHERE i.work_id='{work}' AND g.reference_id IS NOT NULL"
                    )
                )
                .await,
                n as i64
            );
            assert_eq!(
                published_at(&observer, post).await.div_euclid(1000) * 1000,
                fact.occurred_at_ms
            );
            assert!(published_post(&observer, post).await);
            assert_eq!(
                count(
                    &observer,
                    &format!(
                        "SELECT count(*) FROM precision_speed_community_topic_links
                         WHERE post_id='{post}' AND published_at_ms={}",
                        published_at(&observer, post).await
                    )
                )
                .await,
                1
            );
            // 事实的业务时间向下取整到秒，且不晚于同一提交的公开时间。
            let published_at = published_at(&observer, post).await;
            assert!(fact.occurred_at_ms <= published_at);
            assert!(published_at - fact.occurred_at_ms < 1000);
            // 同版只收敛一次：已公开的当版不再进入，也不产生第二套事实。
            assert_eq!(
                converge(db, harness.files, harness.app, post, 1).await,
                Err(ClaimError::Rejected)
            );
            assert_eq!(
                count(
                    &observer,
                    &format!(
                        "SELECT count(*) FROM precision_speed_community_image_publication_facts
                         WHERE post_id='{post}'"
                    )
                )
                .await,
                1
            );
        }
        assert_eq!(
            count(
                &observer,
                "SELECT count(*) FROM precision_speed_community_image_publication_facts"
            )
            .await,
            3
        );
        // 已交付事实不可改写：后到的冲突不能倒转公开事件。
        assert!(
            observer
                .execute_unprepared(
                    "UPDATE precision_speed_community_image_publication_facts
                     SET occurred_at_ms=occurred_at_ms+1000"
                )
                .await
                .is_err()
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn refused_until_every_gate_passes_and_retire_is_one_transaction() {
    Scope::run(async |scope| {
        let db = scope.db();
        let observer = scope.reconnect().await?;
        let root = tempfile::tempdir().unwrap();
        let harness = Harness::boot(db, root.path()).await;
        let author = Author {
            app: app_id(),
            user: harness.actor.user_id(),
        };

        // 只领取、未全部判定通过：整组不得公开。
        let staged = pending_post(&harness, "staged", 2).await;
        for (index, (attempt, _, _)) in attempts(&observer, staged).await.iter().enumerate() {
            let claimed = claim::claim(
                db,
                harness.app,
                ClaimKey {
                    post: staged,
                    revision: 1,
                    attempt: *attempt,
                },
            )
            .await
            .unwrap();
            record_submission(
                db,
                *claimed.binding(),
                Submission::Accepted(TraceId::fixture(&format!("synthetic-staged-{index}"))),
            )
            .await
            .unwrap();
        }
        assert_eq!(
            converge(db, harness.files, harness.app, staged, 1).await,
            Err(ClaimError::Rejected)
        );
        nothing_public(&observer, staged, author).await;

        // 一张非通过：整组永不公开，也不改写已持久收件。
        let risky = pending_post(&harness, "risky", 2).await;
        claim_all(&harness, risky, "risky", "risky").await;
        assert_eq!(
            converge(db, harness.files, harness.app, risky, 1).await,
            Err(ClaimError::Rejected)
        );
        nothing_public(&observer, risky, author).await;
        assert_eq!(
            count(
                &observer,
                &format!(
                    "SELECT count(*) FROM miniapp_media_review_attempts
                     WHERE business_version='{}' AND verdict='risky'",
                    work(&observer, risky).await
                )
            )
            .await,
            2
        );

        // 全组忙：整笔退，目标行保留原状态。
        let busy = pending_post(&harness, "busy", 2).await;
        let busy_items = claim_all(&harness, busy, "busy", "pass").await;
        let hold = observer.begin().await.unwrap();
        hold.query_one_raw(sql(
            "SELECT 1 FROM miniapp_media_review_attempts WHERE attempt_id=$1 FOR UPDATE",
            [busy_items[1].0.into()],
        ))
        .await
        .unwrap()
        .unwrap();
        assert_eq!(
            converge(db, harness.files, harness.app, busy, 1).await,
            Err(ClaimError::Busy)
        );
        nothing_public(&observer, busy, author).await;
        hold.rollback().await.unwrap();

        // 精确 F1 未绑定界已过：不得借旧判定公开。
        let expired = pending_post(&harness, "expired", 1).await;
        claim_all(&harness, expired, "expired", "pass").await;
        let generation = attempts(&observer, expired).await[0].2;
        observer
            .execute_raw(sql(
                "WITH sample AS (
                     SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint-1000 AS at)
                 UPDATE miniapp_private_file_generations
                 SET unbound_until=sample.at, reap_at=sample.at FROM sample WHERE id=$1",
                [generation.into()],
            ))
            .await
            .unwrap();
        assert_eq!(
            converge(db, harness.files, harness.app, expired, 1).await,
            Err(ClaimError::Rejected)
        );
        nothing_public(&observer, expired, author).await;

        // 等 B2 目录锁跨过精确 F1 未绑定界：最终门在最后一个可等待锁之后复核，整笔拒绝。
        let late = pending_post(&harness, "late", 1).await;
        claim_all(&harness, late, "late", "pass").await;
        let generation = attempts(&observer, late).await[0].2;
        observer
            .execute_raw(sql(
                "WITH sample AS (
                     SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint+900 AS at)
                 UPDATE miniapp_private_file_generations
                 SET unbound_until=sample.at, reap_at=sample.at FROM sample WHERE id=$1",
                [generation.into()],
            ))
            .await
            .unwrap();
        let name: String = scalar(
            &observer,
            "SELECT reviewed_choices->0->>'key' FROM precision_speed_community_topic_snapshots
             WHERE post_id=$1",
            [late.into()],
        )
        .await;
        let blocker = scope.reconnect().await?;
        let held = blocker.begin().await.unwrap();
        held.execute_raw(sql(
            "INSERT INTO precision_speed_community_topic_names
                (app_id,id,normalized_name,display_name,public_post_count,last_published_at_ms)
             VALUES ($1,$2,$3,$4,0,NULL)",
            [
                app_id().as_uuid().into(),
                Uuid::new_v4().into(),
                name.into(),
                "合成话题".into(),
            ],
        ))
        .await
        .unwrap();
        let (late_result, blocked) = tokio::join!(
            converge(db, harness.files, harness.app, late, 1),
            async {
                let mut blocked: i64 = 0;
                for _ in 0..600 {
                    blocked = scalar(
                        &blocker,
                        "SELECT count(*) FROM pg_stat_activity
                         WHERE cardinality(pg_blocking_pids(pid))>0
                           AND query LIKE 'INSERT INTO precision_speed_community_topic_names%'",
                        [],
                    )
                    .await;
                    if blocked > 0 {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                tokio::time::sleep(Duration::from_millis(950)).await;
                held.rollback().await.unwrap();
                blocked
            }
        );
        // 收敛确实在目录 upsert 上等锁，等锁跨过 F1 界后只由最终门拒绝。
        assert!(blocked > 0, "收敛未阻塞在 B2 目录锁上");
        assert_eq!(late_result, Err(ClaimError::Rejected));
        nothing_public(&observer, late, author).await;

        // 唯一事实键已由同帖另一次收敛占用：真实延迟约束在提交时失败，整笔回滚。
        let commit = pending_post(&harness, "commit", 1).await;
        claim_all(&harness, commit, "commit", "pass").await;
        observer
            .execute_unprepared(
                "CREATE TABLE publication_commit_parent (id int PRIMARY KEY);
                 CREATE TABLE publication_commit_gate (
                     id int REFERENCES publication_commit_parent DEFERRABLE INITIALLY DEFERRED);
                 CREATE FUNCTION refuse_publication_commit() RETURNS trigger LANGUAGE plpgsql
                     AS $$ BEGIN INSERT INTO publication_commit_gate VALUES (1); RETURN NEW; END $$;
                 CREATE CONSTRAINT TRIGGER refuse_publication_commit
                     AFTER INSERT ON precision_speed_community_image_publication_facts
                     DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
                     EXECUTE FUNCTION refuse_publication_commit()",
            )
            .await
            .unwrap();
        assert_eq!(
            converge(db, harness.files, harness.app, commit, 1).await,
            Err(ClaimError::CommitUnconfirmed)
        );
        nothing_public(&observer, commit, author).await;
        observer
            .execute_unprepared(
                "DROP TRIGGER refuse_publication_commit
                     ON precision_speed_community_image_publication_facts;
                 DROP FUNCTION refuse_publication_commit();
                 DROP TABLE publication_commit_gate;
                 DROP TABLE publication_commit_parent",
            )
            .await
            .unwrap();

        // 变版/删除：同一事务先精确撤旧候选与图权、按原版撤挂并清快照，再推进版本。
        let work = work(&observer, commit).await;
        let tx = db.begin().await.unwrap();
        let row = Post::lock(&tx, app_id(), commit).await.unwrap();
        retire_in(&tx, author, &row)
            .await
            .map_err(|_| loco_rs::Error::string("撤旧候选失败"))?;
        let mut change: crate::models::precision_speed_community_text_posts::ActiveModel =
            row.into();
        change.state = Set("deleted".into());
        change.revision = Set(2);
        change.removed_at_ms = Set(Some(i64::try_from(unix_ms()).unwrap()));
        change.update(&tx).await?;
        tx.commit().await?;
        assert_eq!(
            count(
                &observer,
                &format!(
                    "SELECT count(*) FROM precision_speed_community_media_admissions WHERE post_id='{commit}'"
                )
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &observer,
                &format!(
                    "SELECT count(*) FROM miniapp_media_review_attempts
                     WHERE business_version='{work}' AND revoked_at IS NULL"
                )
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &observer,
                &format!(
                    "SELECT count(*) FROM precision_speed_community_topic_snapshots WHERE post_id='{commit}'"
                )
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &observer,
                &format!(
                    "SELECT count(*) FROM precision_speed_community_text_posts
                     WHERE id='{commit}' AND state='deleted' AND revision=2"
                )
            )
            .await,
            1
        );
        assert!(
            CommittedImagePublication::read(&observer, author, commit, 1)
                .await
                .unwrap()
                .is_none()
        );

        // 原会话撤销之后同人另一活会话也没有资格：末尾单独验证，避免影响前面的用例。
        let revoked = pending_post(&harness, "revoked", 1).await;
        claim_all(&harness, revoked, "revoked", "pass").await;
        assert!(
            crate::models::miniapp_sessions::Model::revoke_active(
                &observer,
                app_id(),
                Sha256::digest(b"publication-author").into()
            )
            .await
            .unwrap()
        );
        assert_eq!(
            converge(db, harness.files, harness.app, revoked, 1).await,
            Err(ClaimError::Rejected)
        );
        nothing_public(&observer, revoked, author).await;
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn claimed_variant_bytes_stop_with_that_claim() {
    Scope::run(async |scope| {
        let db = scope.db();
        let observer = scope.reconnect().await?;
        let root = tempfile::tempdir().unwrap();
        let harness = Harness::boot(db, root.path()).await;
        let author = Author {
            app: app_id(),
            user: harness.actor.user_id(),
        };
        let post = pending_post(&harness, "read", 2).await;
        let items = attempts(&observer, post).await;
        let claimed = claim::claim(
            db,
            harness.app,
            ClaimKey {
                post,
                revision: 1,
                attempt: items[0].0,
            },
        )
        .await
        .unwrap();
        let session = claimed.original_session();

        // 领取后按原会话读净化变体：读出的是净化对象，摘要与长度须与精确保存一致。
        match claimed.read_variant(&observer, harness.files, false).await {
            ReviewVariant::Bytes(bytes, kind) => {
                assert_eq!(kind, "image/jpeg");
                assert_eq!(
                    Sha256::digest(&bytes).to_vec(),
                    claimed.binding().digest.to_vec()
                );
                assert_eq!(
                    i64::try_from(bytes.len()).unwrap(),
                    i64::from(
                        scalar::<i32>(
                            &observer,
                            "SELECT image_bytes FROM miniapp_media_review_attempts
                             WHERE attempt_id=$1",
                            [items[0].0.into()],
                        )
                        .await
                    )
                );
            }
            other => panic!(
                "领取后应能读净化完整图：{}",
                match other {
                    ReviewVariant::Missing => "missing",
                    ReviewVariant::Unavailable => "unavailable",
                    ReviewVariant::Bytes(..) => "bytes",
                }
            ),
        }
        match claimed.read_variant(&observer, harness.files, true).await {
            ReviewVariant::Bytes(bytes, kind) => {
                assert_eq!(kind, "image/jpeg");
                assert!(!bytes.is_empty());
            }
            _ => panic!("领取后应能读净化缩略图"),
        }
        // 错槽/错代次：精确槽与代次必须同时匹配，否则回空。
        let mut wrong = *claimed.binding();
        wrong.generation = items[1].2;
        assert!(matches!(
            read_claimed_variant(&observer, harness.files, wrong, session, false).await,
            ReviewVariant::Missing
        ));
        let mut wrong = *claimed.binding();
        wrong.slot = items[1].1;
        assert!(matches!(
            read_claimed_variant(&observer, harness.files, wrong, session, false).await,
            ReviewVariant::Missing
        ));
        // 非社区用途与其它会话都不借用这个读口。
        let mut wrong = *claimed.binding();
        wrong.purpose = Purpose::Avatar;
        assert!(matches!(
            read_claimed_variant(&observer, harness.files, wrong, session, false).await,
            ReviewVariant::Missing
        ));
        assert!(matches!(
            read_claimed_variant(
                &observer,
                harness.files,
                *claimed.binding(),
                session + 1,
                false
            )
            .await,
            ReviewVariant::Missing
        ));

        // 同版走完公开：F1 代次改由稳定引用承载，证据读口随之不可用。
        let published = pending_post(&harness, "published", 2).await;
        let published_items = claim_all(&harness, published, "published", "pass").await;
        let bound = converge(db, harness.files, harness.app, published, 1)
            .await
            .unwrap();
        assert_eq!(bound.revision, 1);
        assert_eq!(bound.author, author.user);
        assert!(published_post(&observer, published).await);
        let sibling_claimed = claim::claim(
            db,
            harness.app,
            ClaimKey {
                post: published,
                revision: 1,
                attempt: published_items[0].0,
            },
        )
        .await;
        assert!(sibling_claimed.is_err(), "已公开的当版不再交出内部能力");
        // 公开后的原图靠稳定引用服务，不再是未绑定的证据读口。
        let sealed =
            read_claimed_variant(&observer, harness.files, *claimed.binding(), session, false)
                .await;
        assert!(matches!(sealed, ReviewVariant::Bytes(_, _)));

        // 原会话撤销：失权即空 `404`，不重定向、不缓存。
        assert!(
            crate::models::miniapp_sessions::Model::revoke_active(
                &observer,
                app_id(),
                Sha256::digest(b"publication-author").into()
            )
            .await
            .unwrap()
        );
        assert!(matches!(
            claimed.read_variant(&observer, harness.files, false).await,
            ReviewVariant::Missing
        ));
        Ok(())
    })
    .await
    .unwrap();
}

/// 待审版对他人等同不存在、作者能看到该版自己的清单；驱动者按持久结果收敛公开或整版失败。
#[tokio::test]
async fn pending_projection_and_driver_settle_whole_group() {
    Scope::run(async |scope| {
        let db = scope.db();
        let observer = scope.reconnect().await?;
        let root = tempfile::tempdir().unwrap();
        let harness = Harness::boot(db, root.path()).await;
        let author = Author {
            app: app_id(),
            user: harness.actor.user_id(),
        };
        let guest = Viewer {
            app: app_id(),
            user: None,
        };
        let advance = || async { driver::advance(db, harness.files, harness.app, 8).await };

        // 两张图按提交顺序持久化：受理后本人看到待审版自己的清单，他人与游客看不到这个版本。
        let post = pending_post(&harness, "driver-two", 2).await;
        let submitted: Vec<Uuid> = attempts(&observer, post)
            .await
            .iter()
            .map(|(_, slot, _)| *slot)
            .collect();
        let owner = Post::owner_post(&observer, author, post).await.unwrap();
        assert_eq!(owner.summary.state, PostState::Pending);
        assert_eq!(
            owner.content.as_ref().unwrap().image_ids.clone().unwrap(),
            submitted.iter().map(Uuid::to_string).collect::<Vec<_>>(),
            "作者的清单就是提交顺序，不重排"
        );
        assert_eq!(owner.summary.post_id, post.to_string());
        assert_eq!(
            Post::find(&observer, app_id(), post)
                .await
                .unwrap()
                .require_public(),
            Err(Error::NotFound)
        );
        assert!(matches!(
            topic_reads::detail_with_topics(&observer, guest, post).await,
            Err(topic_reads::PublicReadError::Post(Error::NotFound))
        ));
        let feed = topic_reads::feed_with_topics(
            &observer,
            guest,
            None,
            i64::try_from(unix_ms()).unwrap(),
            20,
            None,
        )
        .await
        .unwrap();
        assert!(feed.items.iter().all(|item| item.post.post_id != post.to_string()));
        assert_eq!(
            count(
                &observer,
                &format!(
                    "SELECT count(*) FROM precision_speed_community_topic_names
                     WHERE public_post_count <> 0 AND id IN (
                        SELECT topic_id FROM precision_speed_community_topic_links WHERE post_id='{post}')
                "
                )
            )
            .await,
            0
        );
        nothing_public(&observer, post, author).await;
        assert_eq!(
            advance().await.unwrap(),
            Outcome {
                waiting: 1,
                ..Outcome::default()
            },
            "还没领取的图没有结论，驱动者不得收敛也不得失败"
        );

        // 一过一拒：整版 rejected，issues 指向被拒图的位置，已通过的图不公开。
        let items = attempts(&observer, post).await;
        claim_each(&harness, post, "driver", &items).await;
        verdict_at(&harness, "driver", 0, "pass").await;
        verdict_at(&harness, "driver", 1, "risky").await;
        assert_eq!(
            advance().await.unwrap(),
            Outcome {
                failed: 1,
                ..Outcome::default()
            }
        );
        let rejected = Post::owner_post(&observer, author, post).await.unwrap();
        assert_eq!(rejected.summary.state, PostState::Rejected);
        let content = rejected.content.unwrap();
        assert_eq!(
            content.issues.unwrap(),
            vec![crate::miniapps::precision_speed::community::policy::LocatedIssue {
                field: crate::miniapps::precision_speed::community::policy::Field::ImageIds,
                reason: crate::miniapps::precision_speed::community::policy::Reason::Rejected,
                index: Some(1),
            }]
        );
        assert_eq!(
            content.image_ids.unwrap(),
            submitted.iter().map(Uuid::to_string).collect::<Vec<_>>(),
            "失败版仍给作者该版自己的清单"
        );
        never_public(&observer, post, author).await;
        // 已撤权的尝试不再被晚到的通过结果推进，也不能被单独收敛。
        assert_eq!(
            converge(db, harness.files, harness.app, post, 1).await,
            Err(ClaimError::Rejected)
        );

        // 全组通过：驱动者一次收敛公开，三种读者读到同一份计数、封面与有序清单。
        let published = pending_post(&harness, "driver-pass", 2).await;
        let two: Vec<Uuid> = attempts(&observer, published)
            .await
            .iter()
            .map(|(_, slot, _)| *slot)
            .collect();
        claim_all(&harness, published, "driver-pass", "pass").await;
        assert_eq!(
            advance().await.unwrap(),
            Outcome {
                converged: 1,
                ..Outcome::default()
            }
        );
        let detail = topic_reads::detail_with_topics(&observer, guest, published)
            .await
            .unwrap();
        assert_eq!(detail.post.image_count, 2);
        assert_eq!(detail.post.cover_image_id, Some(two[0].to_string()));
        assert_eq!(
            detail.image_ids,
            two.iter().map(Uuid::to_string).collect::<Vec<_>>()
        );
        let peer = Viewer {
            app: app_id(),
            user: Some(Uuid::from_u128(7)),
        };
        let same = topic_reads::detail_with_topics(&observer, peer, published)
            .await
            .unwrap();
        assert_eq!(same.image_ids, detail.image_ids);
        assert_eq!(same.post.image_count, detail.post.image_count);
        assert!(same.post.mine.is_none(), "他人看到的不是 mine 视图");
        let mine = topic_reads::detail_with_topics(&observer, author.into(), published)
            .await
            .unwrap();
        assert_eq!(mine.post.mine, Some(true));
        assert_eq!(
            Post::owner_post(&observer, author, published)
                .await
                .unwrap()
                .summary
                .state,
            PostState::Published
        );
        assert_eq!(
            advance().await.unwrap(),
            Outcome::default(),
            "已公开版不再进入扫描"
        );

        // 整版业务截止已过而仍无结论：整版 reviewUnavailable，不部分公开。
        let expired = pending_post(&harness, "driver-expiry", 1).await;
        let expired_ids: Vec<Uuid> = attempts(&observer, expired)
            .await
            .iter()
            .map(|(_, slot, _)| *slot)
            .collect();
        observer
            .execute_unprepared(&format!(
                "UPDATE precision_speed_community_media_admissions SET deadline_ms=1 WHERE post_id='{expired}'"
            ))
            .await
            .unwrap();
        assert_eq!(
            advance().await.unwrap(),
            Outcome {
                failed: 1,
                ..Outcome::default()
            }
        );
        let unavailable = Post::owner_post(&observer, author, expired).await.unwrap();
        assert_eq!(unavailable.summary.state, PostState::ReviewUnavailable);
        let content = unavailable.content.unwrap();
        assert_eq!(
            content.issues.unwrap()[0].reason,
            crate::miniapps::precision_speed::community::policy::Reason::Unavailable
        );
        assert_eq!(
            content.image_ids.unwrap(),
            expired_ids.iter().map(Uuid::to_string).collect::<Vec<_>>()
        );
        never_public(&observer, expired, author).await;

        // 待审版可被作者删除：同事务撤精确尝试、按引用释放 F1、解链接并清快照，不留假公开。
        let deleted = pending_post(&harness, "driver-delete", 1).await;
        let work = work(&observer, deleted).await;
        assert!(
            harness
                .writes()
                .remove_topic_post(
                    action("delete-pending"),
                    deleted,
                    1,
                    false,
                )
                .await
                .unwrap()
                .removed
        );
        assert_eq!(
            count(
                &observer,
                &format!(
                    "SELECT count(*) FROM miniapp_media_review_attempts
                     WHERE business_version='{work}' AND revoked_at IS NULL"
                )
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &observer,
                &format!(
                    "SELECT count(*) FROM precision_speed_community_media_admissions WHERE post_id='{deleted}'"
                )
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &observer,
                &format!(
                    "SELECT count(*) FROM precision_speed_community_topic_snapshots WHERE post_id='{deleted}'"
                )
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &observer,
                &format!(
                    "SELECT count(*) FROM miniapp_private_file_generations g
                     JOIN precision_speed_community_media_private_images i ON i.generation=g.id
                     WHERE i.work_id='{work}' AND g.reference_id IS NOT NULL"
                )
            )
            .await,
            0
        );
        assert!(matches!(
            Post::owner_post(&observer, author, deleted).await,
            Err(Error::NotFound)
        ));
        Ok(())
    })
    .await
    .unwrap();
}

/// 释放单张已绑定配图：只释放引用与该图在当版清单中的位置，帖子与其余配图不动。
#[tokio::test]
async fn release_frees_one_bound_image_without_deleting_the_post() {
    Scope::run(async |scope| {
        let db = scope.db();
        let observer = scope.reconnect().await?;
        let root = tempfile::tempdir().unwrap();
        let harness = Harness::boot(db, root.path()).await;
        let author = Author {
            app: app_id(),
            user: harness.actor.user_id(),
        };
        let post = pending_post(&harness, "release", 2).await;
        claim_all(&harness, post, "release", "pass").await;
        converge(db, harness.files, harness.app, post, 1)
            .await
            .unwrap();
        assert!(published_post(&observer, post).await);

        let images = version_slots(&observer, post).await;
        assert_eq!(images.len(), 2, "公开当版有两张图");
        let target = images[0];
        let keep = images[1];

        // 本人释放第一张：回执就是这张图本身。
        let released = harness
            .writes()
            .release_image(&harness.env, &action("release-one"), target)
            .await
            .unwrap();
        assert_eq!(released, target);
        // 同一动作键重放同一份回执，不第二次改动业务事实。
        assert_eq!(
            harness
                .writes()
                .release_image(&harness.env, &action("release-one"), target)
                .await
                .unwrap(),
            target
        );
        // 换新动作键而该图已无绑定可释放：按不存在处理，不暴露它曾经存在。
        assert!(matches!(
            harness
                .writes()
                .release_image(&harness.env, &action("release-again"), target)
                .await,
            Err(Error::NotFound)
        ));
        // 非本人释放同一张图同样 NotFound（另一个同应用主体）。
        let other = other_author(&harness, db).await;
        assert!(matches!(
            other
                .writes()
                .release_image(&harness.env, &action("release-other"), keep)
                .await,
            Err(Error::NotFound)
        ));
        // 未知标识 NotFound。
        assert!(matches!(
            harness
                .writes()
                .release_image(&harness.env, &action("release-unknown"), Uuid::new_v4())
                .await,
            Err(Error::NotFound)
        ));

        // 帖子还在、仍是公开版，读投影只剩另一张图。
        assert!(published_post(&observer, post).await);
        assert_eq!(version_slots(&observer, post).await, vec![keep]);
        // 释放掉的那一代次留下了「引用已释放」这一持久事实；留下的那张仍绑着引用。
        assert_eq!(
            count(
                &observer,
                &format!(
                    "SELECT count(*) FROM miniapp_private_file_generations g
                     WHERE g.slot_id='{target}' AND g.reference_released_at IS NOT NULL"
                )
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &observer,
                &format!(
                    "SELECT count(*) FROM miniapp_private_file_generations g
                     WHERE g.slot_id='{keep}' AND g.reference_id IS NOT NULL
                       AND g.reference_released_at IS NULL"
                )
            )
            .await,
            1
        );
        // 预留槽转成已关闭：不再占草稿配额，也不再当可复用就绪代次。
        assert_eq!(
            count(
                &observer,
                &format!(
                    "SELECT count(*) FROM precision_speed_community_media_reservations
                     WHERE id='{target}' AND closed AND NOT occupied"
                )
            )
            .await,
            1
        );
        // 有序清单本身不能被改：它是审核组证据，释放只靠代次的引用释放退出投影。
        assert_eq!(
            count(
                &observer,
                &format!(
                    "SELECT count(*) FROM precision_speed_community_media_private_images
                     WHERE slot_id='{target}'"
                )
            )
            .await,
            1
        );
        assert!(
            Post::owner_post(&observer, author, post).await.is_ok(),
            "释放不删帖：本人仍能读到该帖"
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 当版有序配图槽：读投影与释放都认这一份清单。
async fn version_slots(db: &impl ConnectionTrait, post: Uuid) -> Vec<Uuid> {
    db.query_all_raw(sql(
        "SELECT i.slot_id FROM precision_speed_community_media_admissions a
         JOIN precision_speed_community_media_private_images i USING (work_id)
         JOIN miniapp_private_file_generations g ON g.id = i.generation
         WHERE a.post_id=$1 AND a.approved AND i.approved
           AND g.reference_released_at IS NULL
         ORDER BY i.position",
        [post.into()],
    ))
    .await
    .unwrap()
    .into_iter()
    .map(|row| row.try_get("", "slot_id").unwrap())
    .collect()
}

/// 同应用另一个主体：用来断言「不是你的」与「不存在」同一出口。
async fn other_author<'a>(harness: &'a Harness<'a>, db: &'a DatabaseConnection) -> Owner<'a> {
    Session::issue(
        db,
        app_id(),
        "synthetic-open-id-release-other",
        Sha256::digest(b"release-other-author").into(),
    )
    .await
    .unwrap();
    Owner {
        harness,
        actor: harness
            .app
            .authenticate(db, "release-other-author")
            .await
            .unwrap(),
    }
}

struct Owner<'a> {
    harness: &'a Harness<'a>,
    actor: Authenticated,
}

impl Owner<'_> {
    fn writes(&self) -> Writes<'_> {
        Writes {
            db: self.harness.db,
            community: self.harness.community,
            app: self.harness.app,
            session: self.actor,
            results: results(),
        }
    }
}
