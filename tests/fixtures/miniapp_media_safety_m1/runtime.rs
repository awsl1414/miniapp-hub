use std::{
    io::{BufRead, BufReader, Read},
    net::{Ipv4Addr, SocketAddr},
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    body::Bytes,
    http::{StatusCode, header},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use loco_rs::{
    app::Hooks,
    boot::{BootResult, StartMode, run_app},
    config::{LocalStorageConfig, StorageConfig},
    environment::Environment,
};
use sea_orm::{ConnectionTrait, DatabaseTransaction, TransactionTrait};
use serde_json::{Value, json};
use tokio::{net::TcpListener, sync::oneshot, time::timeout};

use super::*;
use crate::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
        media_safety::{
            PREFIX,
            tests::{Loopback, callback_wire, reply},
        },
    },
    models::miniapp_sessions::Model as Session,
    platform::{auth::Dependencies, runtime::ControlledDependencies},
    tasks::sweep_media_reviews::SweepMediaReviews,
};

#[allow(clippy::duplicate_mod, reason = "内联测试复用专库护栏")]
#[path = "../../common/db.rs"]
mod db_guard;

#[path = "avatar.rs"]
mod avatar_cases;

const HOST: &str = "media-fixture.example.invalid";
const JPEG: &[u8] = include_bytes!("../miniapp_private_files_f1/images/progressive.jpg");
const RAW_TOKEN: &str = "fixture-media-session-not-a-ticket";
const WAIT: Duration = Duration::from_secs(4);

pub(super) type ReadGate = (oneshot::Sender<()>, oneshot::Receiver<()>);

struct Wechat;
impl SecretReader for Wechat {
    fn read(&self, name: &str) -> Result<String, SecretReadError> {
        match name {
            "M1_SECRET" => Ok("synthetic-secret".into()),
            "M1_TOKEN_A" => Ok("SyntheticM1SigningToken1".into()),
            "M1_KEY_A" => Ok(STANDARD.encode([1; 32]).trim_end_matches('=').into()),
            "M1_TOKEN_B" => Ok("SyntheticM1SigningToken2".into()),
            "M1_KEY_B" => Ok(STANDARD.encode([2; 32]).trim_end_matches('=').into()),
            "P2_PHONE_CLAIM" => {
                Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([51; 32]))
            }
            "P2_PHONE_KEYS" => {
                Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([52; 32]))
            }
            _ => Err(SecretReadError),
        }
    }
}

#[async_trait::async_trait]
impl CodeSessionExchange for Wechat {
    async fn exchange(&self, _: &WechatCredentials, _: &str) -> Result<CodeSession, ExchangeError> {
        panic!("任务不兑换登录码")
    }
}

fn id(n: u128) -> AppId {
    AppId::new(Uuid::from_u128(n)).unwrap()
}

