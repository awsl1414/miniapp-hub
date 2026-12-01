use std::time::Duration;

use super::*;
use crate::{
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    models::miniapp_sessions::Model as Session,
    platform::{
        auth::{Authenticated, Dependencies, Sessions},
        settings::PlatformSettings,
        storage::{CommunityFiles, UploadForm, digest},
    },
};
use serde_json::json;

struct NoWechat;

impl SecretReader for NoWechat {
    fn read(&self, _: &str) -> Result<String, SecretReadError> {
        Ok("synthetic".into())
    }
}

#[async_trait::async_trait]
impl CodeSessionExchange for NoWechat {
    async fn exchange(&self, _: &WechatCredentials, _: &str) -> Result<CodeSession, ExchangeError> {
        panic!("本夹具不应调用微信交换")
    }
}

const TOKEN: &str = "synthetic-community-original";
const OPEN_ID: &str = "f1-synthetic";

struct Community<'a> {
    f: Fixture<'a>,
    files: PrivateFiles,
    sessions: Sessions,
    actor: Authenticated,
    observer: DatabaseConnection,
    other_app: AppId,
}

impl<'a> Community<'a> {
    async fn new(scope: &'a db_guard::Scope) -> Self {
        let f = Fixture::new(scope).await;
        let other_app = AppId::new(Uuid::new_v4()).unwrap();
        change(
            &f.db,
            "INSERT INTO miniapp_applications(id,key,wechat_app_id) VALUES($1,'other','synthetic-other')",
            vec![other_app.as_uuid().into()],
        )
        .await
        .unwrap();
        let mut config = Config::new(&Environment::Test).unwrap();
        config.settings = Some(json!({"platform":{"apps":[
            {"key":"f1","id":f.upload.slot.app.as_uuid(),"enabled":true,
             "wechat":{"app_id":"synthetic","secret_env":"F1_FIXTURE"}},
            {"key":"other","id":other_app.as_uuid(),"enabled":true,
             "wechat":{"app_id":"synthetic-other","secret_env":"F1_FIXTURE"}}
        ]}}));
        let settings = PlatformSettings::parse(&config).unwrap();
        let deps = Dependencies {
            secrets: Arc::new(NoWechat),
            exchange: Arc::new(NoWechat),
            unix_millis: Arc::new(|| 0),
        };
        let sessions = Sessions::prepare(
            &settings.enabled,
            Duration::from_millis(5),
            Some(&deps),
            &NoWechat,
            None,
        )
        .unwrap();
        // 复用装配里的原会话行，通过正常摘要认证获得平台主体。
        change(
            &f.db,
            "UPDATE miniapp_sessions SET digest=$1 WHERE id=$2",
            vec![
                digest(TOKEN.as_bytes()).to_vec().into(),
                f.upload.session_id.into(),
            ],
        )
        .await
        .unwrap();
        let actor = sessions
            .resolve("f1")
            .unwrap()
            .authenticate(&f.db, TOKEN)
            .await
            .unwrap();
        let mut files = f.files(f.db.clone());
        files.test_clock = None;
        Self {
            f,
            files,
            sessions,
            actor,
            observer: scope.reconnect().await.unwrap(),
            other_app,
        }
    }

    async fn fence<'b>(&self, txn: &'b DatabaseTransaction) -> CommunityFiles<'b> {
        PrivateFiles::community_in(txn, &self.sessions, "f1", &self.actor)
            .await
            .unwrap()
    }

    async fn issue(&self) -> UploadForm {
        let txn = self.f.db.begin().await.unwrap();
        let form = self
            .fence(&txn)
            .await
            .issue(&self.files, 4096)
            .await
            .unwrap();
        txn.commit().await.unwrap();
        form
    }

    async fn seal(&self) -> SealedFile {
        let form = self.issue().await;
        let admitted = self
            .files
            .admit_form(form.slot.app, form.slot.id, form.upload_grant.as_bytes())
            .await
            .unwrap();
        self.files
            .stage_form(admitted, Bytes::from_static(JPEG))
            .await
            .unwrap();
        let upload = Upload {
            slot: form.slot,
            session_id: self.f.upload.session_id,
        };
        let Completion::Staged(staged) = self.files.completion(upload).await.unwrap() else {
            panic!("期待暂存代次")
        };
        let generation = self.files.seal_as(upload, staged, None).await.unwrap();
        SealedFile {
            slot: form.slot,
            generation,
        }
    }

    async fn until(&self, file: SealedFile) -> Result<i64, FileError> {
        self.until_as("f1", &self.actor, file).await
    }

    async fn until_as(
        &self,
        key: &str,
        actor: &Authenticated,
        file: SealedFile,
    ) -> Result<i64, FileError> {
        let txn = self.f.db.begin().await.unwrap();
        let result = match PrivateFiles::community_in(&txn, &self.sessions, key, actor).await {
            Ok(fence) => {
                fence
                    .unbound_until_ms(&self.files, file.slot.id, file.generation)
                    .await
            }
            Err(err) => Err(err),
        };
        txn.rollback().await.unwrap();
        result
    }

    async fn count(&self) -> i64 {
        get(
            &row(
                &self.observer,
                "SELECT count(*) AS n FROM miniapp_private_files",
                vec![],
            )
            .await
            .unwrap()
            .unwrap(),
            "n",
        )
        .unwrap()
    }
}

