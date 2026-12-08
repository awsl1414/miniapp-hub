use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::body::Bytes;
use loco_rs::{
    app::AppContext,
    config::{Config, LocalStorageConfig, StorageConfig},
    environment::Environment,
    storage::create_storage_provider,
};
use sea_orm::{ConnectionTrait, DbBackend, Statement};
use sha2::{Digest, Sha256};

use super::*;
use crate::{
    integrations::{
        storage::local::PrivateLocalObjects,
        wechat::{
            CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
            WechatCredentials,
        },
    },
    models::miniapp_sessions::Model as Session,
    phone_db_fixture::Scope,
    platform::{applications::AppId, auth::Dependencies, settings::PlatformSettings},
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

/// 这些用例不携带附件：附件意图固定为「本版没有附件」。
fn no_attachment() -> crate::miniapps::precision_speed::community::posts::attachment::Change {
    crate::miniapps::precision_speed::community::posts::attachment::Change::Clear
}

struct Review;

#[async_trait::async_trait]
impl crate::platform::content_safety::text::TextSafety for Review {
    async fn check(
        &self,
        _: &DatabaseConnection,
        _: &EnabledApp,
        _: &Authenticated,
        _: crate::platform::content_safety::text::TextScene,
        candidate: &str,
        _: tokio::time::Instant,
    ) -> crate::platform::content_safety::text::TextVerdict {
        use crate::platform::content_safety::text::TextVerdict;
        match candidate {
            "合成拒绝" => TextVerdict::Rejected,
            "合成不可用" => TextVerdict::Unavailable,
            _ => TextVerdict::Pass,
        }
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
        panic!("预留不能调用微信")
    }
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis()
        .try_into()
        .unwrap()
}
fn action(key: &str) -> Action {
    Action::for_test(key)
}

async fn count(db: &DatabaseConnection, query: &str) -> i64 {
    db.query_one_raw(Statement::from_string(DbBackend::Postgres, query))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

#[tokio::test]
async fn original_order_empty_replacement_and_concurrent_ninth() {
    Scope::run(async |scope| {
        let db = scope.db();
        let observer = scope.reconnect().await?;
        let app_id = AppId::new(Uuid::new_v4()).unwrap();
        db.execute_raw(sql("INSERT INTO miniapp_applications VALUES ($1,'alpha','wx-synthetic')", [app_id.as_uuid().into()])).await?;
        let mut config = Config::new(&Environment::Test).unwrap();
        let dir = tempfile::tempdir().unwrap();
        config.storage = StorageConfig::Local(LocalStorageConfig { path: Some(dir.path().to_str().unwrap().into()) });
        config.settings = Some(serde_json::json!({"platform":{"apps":[{"key":"alpha","id":app_id.as_uuid(),"enabled":true,"wechat":{"app_id":"wx-synthetic","secret_env":"FIXTURE"}}]}}));
        let settings = PlatformSettings::parse(&config).unwrap();
        let deps = Dependencies { secrets: Arc::new(NoWechat), exchange: Arc::new(NoWechat), unix_millis: Arc::new(unix_ms) };
        let sessions = Sessions::prepare(&settings.enabled,Duration::from_millis(5),Some(&deps),&NoWechat,None).unwrap();
        let app = sessions.resolve("alpha").unwrap();
        let actor = |token: &'static str| async move {
            Session::issue(db,app_id,"synthetic",Sha256::digest(token).into()).await.unwrap();
            app.authenticate(db,token).await.unwrap()
        };
        let original = actor("original-fixture").await;
        let second = actor("second-fixture").await;
        let storage = create_storage_provider(&config).unwrap();
        let ctx = AppContext::builder(Environment::Test,db.clone(),config).storage(Arc::new(storage)).build();
        let files = PrivateFiles::new(db.clone(),PrivateLocalObjects::from_context(&ctx).unwrap());
        let env = FileEnv { ctx: &ctx, files: &files, sessions: &sessions, key: "alpha" };
        let community = Community::new(Arc::new(unix_ms),Some(Arc::new(Review)),Duration::from_secs(1));
        let writes = Writes { db, community:&community, app, session:original, results: results() };
        let wrong = Writes { session:second, results: results(), ..writes };
        let source = DraftSource { draft:"fixture",expected_revision:None };
        let batch = action("original-batch");
        assert!(matches!(writes.reserve_images(&env,source,&batch,Intent::Confirm,&[]).await,Ok(Reservations::Ready(r)) if r.is_empty()));
        assert_eq!(count(&observer,"SELECT count(*) FROM precision_speed_community_text_receipts").await,0);
        let names: Vec<_> = (0..8).rev().map(|i| format!("local-{i}")).collect();
        let inputs: Vec<_> = names.iter().map(|name| ImageInput::new(name,65536,"image/jpeg",None).unwrap()).collect();
        assert!(matches!(writes.reserve_images(&env,source,&batch,Intent::Verify,&inputs).await,Ok(Reservations::Absent)));
        let Reservations::First(forms) = writes.reserve_images(&env,source,&batch,Intent::Confirm,&inputs).await.unwrap() else { panic!("期待原表单") };
        assert_eq!(forms.iter().map(|(local,_)| local).collect::<Vec<_>>(),names.iter().collect::<Vec<_>>());
        // 别的会话复用别人的回执：内部不变量不符（HTTP 层落 422 + `field:"input"`）。
        assert!(matches!(wrong.reserve_images(&env,source,&batch,Intent::Verify,&inputs).await,Err(Error::Conflict)));
        let one = [ImageInput::new("ninth-a",65536,"image/jpeg",None).unwrap()];
        let two = [ImageInput::new("ninth-b",65536,"image/jpeg",None).unwrap()];
        let (a_action,b_action) = (action("ninth-a"),action("ninth-b"));
        let (a,b) = tokio::join!(writes.reserve_images(&env,source,&a_action,Intent::Confirm,&one),writes.reserve_images(&env,source,&b_action,Intent::Confirm,&two));
        // 并发第九张：一个成功，另一个按 `images` 的 length 整批拒绝。
        let overflow = |result: &Result<Reservations>| {
            matches!(result, Err(Error::Issues(issues)) if issues.len()==1
                && issues[0].field == crate::miniapps::precision_speed::community::policy::Field::Images
                && issues[0].reason == crate::miniapps::precision_speed::community::policy::Reason::Length)
        };
        assert!(
            (matches!(&a, Ok(Reservations::First(_))) && overflow(&b))
                || (overflow(&a) && matches!(&b, Ok(Reservations::First(_)))),
            "并发第九张必须一侧成功、一侧整批拒绝"
        );
        assert_eq!(count(&observer,"SELECT count(*) FROM miniapp_private_files").await,9);
        let form = &forms[0].1;
        let admitted = files.admit_form(app_id,form.slot.id,form.upload_grant.as_bytes()).await.unwrap();
        let cancel = action("cancel-one");
        assert_eq!(writes.cancel_images(&env,source,&cancel,Intent::Confirm,&[form.slot.id]).await.unwrap(),Some(vec![form.slot.id]));
        assert!(files.stage_form(admitted,Bytes::from_static(b"unused")).await.is_err());
        assert!(files.admit_form(app_id,form.slot.id,form.upload_grant.as_bytes()).await.is_err());
        assert_eq!(writes.cancel_images(&env,source,&cancel,Intent::Verify,&[form.slot.id]).await.unwrap(),Some(vec![form.slot.id]));
        let next = [ImageInput::new(&forms[0].0,65536,"image/jpeg",Some(form.slot.id)).unwrap()];
        assert!(matches!(writes.reserve_images(&env,source,&action("replace"),Intent::Confirm,&next).await,Ok(Reservations::First(_))));
        // 批内已满 9 个在用槽：再次预留按 `images` 的 length 整批拒绝，而不是冒充状态冲突。
        assert!(matches!(writes.reserve_images(&env,source,&action("replace-again"),Intent::Confirm,&next).await,
            Err(Error::Issues(ref issues)) if issues.len()==1
                && issues[0].field == crate::miniapps::precision_speed::community::policy::Field::Images
                && issues[0].reason == crate::miniapps::precision_speed::community::policy::Reason::Length));
        // 原批次已含关闭槽：整单落 `409 upload_expired`，不再冒充「可重放」。
        assert!(matches!(writes.reserve_images(&env,source,&batch,Intent::Verify,&inputs).await,Ok(Reservations::Expired(slots)) if slots[0].id == form.slot.id && slots[0].state == SlotState::Closed && slots[1].local == names[1] && slots[1].state == SlotState::Unsealed));
        assert_eq!(count(&observer,"SELECT count(*) FROM miniapp_media_review_attempts").await,0);
        assert_eq!(count(&observer,"SELECT count(*) FROM precision_speed_community_text_posts").await,0);
        assert_eq!(count(&observer,"SELECT count(*) FROM precision_speed_community_text_receipts WHERE result::text LIKE '%uploadGrant%'").await,0);

        use crate::miniapps::precision_speed::community::posts::submission::Category;
        use crate::miniapps::precision_speed::community::workflow::{admission::{Accepted, Images},topics::{TopicError, TopicSubmission}};
        let selections = [crate::miniapps::precision_speed::community::topics::SelectionInput::Name("合成话题")];
        let submit = |name: &str, body: &str| TopicSubmission::First(Draft::new(name.into(),Category::NetworkExperience,"合成标题",body).unwrap(),if name=="two" {&selections} else {&[]});
        let mut claims = Vec::new();
        for (draft_key, body) in [("pass","合成通过"),("reject","合成拒绝"),("nine","九张合成图"),("unavailable","合成不可用"),("two","两张合成图")] {
            let source = DraftSource { draft:draft_key, expected_revision:None };
            let slots: Vec<_> = (0..match draft_key { "nine"=>9, "two"=>2, _=>1 }).map(|i| format!("{i}")).collect();
            let inputs: Vec<_> = slots.iter().map(|id| ImageInput::new(id,65536,"image/jpeg",None).unwrap()).collect();
            let original = action(draft_key);
            let Reservations::First(forms) = writes.reserve_images(&env,source,&original,Intent::Confirm,&inputs).await.unwrap() else { panic!("期待表单") };
            let mut ids = Vec::new();
            for (_,form) in &forms {
                let admitted = files.admit_form(app_id,form.slot.id,form.upload_grant.as_bytes()).await.unwrap();
                files.stage_form(admitted,Bytes::from_static(JPEG)).await.unwrap();
                writes.complete_image(&env,source,form.slot.id).await.unwrap();
                ids.push(form.slot.id);
            }
            ids.reverse();
            assert!(matches!(writes.reserve_images(&env,source,&original,Intent::Verify,&inputs).await,Ok(Reservations::Ready(slots)) if slots.iter().all(|s| matches!(s.state,SlotState::Ready(_)))));
            let images = Some(Images {env:&env,ids:&ids});
            // 异主槽不泄漏存在性：按位置回 `422 invalid_input`，不是隐藏式 404。
            let Err(TopicError::Domain(Error::Issues(issues))) = wrong.submit_with_images(action("wrong-writer"),submit(draft_key,body),images,&no_attachment()).await else { panic!("异主槽应当按 imageIds 拒绝") };
            assert!(!issues.is_empty());
            assert!(issues.iter().all(|issue| matches!(issue.field, crate::miniapps::precision_speed::community::policy::Field::ImageIds) && matches!(issue.reason, crate::miniapps::precision_speed::community::policy::Reason::Invalid) && issue.index.is_some_and(|index| index < ids.len())));
            if draft_key == "nine" {
                db.execute_unprepared("CREATE FUNCTION refuse_ninth() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF (SELECT count(*) FROM miniapp_media_review_attempts WHERE business_version=NEW.business_version)>=8 THEN RAISE EXCEPTION 'synthetic stage failure'; END IF; RETURN NEW; END $$; CREATE TRIGGER refuse_ninth BEFORE INSERT ON miniapp_media_review_attempts FOR EACH ROW EXECUTE FUNCTION refuse_ninth();").await?;
                assert!(matches!(writes.submit_with_images(action("fail-ninth"),submit(draft_key,body),images,&no_attachment()).await,Err(TopicError::Domain(Error::Storage))));
                assert_eq!(count(&observer,"SELECT count(*) FROM precision_speed_community_text_posts WHERE draft_id='nine'").await,0);
                assert_eq!(count(&observer,"SELECT count(*) FROM precision_speed_community_media_reservations WHERE draft_id='nine' AND occupied").await,0);
                assert_eq!(count(&observer,"SELECT count(*) FROM miniapp_media_review_attempts").await,1);
                db.execute_unprepared(&format!("DROP TRIGGER refuse_ninth ON miniapp_media_review_attempts; DROP FUNCTION refuse_ninth(); ALTER TABLE precision_speed_community_text_receipts ADD CHECK (action_key <> '{}');", crate::miniapps::precision_speed::community::receipts::test_key("fail-receipt"))).await?;
                assert!(matches!(writes.submit_with_images(action("fail-receipt"),submit(draft_key,body),images,&no_attachment()).await,Err(TopicError::Domain(Error::Storage))));
                assert_eq!(count(&observer,"SELECT count(*) FROM miniapp_media_review_attempts").await,1);
                assert_eq!(count(&observer,"SELECT count(*) FROM precision_speed_community_text_posts WHERE draft_id='nine'").await,0);
                db.execute_unprepared(&format!("CREATE FUNCTION fail_media_commit() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.action_key='{}' THEN RAISE EXCEPTION 'synthetic deferred receipt failure'; END IF; RETURN NEW; END $$; CREATE CONSTRAINT TRIGGER fail_media_commit AFTER INSERT ON precision_speed_community_text_receipts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION fail_media_commit();", crate::miniapps::precision_speed::community::receipts::test_key("fail-commit"))).await?;
                assert!(matches!(writes.submit_with_images(action("fail-commit"),submit(draft_key,body),images,&no_attachment()).await,Err(TopicError::Domain(Error::Storage))));
                assert_eq!(count(&observer,"SELECT count(*) FROM miniapp_media_review_attempts").await,1);
                assert_eq!(count(&observer,&format!("SELECT count(*) FROM precision_speed_community_text_receipts WHERE action_key='{}'", crate::miniapps::precision_speed::community::receipts::test_key("fail-commit"))).await,0);
                assert_eq!(count(&observer,"SELECT count(*) FROM precision_speed_community_text_posts WHERE draft_id='nine'").await,0);
            }
            let confirm = action(draft_key);
            let replay = action(draft_key);
            let result = writes.submit_with_images(confirm,submit(draft_key,body),images,&no_attachment()).await;
            if matches!(draft_key,"pass"|"nine"|"two") {
                let Ok(Accepted::Pending(accepted)) = result else { panic!("期待已提交待审：{draft_key}") };
                assert_eq!(accepted.data.revision,1);
                assert!(!accepted.replayed);
                let post = Uuid::parse_str(&accepted.data.post_id).unwrap();
                assert!(!post.is_nil());
                claims.push((post, ids.clone(), draft_key));
                assert!(matches!(writes.submit_with_images(replay,submit(draft_key,body),images,&no_attachment()).await,Ok(Accepted::Pending(again)) if again.replayed && again.data.post_id==accepted.data.post_id));
            } else { assert!(matches!(result,Err(TopicError::Review(_)))); }
            if draft_key == "unavailable" {
                let post = Post::for_draft(&observer,writes.author(),draft_key).await.unwrap().unwrap();
                let edit = || TopicSubmission::Revise { post_id:post.id, expected:1,
                    text:Some(crate::miniapps::precision_speed::community::posts::submission::TextPatch::new(None,None,Some("重新确认正文")).unwrap()),topics:None };
                // 同人另一会话提交原槽：会话不符同样是按位置回 `422`，不静默复用。
                let Err(TopicError::Domain(Error::Issues(issues))) =
                    wrong.submit_with_images(action("wrong-reuse"),edit(),images,&no_attachment()).await
                else { panic!("异会话槽应当按 imageIds 拒绝") };
                assert!(issues.iter().all(|issue| matches!(issue.field, crate::miniapps::precision_speed::community::policy::Field::ImageIds) && issue.index.is_some()));
                assert!(matches!(writes.submit_with_images(action("revise-image"),edit(),images,&no_attachment()).await,Ok(Accepted::Pending(there)) if there.data.revision==2));
                assert!(matches!(writes.submit_with_images(action(draft_key),submit(draft_key,body),images,&no_attachment()).await,Err(TopicError::Domain(Error::SubmissionSuperseded))));
            }
        }
        assert_eq!(count(&observer,"SELECT count(*) FROM miniapp_media_review_attempts WHERE purpose=1 AND scene=3 AND phase='staged' AND ticket_digest IS NULL").await,13);
        assert_eq!(count(&observer,"SELECT count(*) FROM precision_speed_community_text_posts WHERE state='media_pending_v1' AND published_at_ms IS NULL").await,4);
        assert_eq!(count(&observer,"SELECT count(*) FROM precision_speed_community_topic_snapshots WHERE jsonb_array_length(reviewed_choices)=1 AND jsonb_array_length(submitted_choices_v1)=1").await,1);
        let pre_receipts = count(&observer,"SELECT count(*) FROM precision_speed_community_text_receipts").await;
        for (post, ids, branch) in claims {
            super::super::claim::tests::successful_and_refused(db,&observer,app,&files,post,&ids,branch).await;
        }
        assert_eq!(count(&observer,"SELECT count(*) FROM precision_speed_community_text_receipts").await,pre_receipts);
        assert_eq!(count(&observer,"SELECT count(*) FROM precision_speed_community_text_posts WHERE published_at_ms IS NOT NULL").await,0);
        assert_eq!(count(&observer,"SELECT count(*) FROM miniapp_media_review_attempts WHERE published_at IS NOT NULL OR trace_id IS NOT NULL").await,0);
        assert_eq!(count(&observer,"SELECT count(*) FROM miniapp_media_review_receipts").await,0);
        assert_eq!(count(&observer,"SELECT count(*) FROM precision_speed_community_topic_snapshots WHERE submitted_choices_v1='[]' AND reviewed_choices='[]'").await,3);
        assert_eq!(count(&observer,"SELECT count(*) FROM precision_speed_community_topic_snapshots WHERE submitted_choices_v1='[]' AND reviewed_choices IS NULL").await,1);
        assert_eq!(count(&observer,"SELECT count(*) FROM precision_speed_community_topic_links").await,0);
        assert_eq!(count(&observer,"SELECT count(*) FROM miniapp_private_file_generations WHERE reference_id IS NOT NULL").await,0);
        Ok(())
    }).await.unwrap();
}