async fn boot(
    db: &DatabaseConnection,
    root: &std::path::Path,
    stable: SocketAddr,
    upstream: SocketAddr,
    origin: Option<&str>,
    avatar_notice: Option<&str>,
) -> BootResult {
    let mut cfg = App::load_config(&Environment::Test).await.unwrap();
    cfg.storage = StorageConfig::Local(LocalStorageConfig {
        path: Some(root.to_str().unwrap().into()),
    });
    cfg.server
        .middlewares
        .timeout_request
        .as_mut()
        .unwrap()
        // 这里是「防止测试挂死」的上界，不是被测行为：整个 fixture 没有一条用例断言
        // 超时本身。图片上传要在一次请求里做 JPEG 净化、封存与送审，实测在本机就要
        // 100ms 以上，CI runner 更慢；设成 100ms 时 PUT 稳定返回 408，测试随机器快慢
        // 时红时绿。留足余量让正常路径跑完，超时行为另由中间件自身的用例覆盖。
        .timeout = 5000;
    let app = |n: u128, key: &str, suffix: &str| {
        let mut value = json!({"key":key,"id":id(n).as_uuid(),"enabled":true,
            "wechat":{"app_id":format!("wxFixtureM1App{n}"),"secret_env":"M1_SECRET","stable_token":true}});
        if let Some(origin) = origin {
            value["wechat"]["callback"] = json!({"token_env":format!("M1_TOKEN_{suffix}"),"encoding_aes_key_env":format!("M1_KEY_{suffix}")});
            value["platform"]["content_safety"]["media"] = json!({"origin":origin});
        }
        if let Some(version) = avatar_notice {
            value["platform"]["profile"]["avatar"]["enabled"] = json!(true);
            value["platform"]["profile"]["privacy"] = json!({"version":version,"purposes":[
                {"id":"nickname","description":"合成昵称","dataTypes":["nickname"]},
                {"id":"avatar","description":"合成头像","dataTypes":["avatar"]}
            ]});
            if n == 1 {
                value["platform"]["profile"]["privacy"]["purposes"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":"phone","description":"合成手机号","dataTypes":["phone"]}));
                value["platform"]["profile"]["phone"] = json!({"claim_key_env":"P2_PHONE_CLAIM", "current_key_version":1,"encryption_keys":[{"version":1,"key_env":"P2_PHONE_KEYS"}]});
            }
        }
        value
    };
    cfg.settings = Some(
        json!({"platform":{"apps":[app(1,"alpha","A"),app(2,"beta","B")],
        "private_files":{"enabled":true}}}),
    );
    let ctx = db_guard::context::<App>(cfg, db.clone()).await.unwrap();
    let mut deps = ControlledDependencies::new(Dependencies {
        secrets: Arc::new(Wechat),
        exchange: Arc::new(Wechat),
        unix_millis: Arc::new(|| 0),
    });
    if avatar_notice.is_some() {
        deps = deps.with_loopback_phone(upstream).unwrap();
    }
    deps.stable_token_addr = Some(stable);
    deps.media_review_addr = Some(upstream);
    deps.stage(&ctx).unwrap();
    run_app::<App>(&StartMode::ServerOnly, ctx).await.unwrap()
}

async fn fixture_image(
    ctx: &AppContext,
    client: &reqwest::Client,
    base: &str,
    media: &MediaReviews,
) -> (ImageBinding, Vec<u8>) {
    use sha2::{Digest, Sha256};
    let files = PrivateFiles::get(ctx).unwrap();
    let sessions = Sessions::get(ctx).unwrap();
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(RAW_TOKEN));
    Session::issue(
        &ctx.db,
        id(1),
        "synthetic-media-user",
        Sha256::digest(token.as_bytes()).into(),
    )
    .await
    .unwrap();
    let actor = sessions
        .resolve("alpha")
        .unwrap()
        .authenticate(&ctx.db, &token)
        .await
        .unwrap();
    let form = files
        .issue(ctx, "alpha", &actor, Purpose::Avatar, 1_000_000)
        .await
        .unwrap();
    let mut body = format!("--b\r\nContent-Disposition: form-data; name=\"uploadGrant\"\r\n\r\n{}\r\n--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"fixture.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n", form.upload_grant).into_bytes();
    body.extend_from_slice(JPEG);
    body.extend_from_slice(b"\r\n--b--\r\n");
    let response = client
        .put(format!("{base}{}", form.upload_url))
        .header(header::CONTENT_TYPE, "multipart/form-data; boundary=b")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    // 上传入口已在那一步封存；这里再调完成是重放，回同一代次。
    let generation = files.complete(ctx, &actor, form.slot).await.unwrap();
    let file = SealedFile {
        slot: form.slot,
        generation,
    };
    let txn = ctx.db.begin().await.unwrap();
    actor
        .lock_for_write(&txn, id(1), actor.user_id())
        .await
        .unwrap();
    let (record, _) = PrivateFiles::full_evidence_in(&txn, file).await.unwrap();
    let b = media
        .stage_in(
            &txn,
            &actor,
            file,
            Uuid::new_v4(),
            Uuid::new_v4(),
            MediaScene::Profile,
        )
        .await
        .unwrap()
        .unwrap();
    txn.commit().await.unwrap();
    let bytes = files
        .read_review_full(file, record.byte_len(), record.sha256())
        .await
        .unwrap();
    assert_eq!(Sha256::digest(&bytes).as_slice(), b.digest);
    (b, bytes)
}

async fn callback(
    client: &reqwest::Client,
    base: &str,
    app: u8,
    target: &str,
    trace: &str,
    result: &str,
    label: i32,
) -> StatusCode {
    let mut payload: Value = serde_json::from_str(include_str!("media-result.json")).unwrap();
    payload["appid"] = json!(format!("wxFixtureM1App{app}"));
    payload["trace_id"] = json!(trace);
    payload["result"] = json!({"suggest":result,"label":label});
    let (query, body) = callback_wire(
        app,
        app,
        &payload.to_string(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    );
    let response = client
        .post(format!("{base}/webhooks/wechat/apps/{target}?{query}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let body = response.bytes().await.unwrap();
    assert_eq!(
        body.as_ref(),
        if status.is_success() {
            b"success".as_slice()
        } else {
            b"".as_slice()
        }
    );
    status
}

async fn assert_empty(response: reqwest::Response, status: StatusCode) {
    assert_eq!(response.status(), status);
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    assert!(!response.headers().contains_key(header::CONTENT_RANGE));
    assert!(!response.headers().contains_key(header::RETRY_AFTER));
    assert_eq!(response.bytes().await.unwrap(), Bytes::new());
}

async fn stable_once(stable: &Loopback) {
    let (stream, headers, body) = stable.request().await;
    assert!(headers.starts_with("POST /cgi-bin/stable_token HTTP/1.1"));
    assert_eq!(
        body,
        json!({"grant_type":"client_credential","appid":"wxFixtureM1App1","secret":"synthetic-secret","force_refresh":false})
    );
    reply(
        stream,
        "200 OK",
        r#"{"access_token":"synthetic-stable-token","expires_in":7200}"#,
    )
    .await;
}

struct Gateway {
    child: Child,
    logs: BufReader<std::process::ChildStdout>,
    origin: String,
    client: reqwest::Client,
}

impl Drop for Gateway {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Gateway {
    fn start(root: &Path, origin_port: u16) -> Self {
        let (cert, key) = (root.join("fixture.pem"), root.join("fixture.key"));
        assert!(
            Command::new("openssl")
                .args([
                    "req",
                    "-x509",
                    "-newkey",
                    "rsa:2048",
                    "-noenc",
                    "-days",
                    "1",
                    "-subj",
                    "/CN=media-fixture.example.invalid",
                    "-addext",
                    "subjectAltName=DNS:media-fixture.example.invalid",
                    "-addext",
                    "basicConstraints=critical,CA:FALSE",
                    "-keyout"
                ])
                .arg(&key)
                .arg("-out")
                .arg(&cert)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap()
                .success()
        );
        let mut child = Command::new("python3")
            .args([
                "-u",
                "-c",
                include_str!("gateway.py"),
                &origin_port.to_string(),
                HOST,
            ])
            .arg(&cert)
            .arg(&key)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut logs = BufReader::new(child.stdout.take().unwrap());
        let mut port = String::new();
        logs.read_line(&mut port).unwrap();
        let port = port.trim().parse::<u16>().unwrap();
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(WAIT)
            .tls_certs_only([
                reqwest::Certificate::from_pem(&std::fs::read(cert).unwrap()).unwrap(),
            ])
            .resolve(HOST, SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
            .build()
            .unwrap();
        Self {
            child,
            logs,
            origin: format!("https://{HOST}:{port}"),
            client,
        }
    }

    fn check_logs(&mut self, ticket: &str) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
        let logs = self
            .logs
            .by_ref()
            .lines()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(logs.len(), 7);
        assert!(
            logs.iter()
                .all(|line| line.starts_with("wechat_media_review status=")
                    && !line.contains(ticket))
        );
    }
}

#[tokio::test]
async fn synthetic_wechat_fetches_real_f1_and_callback_is_durable() {
    db_guard::Scope::run(async |scope| {
        let root = tempfile::tempdir()?;
        let stable = Loopback::start().await;
        let upstream = Loopback::start().await;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST,0)).await?;
        let base = format!("http://{}",listener.local_addr()?);
        let tls = tempfile::tempdir()?;
        let mut gateway = Gateway::start(tls.path(), listener.local_addr()?.port());
        let booted = boot(scope.db(),root.path(),stable.addr(),upstream.addr(),Some(&gateway.origin),None).await;
        let media = MediaReviews::get(&booted.app_context).unwrap();
        let router = booted.router.unwrap();
        let (stop, stopped) = oneshot::channel::<()>();
        let server = tokio::spawn(async move { axum::serve(listener,router).with_graceful_shutdown(async { let _ = stopped.await; }).await });
        let client = reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(WAIT).build().unwrap();
        let (binding, bytes) = fixture_image(&booted.app_context,&client,&base,&media).await;
        let trace = "M1-Synthetic-Trace";
        use loco_rs::task::{Task, Vars};
        let vars = Vars::from_args(vec!["app:alpha".into()]);
        let (sent, (), ()) = tokio::join!(SweepMediaReviews.run(&booted.app_context, &vars), stable_once(&stable), async {
            let (stream, headers, request) = upstream.request().await;
            assert!(headers.starts_with("POST /wxa/media_check_async?access_token=synthetic-stable-token HTTP/1.1"));
            assert_eq!(request["openid"], "synthetic-media-user");
            // 通用扫描只承载本人头像：Purpose::Avatar + MediaScene::Profile 序列化为 scene=1。
            // 社区整组走 claim::LockedGroup 的独立发送路径，scene=3 不由 SweepMediaReviews 产出。
            assert_eq!(request["scene"], MediaScene::Profile as i16);
            assert_eq!(request["version"], 2);
            assert_eq!(request["media_type"], 2);
            let url = reqwest::Url::parse(request["media_url"].as_str().unwrap()).unwrap();
            assert_eq!((url.scheme(), url.host_str()), ("https",Some(HOST)));
            assert!(url.path().starts_with(PREFIX));
            let get = url.as_str();
            let gated = &gateway.client;
            for _ in 0..2 {
                let read = gated.get(get).header(header::IF_NONE_MATCH,"*").send().await.unwrap();
                assert_eq!(read.status(),StatusCode::OK);
                assert_eq!(read.headers()[header::CONTENT_TYPE],"image/jpeg");
                assert_eq!(read.headers()[header::CACHE_CONTROL],"private, no-store");
                assert_eq!(read.headers()[header::X_CONTENT_TYPE_OPTIONS],"nosniff");
                assert!(!read.headers().contains_key(header::ETAG));
                assert_eq!(read.bytes().await.unwrap().as_ref(), bytes);
            }
            let range = gated.get(get).header(header::RANGE,"bytes=0-9").send().await.unwrap();
            assert_empty(range,StatusCode::RANGE_NOT_SATISFIABLE).await;
            let head = gated.head(get).send().await.unwrap();
            assert_eq!(head.headers()[header::ALLOW],"GET");
            assert_empty(head,StatusCode::METHOD_NOT_ALLOWED).await;
            assert_empty(gated.get(format!("{get}?unused")).send().await.unwrap(),StatusCode::NOT_FOUND).await;
            assert_empty(gated.get(get).body("entity").send().await.unwrap(),StatusCode::NOT_FOUND).await;
            assert_empty(gated.get(get).header(header::HOST,"neighbor.example.invalid").send().await.unwrap(),StatusCode::NOT_FOUND).await;
            gateway.check_logs(url.path().strip_prefix(PREFIX).unwrap());
            assert_eq!(callback(&client,&base,2,"alpha",trace,"pass",100).await,StatusCode::FORBIDDEN);
            assert_eq!(callback(&client,&base,2,"beta",trace,"pass",100).await,StatusCode::OK);
            assert_eq!(callback(&client,&base,1,"alpha",trace,"pass",100).await,StatusCode::OK);
            assert_eq!(callback(&client,&base,1,"alpha",trace,"pass",100).await,StatusCode::OK);
            reply(stream,"200 OK",&json!({"errcode":0,"trace_id":trace}).to_string()).await;
        });
        sent.unwrap();
        let tx = scope.db().begin().await.unwrap();
        assert!(confirm_publish_in(&tx,binding).await.unwrap());
        tx.rollback().await.unwrap();
        scope.db().execute_unprepared("CREATE FUNCTION reject_receipt_commit() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION '合成提交失败'; END $$;
          CREATE CONSTRAINT TRIGGER reject_receipt_commit AFTER INSERT ON miniapp_media_review_receipts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION reject_receipt_commit();").await.unwrap();
        assert_eq!(callback(&client,&base,1,"alpha","unmatched-trace","pass",100).await,StatusCode::SERVICE_UNAVAILABLE);
        scope.db().execute_unprepared("DROP TRIGGER reject_receipt_commit ON miniapp_media_review_receipts").await.unwrap();
        assert_eq!(callback(&client,&base,1,"alpha","unmatched-trace","pass",100).await,StatusCode::OK);
        assert_eq!(callback(&client,&base,1,"alpha",trace,"risky",20001).await,StatusCode::OK);
        // 钉住该尝试的可观察状态，避免下次只剩发送报文里的数字差异。
        let attempt = scope.db().query_one_raw(sea_orm::Statement::from_sql_and_values(
            sea_orm::DbBackend::Postgres,
            "SELECT purpose, scene, phase::text AS phase, verdict, conflict_at IS NOT NULL AS conflicted FROM miniapp_media_review_attempts WHERE attempt_id = $1",
            [binding.attempt.into()],
        )).await.unwrap().unwrap();
        assert_eq!(attempt.try_get::<i16>("", "purpose").unwrap(), Purpose::Avatar as i16);
        assert_eq!(attempt.try_get::<i16>("", "scene").unwrap(), MediaScene::Profile as i16);
        assert_eq!(attempt.try_get::<String>("", "phase").unwrap(), "accepted");
        assert_eq!(attempt.try_get::<Option<String>>("", "verdict").unwrap().as_deref(), Some("pass"));
        assert!(attempt.try_get::<bool>("", "conflicted").unwrap());
        let tx = scope.db().begin().await.unwrap();
        assert!(!confirm_publish_in(&tx,binding).await.unwrap());
        tx.rollback().await.unwrap();
        assert_eq!(media.submit_batch("alpha").await,Ok(0));
        upstream.quiet().await;
        stop.send(()).unwrap();
        timeout(WAIT,server).await.unwrap().unwrap().unwrap();
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn final_read_window_rechecks_revocation_without_holding_database_locks() {
    db_guard::Scope::run(async |scope| {
        let root = tempfile::tempdir()?;
        let stable = Loopback::start().await;
        let upstream = Loopback::start().await;
        let booted = boot(
            scope.db(),
            root.path(),
            stable.addr(),
            upstream.addr(),
            Some("https://media-fixture.example.invalid"),
            None,
        )
        .await;
        let media = MediaReviews::get(&booted.app_context).unwrap();
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
        let base = format!("http://{}", listener.local_addr()?);
        let router = booted.router.unwrap();
        let (stop, stopped) = oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    let _ = stopped.await;
                })
                .await
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(WAIT)
            .build()
            .unwrap();
        let (binding, _) = fixture_image(&booted.app_context, &client, &base, &media).await;
        let permit = claim_once(
            scope.db(),
            binding,
            media.origins.get(&binding.app).unwrap(),
        )
        .await
        .unwrap()
        .unwrap();
        let (_, _, url) = permit.into_request().unwrap();
        let get = format!("{base}{PREFIX}{}", url.fixture_path_segment());
        let get_result = |get: String| {
            let call = client.get(get);
            tokio::spawn(async move { call.send().await.unwrap() })
        };
        let txn2 = async || -> DatabaseTransaction { scope.db().begin().await.unwrap() };
        let sql = |text: &str| sea_orm::Statement::from_sql_and_values(
            sea_orm::DbBackend::Postgres, text, [binding.generation.into()]);
        scope.db().execute_raw(sql("UPDATE miniapp_private_file_generations SET object_a=decode(repeat('00',32),'hex') WHERE id=$1")).await.unwrap();
        let mismatch = client.get(&get).send().await.unwrap();
        assert_empty(mismatch, StatusCode::NOT_FOUND).await;
        scope.db().execute_raw(sea_orm::Statement::from_sql_and_values(sea_orm::DbBackend::Postgres,
            "UPDATE miniapp_private_file_generations SET object_a=$2 WHERE id=$1", [binding.generation.into(),binding.digest.to_vec().into()])).await.unwrap();
        use crate::platform::storage::objects::{ObjectKey, ObjectKind, ObjectScope};
        let key = ObjectKey::from_record(ObjectScope::new(binding.app, binding.subject, binding.slot), binding.generation, ObjectKind::Full);
        let full = root.path().join(key.storage_path());
        let original = std::fs::read(&full).unwrap();
        std::fs::write(&full, vec![0; original.len()]).unwrap();
        assert_empty(client.get(&get).send().await.unwrap(),StatusCode::SERVICE_UNAVAILABLE).await;
        std::fs::write(&full, &original).unwrap();
        scope.db().execute_raw(sql("UPDATE miniapp_private_file_generations SET unbound_until=1,reap_at=1 WHERE id=$1")).await.unwrap();
        assert_empty(client.get(&get).send().await.unwrap(),StatusCode::NOT_FOUND).await;
        scope.db().execute_raw(sql("UPDATE miniapp_private_file_generations SET unbound_until=9999999999999,reap_at=9999999999999 WHERE id=$1")).await.unwrap();
        let invalid = format!("{base}{PREFIX}{}", RAW_TOKEN);
        assert_empty(client.get(invalid).header(header::RANGE,"bytes=0-9").send().await.unwrap(),StatusCode::NOT_FOUND).await;
        let (resume, release) = oneshot::channel();
        let (paused, waiting) = oneshot::channel();
        *media.read_gate.lock().unwrap() = Some((paused, release));
        std::fs::remove_file(&full).unwrap();
        let pull = get_result(get.clone());
        timeout(WAIT, waiting).await.unwrap().unwrap();
        std::fs::write(full, original).unwrap();
        assert_eq!(client.get(&get).send().await.unwrap().status(), StatusCode::OK);
        let tx = txn2().await;
        assert!(revoke_in(&tx, binding).await.unwrap());
        tx.commit().await.unwrap();
        resume.send(()).unwrap();
        assert_empty(pull.await.unwrap(), StatusCode::NOT_FOUND).await;
        assert_empty(
            client.get(&get).send().await.unwrap(),
            StatusCode::NOT_FOUND,
        )
        .await;
        assert_eq!(media.submit_batch("beta").await, Ok(0));
        let disabled = boot(
            scope.db(),
            root.path(),
            stable.addr(),
            upstream.addr(),
            None,
            None,
        )
        .await;
        assert!(MediaReviews::get(&disabled.app_context).is_none());
        use loco_rs::task::{Task, Vars};
        assert!(SweepMediaReviews.run(&disabled.app_context, &Vars::from_args(vec!["app:alpha".into()])).await.is_err());
        tokio::join!(stable.quiet(), upstream.quiet());
        stop.send(()).unwrap();
        timeout(WAIT, server).await.unwrap().unwrap().unwrap();
        Ok(())
    })
    .await
    .unwrap();
}