#[tokio::test]
async fn cancellation_blocks_a_claimed_upload_from_finalizing() {
    db_guard::Scope::run(async |scope| {
        let c = Community::new(scope).await;
        let form = c.issue().await;
        let upload = Upload {
            slot: form.slot,
            session_id: c.f.upload.session_id,
        };
        let gate = c
            .files
            .admit_form(form.slot.app, form.slot.id, form.upload_grant.as_bytes())
            .await
            .unwrap();
        let work = stage_work(c.files.claim_stage(upload, JPEG.len(), None).await.unwrap());
        let tx = c.f.db.begin().await.unwrap();
        c.fence(&tx).await.cancel(form.slot.id).await.unwrap();
        tx.commit().await.unwrap();
        let record = c
            .files
            .io
            .write(work.write, Bytes::from_static(JPEG), work.limit)
            .await
            .unwrap();
        assert_eq!(
            c.files.finish_stage(upload, record).await,
            Err(FileError::Missing)
        );
        assert_eq!(
            c.files.stage_form(gate, Bytes::from_static(JPEG)).await,
            Err(FileError::Missing)
        );
        assert!(
            c.files
                .admit_form(form.slot.app, form.slot.id, form.upload_grant.as_bytes())
                .await
                .is_err()
        );
        assert_eq!(
            get::<Option<Uuid>>(
                &row(
                    &c.observer,
                    "SELECT staged FROM miniapp_private_files WHERE id=$1",
                    vec![form.slot.id.into()]
                )
                .await
                .unwrap()
                .unwrap(),
                "staged"
            )
            .unwrap(),
            None
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn reservation_commits_only_with_caller_transaction() {
    db_guard::Scope::run(async |scope| {
        let c = Community::new(scope).await;
        assert_eq!(c.count().await, 0);
        let txn = c.f.db.begin().await.unwrap();
        let before = clock(&c.observer, None).await.unwrap().unwrap();
        let fence = c.fence(&txn).await;
        for invalid in [0, images::MAX_INPUT_BYTES as i32 + 1] {
            assert!(matches!(fence.issue(&c.files, invalid).await, Err(FileError::InvalidLimit)));
        }
        let form = fence.issue(&c.files, 4096).await.unwrap();
        let after = clock(&c.observer, None).await.unwrap().unwrap();
        assert_eq!(c.count().await, 0);
        txn.commit().await.unwrap();
        assert_eq!(c.count().await, 1);
        let saved = row(&c.observer, "SELECT * FROM miniapp_private_files WHERE id=$1", vec![form.slot.id.into()]).await.unwrap().unwrap();
        assert_eq!(get::<Uuid>(&saved, "app_id").unwrap(), c.actor.app_id().as_uuid());
        assert_eq!(get::<Uuid>(&saved, "user_id").unwrap(), c.actor.user_id());
        assert_eq!(get::<i64>(&saved, "session_id").unwrap(), c.f.upload.session_id);
        assert_eq!(get::<i16>(&saved, "purpose").unwrap(), Purpose::Community as i16);
        assert_eq!(get::<i32>(&saved, "max_bytes").unwrap(), 4096);
        assert_eq!(get::<i64>(&saved, "expires_at").unwrap(), form.expires_at_ms);
        assert!((before + SLOT_MS..=after + SLOT_MS).contains(&form.expires_at_ms));
        assert!(!get::<bool>(&saved, "profile_avatar_managed").unwrap());
        assert!(get::<Vec<u8>>(&saved, "grant_digest").unwrap() == digest(form.upload_grant.as_bytes()));
        assert_eq!(get::<Option<Uuid>>(&saved, "sealed").unwrap(), None);
        assert!(row(&c.observer, "SELECT 1 FROM miniapp_profile_avatars", vec![]).await.unwrap().is_none());
        assert!(PrivateFiles::community_in(&c.f.db.begin().await.unwrap(), &c.sessions, "other", &c.actor).await.is_err());
        assert!(PrivateFiles::community_in(&c.f.db.begin().await.unwrap(), &c.sessions, "disabled", &c.actor).await.is_err());

        let txn = c.f.db.begin().await.unwrap();
        let fence = c.fence(&txn).await;
        let one = fence.issue(&c.files, 1).await.unwrap();
        let two = fence.issue(&c.files, 1).await.unwrap();
        assert_ne!(one.slot.id, two.slot.id);
        assert_eq!(c.count().await, 1);
        txn.rollback().await.unwrap();
        assert_eq!(c.count().await, 1);

        c.f.db.execute_unprepared("CREATE FUNCTION synthetic_caller_commit_failure() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'synthetic caller failure'; END $$;
            CREATE CONSTRAINT TRIGGER synthetic_caller_commit_failure AFTER INSERT ON miniapp_private_files DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION synthetic_caller_commit_failure();").await?;
        let txn = c.f.db.begin().await.unwrap();
        let fence = c.fence(&txn).await;
        let _first = fence.issue(&c.files, 1).await.unwrap();
        let _second = fence.issue(&c.files, 1).await.unwrap();
        assert_eq!(c.count().await, 1);
        assert!(txn.commit().await.is_err());
        assert_eq!(c.count().await, 1);
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn exact_deadline_and_scope_and_lifecycle() {
    db_guard::Scope::run(async |scope| {
        let mut c = Community::new(scope).await;
        let unsealed = c.issue().await;
        let file = c.seal().await;
        let deadline = row(&c.observer, "SELECT g.unbound_until,f.expires_at FROM miniapp_private_file_generations g JOIN miniapp_private_files f ON f.id=g.slot_id WHERE g.id=$1", vec![file.generation.into()]).await.unwrap().unwrap();
        let until: i64 = get(&deadline, "unbound_until").unwrap();
        assert!(until > get::<i64>(&deadline, "expires_at").unwrap());
        assert_eq!(c.until(file).await, Ok(until));

        // 沿用 F1 时钟装配，数据库仍真实核验会话和持久截止。相邻毫秒排除泛过期假阳性。
        for (now, expected) in [(until - 1, Ok(until)), (until, Err(FileError::Missing)), (until + 1, Err(FileError::Missing))] {
            c.files.test_clock = Some(Arc::new(move || now));
            assert_eq!(c.until(file).await, expected);
        }
        c.files.test_clock = None;
        change(&c.f.db, "UPDATE miniapp_private_files SET expires_at=1 WHERE id=$1", vec![file.slot.id.into()]).await.unwrap();
        assert_eq!(c.until(file).await, Ok(until));
        for (key, app, openid, token) in [
            ("f1", c.actor.app_id(), OPEN_ID, "synthetic-second-session"),
            ("f1", c.actor.app_id(), "other-person", "synthetic-other-person"),
            ("other", c.other_app, OPEN_ID, "synthetic-other-app"),
        ] {
            Session::issue(&c.f.db, app, openid, digest(token.as_bytes())).await.unwrap();
            let actor = c.sessions.resolve(key).unwrap().authenticate(&c.f.db, token).await.unwrap();
            assert_eq!(c.until_as(key, &actor, file).await, Err(FileError::Missing));
        }
        assert_eq!(c.until_as("other", &c.actor, file).await, Err(FileError::Missing));
        assert_eq!(c.until(SealedFile { generation: Uuid::new_v4(), ..file }).await, Err(FileError::Missing));
        assert_eq!(c.until(SealedFile { slot: unsealed.slot, ..file }).await, Err(FileError::Missing));
        let other_file = c.seal().await;
        assert_eq!(c.until(SealedFile { generation: other_file.generation, ..file }).await, Err(FileError::Missing));

        let wrong = Slot { id: Uuid::new_v4(), purpose: Purpose::Feedback, ..file.slot };
        let wrong_upload = Upload { slot: wrong, session_id: c.f.upload.session_id };
        c.files.reserve(wrong_upload, 4096, [17; 32]).await.unwrap();
        let staged = c.files.stage(wrong_upload, Bytes::from_static(JPEG)).await.unwrap();
        let generation = c.files.seal_as(wrong_upload, staged, None).await.unwrap();
        assert_eq!(c.until(SealedFile { slot: wrong, generation }).await, Err(FileError::Missing));

        let txn = c.f.db.begin().await.unwrap();
        let reference = FileReference { file, id: file.slot.id };
        c.files.bind_in(&txn, reference).await.unwrap();
        txn.commit().await.unwrap();
        assert_eq!(c.until(file).await, Err(FileError::Missing));
        let txn = c.f.db.begin().await.unwrap();
        c.files.release_in(&txn, reference).await.unwrap();
        txn.commit().await.unwrap();
        assert_eq!(c.until(file).await, Err(FileError::Missing));

        let txn = c.f.db.begin().await.unwrap();
        PrivateFiles::cancel_unbound_in(&txn, other_file.slot).await.unwrap();
        txn.commit().await.unwrap();
        assert_eq!(c.until(other_file).await, Err(FileError::Missing));

        let reapable = c.seal().await;
        change(&c.f.db, "UPDATE miniapp_private_file_generations SET reap_started=true WHERE id=$1", vec![reapable.generation.into()]).await.unwrap();
        assert_eq!(c.until(reapable).await, Err(FileError::Missing));
        change(&c.f.db, "UPDATE miniapp_private_file_generations SET deleted_at=unbound_until,reap_at=NULL WHERE id=$1", vec![reapable.generation.into()]).await.unwrap();
        assert_eq!(c.until(reapable).await, Err(FileError::Missing));
        assert_eq!(c.count().await, 5);
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn revocation_wins_before_the_community_fence() {
    db_guard::Scope::run(async |scope| {
        let c = Community::new(scope).await;
        let file = c.seal().await;
        let blocker = c.observer.begin().await.unwrap();
        change(
            &blocker,
            "UPDATE miniapp_sessions SET revoked_at=clock_timestamp() WHERE id=$1",
            vec![c.f.upload.session_id.into()],
        )
        .await
        .unwrap();
        let txn = c.f.db.begin().await.unwrap();
        let issue_fence = PrivateFiles::community_in(&txn, &c.sessions, "f1", &c.actor);
        let revoke = async {
            lock_order::wait_for_blocker(&c.observer, &blocker, "WITH locked AS MATERIALIZED")
                .await;
            let probe = c.observer.begin().await.unwrap();
            probe
                .execute_unprepared("SELECT id FROM miniapp_private_files FOR UPDATE NOWAIT")
                .await
                .unwrap();
            probe.rollback().await.unwrap();
            blocker.commit().await.unwrap();
        };
        let (result, ()) = tokio::join!(issue_fence, revoke);
        assert!(matches!(result, Err(FileError::Missing)));
        txn.rollback().await.unwrap();
        assert_eq!(c.until(file).await, Err(FileError::Missing));
        assert_eq!(c.count().await, 1);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn real_lock_wait_crosses_session_and_generation_deadlines() {
    db_guard::Scope::run(async |scope| {
        for expire_session in [true, false] {
            let c = Community::new(scope).await;
            let file = c.seal().await;
            let blocker = c.observer.begin().await.unwrap();
            if expire_session {
                change(&c.f.db, "UPDATE miniapp_sessions SET expires_at=clock_timestamp()+interval '2 seconds' WHERE id=$1", vec![c.f.upload.session_id.into()]).await.unwrap();
                change(&blocker, "SELECT id FROM miniapp_private_files WHERE id=$1 FOR UPDATE", vec![file.slot.id.into()]).await.unwrap();
            } else {
                change(&c.f.db, "WITH deadline AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint+2000 AS ms) UPDATE miniapp_private_file_generations SET unbound_until=deadline.ms,reap_at=deadline.ms FROM deadline WHERE id=$1", vec![file.generation.into()]).await.unwrap();
                change(&blocker, "SELECT id FROM miniapp_private_file_generations WHERE id=$1 FOR UPDATE", vec![file.generation.into()]).await.unwrap();
            }
            let confirm_wait = async {
                let prefix = if expire_session { "SELECT released, session_id" } else { "SELECT id FROM miniapp_private_file_generations WHERE slot_id=" };
                lock_order::wait_for_blocker(&c.observer, &blocker, prefix).await;
                let (sql, args) = if expire_session {
                    ("SELECT expires_at > clock_timestamp() AS live FROM miniapp_sessions WHERE id=$1", vec![c.f.upload.session_id.into()])
                } else {
                    ("SELECT unbound_until > floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS live FROM miniapp_private_file_generations WHERE id=$1", vec![file.generation.into()])
                };
                let is_live = || async { get::<bool>(&row(&c.observer, sql, args.clone()).await.unwrap().unwrap(), "live").unwrap() };
                assert!(is_live().await);
                tokio::time::timeout(Duration::from_secs(3), async {
                    while is_live().await { tokio::time::sleep(Duration::from_millis(10)).await; }
                }).await.unwrap();
                blocker.rollback().await.unwrap();
            };
            let (result, ()) = tokio::join!(c.until(file), confirm_wait);
            assert_eq!(result, Err(FileError::Missing));
            assert_eq!(c.count().await, 1);
            // 同一隔离 schema 的下一个分支仍须从干净装配开始。
            c.f.db.execute_unprepared("TRUNCATE miniapp_applications CASCADE").await?;
        }
        Ok(())
    }).await.unwrap();
}
