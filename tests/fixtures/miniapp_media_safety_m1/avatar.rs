use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use loco_rs::task::{Task, Vars};
use reqwest::{Method, Response};
use sha2::{Digest, Sha256};

use super::*;
use crate::tasks::reconcile_profile_avatars::ReconcileProfileAvatars;

const IMAGE_PATH: &str = "/me/profile/avatar";
const RESERVE_PATH: &str = "/me/profile/avatar-uploads";

struct Client {
    http: reqwest::Client,
    base: String,
}

impl Client {
    fn request(&self, verb: Method, app: &str, path: &str, token: &str) -> reqwest::RequestBuilder {
        self.http
            .request(verb, format!("{}/api/v1/apps/{app}{path}", self.base))
            .bearer_auth(token)
    }

    async fn grant(&self, app: &str, token: &str, version: &str) {
        let response = self
            .request(Method::POST, app, "/me/privacy-consents", token)
            .header(header::CONTENT_TYPE, "application/json")
            .body(json!({"purpose":"avatar","noticeVersion":version}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 204);
    }

    async fn reserve(&self, app: &str, token: &str, mime: &str) -> Value {
        let response = self
            .request(Method::POST, app, RESERVE_PATH, token)
            .header(header::CONTENT_TYPE, "application/json")
            .body(json!({"sizeBytes":JPEG.len(),"mime":mime,"expectedRevision":0}).to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 201);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        response_json(response).await
    }

    async fn upload(&self, form: &Value) -> Response {
        let grant = form["formFields"]["uploadGrant"].as_str().unwrap();
        let mut body = format!("--b\r\nContent-Disposition: form-data; name=\"uploadGrant\"\r\n\r\n{grant}\r\n--b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"fixture.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n").into_bytes();
        body.extend_from_slice(JPEG);
        body.extend_from_slice(b"\r\n--b--\r\n");
        self.http
            .post(format!(
                "{}{}",
                self.base,
                form["uploadUrl"].as_str().unwrap()
            ))
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=b")
            .body(body)
            .send()
            .await
            .unwrap()
    }

    async fn complete(&self, token: &str, form: &Value) -> Response {
        let id = form["id"].as_str().unwrap();
        self.request(
            Method::POST,
            "alpha",
            &format!("{RESERVE_PATH}/{id}/completion"),
            token,
        )
        .send()
        .await
        .unwrap()
    }

    async fn candidate(&self, token: &str) -> (Value, Value) {
        let form = self.reserve("alpha", token, "image/jpeg").await;
        assert!(form["expiresAtMs"].as_i64().unwrap() > 0);
        assert_eq!(self.upload(&form).await.status(), 204);
        let r = self.complete(token, &form).await;
        assert_eq!(r.status(), 202);
        (form, response_json(r).await)
    }

    async fn own(&self, app: &str, token: &str, path: &str) -> Value {
        response_json(
            self.request(Method::GET, app, path, token)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap(),
        )
        .await
    }
}

async fn response_json(response: Response) -> Value {
    serde_json::from_slice(&response.bytes().await.unwrap()).unwrap()
}

async fn token(db: &DatabaseConnection, app: AppId, openid: &str, material: u8) -> String {
    let token = URL_SAFE_NO_PAD.encode([material; 32]);
    Session::issue(db, app, openid, Sha256::digest(token.as_bytes()).into())
        .await
        .unwrap();
    token
}

async fn decision(
    client: &Client,
    ctx: &AppContext,
    upstream: &Loopback,
    trace: &str,
    stable: Option<&Loopback>,
) -> Vec<u8> {
    let media = MediaReviews::get(ctx).unwrap();
    let (claimed, bytes, ()) = tokio::join!(
        media.submit_batch("alpha"),
        async {
            let (stream, _, request) = upstream.request().await;
            assert_eq!(request["openid"], "same-id");
            assert_eq!(request["scene"], 1);
            let path = reqwest::Url::parse(request["media_url"].as_str().unwrap())
                .unwrap()
                .path()
                .to_owned();
            let image = client
                .http
                .get(format!("{}{path}", client.base))
                .send()
                .await
                .unwrap();
            assert_eq!(image.status(), 200);
            assert_eq!(image.headers()[header::CONTENT_TYPE], "image/jpeg");
            let bytes = image.bytes().await.unwrap().to_vec();
            reply(
                stream,
                "200 OK",
                &json!({"errcode":0,"trace_id":trace}).to_string(),
            )
            .await;
            bytes
        },
        async {
            if let Some(stable) = stable {
                stable_once(stable).await;
            }
        }
    );
    assert_eq!(claimed, Ok(1));
    assert_eq!(
        callback(&client.http, &client.base, 1, "alpha", trace, "pass", 100).await,
        200
    );
    bytes
}

async fn reconcile(ctx: &AppContext) {
    ReconcileProfileAvatars
        .run(ctx, &Vars::default())
        .await
        .unwrap();
}

#[tokio::test]
async fn p2_real_upload_review_projection_and_release() {
    db_guard::Scope::run(async |scope| {
        let root = tempfile::tempdir()?;
        let stable = Loopback::start().await;
        let upstream = Loopback::start().await;
        let booted = boot(scope.db(),root.path(),stable.addr(),upstream.addr(),Some("https://media-fixture.example.invalid"),Some("p2-v1")).await;
        let ctx = booted.app_context;
        let db = &ctx.db;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST,0)).await?;
        let client = Client {http:reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(WAIT).build().unwrap(),base:format!("http://{}",listener.local_addr()?)};
        let (stop, stopped) = oneshot::channel::<()>();
        let router = booted.router.unwrap();
        let server = tokio::spawn(async move { axum::serve(listener,router).with_graceful_shutdown(async { let _ = stopped.await; }).await });
        let a = token(db,id(1),"same-id",71).await;
        let a_second = token(db,id(1),"same-id",72).await;
        let b = token(db,id(2),"same-id",73).await;
        let other = token(db,id(1),"other-id",74).await;
        assert_eq!(client.own("alpha",&a,"/me/profile").await, json!({"nickname":null,"revision":0,"avatar":{"state":"none"}}));
        assert_eq!(client.request(Method::POST,"alpha",RESERVE_PATH,&a).header(header::CONTENT_TYPE,"application/json").body(json!({"sizeBytes":1,"mime":"image/jpeg","expectedRevision":0}).to_string()).send().await.unwrap().status(),409);
        client.grant("alpha",&a,"p2-v1").await;
        client.grant("alpha",&other,"p2-v1").await;
        client.grant("beta",&b,"p2-v1").await;
        // 三个头像入口都不接受查询参数：微信开发者工具 redirect=manual 追加的键必须回显。
        for (verb, path) in [
            (Method::POST, RESERVE_PATH),
            (Method::POST, "/me/profile/avatar-uploads/00000000-0000-0000-0000-000000000000/completion"),
            (Method::GET, IMAGE_PATH),
        ] {
            let response = client
                .request(verb, "alpha", path, &a)
                .query(&[("_wx_redirect", "manual")])
                .header(header::CONTENT_TYPE, "application/json")
                .body(json!({"sizeBytes":1,"mime":"image/jpeg","expectedRevision":0}).to_string())
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), 422, "{path}");
            assert_eq!(
                response_json(response).await["details"],
                json!({"issues":[{"field":"query","key":"_wx_redirect","reason":"unknown"}]}),
                "{path}"
            );
        }
        let wrong = client.reserve("alpha",&a,"image/png").await;
        assert_eq!(client.upload(&wrong).await.status(),204);
        assert_eq!(client.complete(&a,&wrong).await.status(),422);
        let (first, receipt) = client.candidate(&a).await;
        assert_eq!(client.complete(&other,&first).await.status(),404);
        assert_eq!(client.complete(&a_second,&first).await.status(),404);
        let same = response_json(client.complete(&a,&first).await).await;
        assert_eq!(same,receipt);
        assert_eq!(receipt["avatar"],json!({"state":"pending","candidate":{"review":"pending"}}));
        let bytes = decision(&client,&ctx,&upstream,"p2-first",Some(&stable)).await;
        assert_ne!(bytes,JPEG);
        assert_eq!(client.request(Method::GET,"alpha",IMAGE_PATH,&a).send().await.unwrap().status(),404);
        assert!(ReconcileProfileAvatars.run(&ctx,&Vars::from_args(vec!["app:alpha".into()])).await.is_err());
        reconcile(&ctx).await;
        let image = client.request(Method::GET,"alpha",IMAGE_PATH,&a_second).send().await.unwrap();
        assert_eq!(image.status(),200);
        assert_eq!(image.headers()[header::CACHE_CONTROL],"private, no-store");
        assert_eq!(image.headers()[header::X_CONTENT_TYPE_OPTIONS],"nosniff");
        assert_eq!(image.bytes().await.unwrap().as_ref(),bytes);
        assert_eq!(client.request(Method::GET,"alpha",IMAGE_PATH,&a).header(header::RANGE,"bytes=0-1").send().await.unwrap().status(),416);
        assert_eq!(client.request(Method::HEAD,"alpha",IMAGE_PATH,&a).send().await.unwrap().status(),405);
        assert_eq!(client.request(Method::GET,"alpha",IMAGE_PATH,&other).send().await.unwrap().status(),404);
        assert_eq!(client.request(Method::GET,"beta",IMAGE_PATH,&b).send().await.unwrap().status(),404);
        assert_eq!(client.request(Method::GET,"beta",IMAGE_PATH,&a).send().await.unwrap().status(),401);
        let (second, _) = client.candidate(&a).await;
        let profile = client.own("alpha",&a,"/me/profile").await;
        assert_eq!(profile["avatar"]["state"],"active");
        assert_eq!(profile["avatar"]["candidate"]["review"],"pending");
        assert_eq!(client.request(Method::POST,"alpha","/me/privacy-consents",&a)
            .header(header::CONTENT_TYPE,"application/json").body(r#"{"purpose":"phone","noticeVersion":"p2-v1"}"#).send().await.unwrap().status(),204);
        // 上游 future 放在前面：`join!` 按顺序 poll，先让上游进入 accept 等待，
        // 再发请求，消除「请求先到而 wechat 未就绪 → 503」的竞态。
        let ((), bound) = tokio::join!(async {
            let (stream, headers, request) = upstream.request().await;
            assert!(headers.starts_with("POST /wxa/business/getuserphonenumber?access_token=synthetic-stable-token HTTP/1.1"));
            assert_eq!(request,json!({"code":"p2-phone-code","openid":"same-id"}));
            let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
            reply(stream,"200 OK",&json!({"errcode":0,"phone_info":{"phoneNumber":"2025550107","purePhoneNumber":"2025550107","countryCode":"1","watermark":{"appid":"wxFixtureM1App1","timestamp":timestamp}}}).to_string()).await;
        }, client.request(Method::POST,"alpha","/me/phone-verifications",&a)
            .header(header::CONTENT_TYPE,"application/json").body(r#"{"code":"p2-phone-code"}"#).send());
        assert_eq!(bound.unwrap().status(),200);
        let copy = client.own("alpha",&a,"/me/profile-data").await;
        assert_eq!(copy["phone"]["number"],"+12025550107");
        assert_eq!(copy["phone"]["purpose"],"phone");
        assert_eq!(copy["profile"]["avatar"],json!({"state":"active","readPath":"/api/v1/apps/alpha/me/profile/avatar"}));
        assert_eq!(callback(&client.http,&client.base,1,"alpha","p2-first","risky",20001).await,200);
        assert_eq!(client.request(Method::GET,"alpha",IMAGE_PATH,&a).send().await.unwrap().status(),200);
        let _ = decision(&client,&ctx,&upstream,"p2-second",None).await;
        db.execute_unprepared("CREATE FUNCTION reject_avatar_commit() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION '合成提交失败'; END $$;
          CREATE CONSTRAINT TRIGGER reject_avatar_commit AFTER UPDATE ON miniapp_profile_avatars DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (new.state='active') EXECUTE FUNCTION reject_avatar_commit();").await?;
        assert!(ReconcileProfileAvatars.run(&ctx,&Vars::default()).await.is_err());
        assert_eq!(client.own("alpha",&a,"/me/profile").await["avatar"]["candidate"]["review"],"pending");
        db.execute_unprepared("DROP TRIGGER reject_avatar_commit ON miniapp_profile_avatars").await?;
        reconcile(&ctx).await;
        assert_eq!(client.complete(&a,&first).await.status(),404);
        assert_eq!(client.complete(&a,&second).await.status(),202);
        let (rejected, _) = client.candidate(&a).await;
        let media = MediaReviews::get(&ctx).unwrap();
        let (count, ()) = tokio::join!(media.submit_batch("alpha"), async {
            let (stream, _, _) = upstream.request().await;
            reply(stream,"200 OK",r#"{"errcode":40004}"#).await;
        });
        assert_eq!(count, Ok(1));
        reconcile(&ctx).await;
        assert_eq!(client.own("alpha",&a,"/me/profile").await["avatar"]["candidate"]["review"],"rejected");
        assert_eq!(client.complete(&a,&rejected).await.status(),202);
        let (_, _) = client.candidate(&a).await;
        let (count, ()) = tokio::join!(media.submit_batch("alpha"), async {
            let (stream, _, _) = upstream.request().await;
            drop(stream);
        });
        assert_eq!(count, Ok(1));
        reconcile(&ctx).await;
        assert_eq!(client.own("alpha",&a,"/me/profile").await["avatar"]["candidate"]["review"],"unknown");
        assert_eq!(media.submit_batch("alpha").await,Ok(0));
        let (old, _) = client.candidate(&a).await;
        let _ = decision(&client,&ctx,&upstream,"p2-withdrawn",None).await;
        assert_eq!(client.request(Method::DELETE,"alpha","/me/privacy-consents/avatar",&a).send().await.unwrap().status(),204);
        assert_eq!(client.complete(&a,&old).await.status(),404);
        assert_eq!(client.request(Method::GET,"alpha",IMAGE_PATH,&a).send().await.unwrap().status(),404);
        let copy = client.own("alpha",&a,"/me/profile-data").await;
        assert_eq!(copy["phone"]["number"],"+12025550107");
        assert!(copy["profile"].get("avatar").is_none());
        client.grant("alpha",&a,"p2-v1").await;
        assert_eq!(callback(&client.http,&client.base,1,"alpha","p2-withdrawn","pass",100).await,200);
        reconcile(&ctx).await;
        assert_eq!(client.own("alpha",&a,"/me/profile").await["avatar"]["state"],"none");
        let (_, _) = client.candidate(&a).await;
        let _ = decision(&client,&ctx,&upstream,"p2-before-erase",None).await;
        reconcile(&ctx).await;
        assert_eq!(client.request(Method::GET,"alpha",IMAGE_PATH,&a).send().await.unwrap().status(),200);
        let (_, _) = client.candidate(&a).await;
        let _ = decision(&client,&ctx,&upstream,"p2-erased",None).await;
        let vars = Vars::default();
        let (settled, erase) = tokio::join!(ReconcileProfileAvatars.run(&ctx,&vars),client.request(Method::DELETE,"alpha","/me/profile-data",&a).header("X-Confirm-Erase","profile-privacy").send());
        settled.unwrap();
        assert_eq!(erase.unwrap().status(),204);
        assert_eq!(client.request(Method::GET,"alpha",IMAGE_PATH,&a).send().await.unwrap().status(),404);
        let erased = client.own("alpha",&a,"/me/profile-data").await;
        assert!(erased["profile"].get("avatar").is_none());
        assert!(erased.get("phone").is_none());
        assert_eq!(callback(&client.http,&client.base,1,"alpha","p2-erased","pass",100).await,200);
        reconcile(&ctx).await;
        client.grant("alpha",&a,"p2-v1").await;
        let (_, _) = client.candidate(&a).await;
        let _ = decision(&client,&ctx,&upstream,"p2-before-session-revoke",None).await;
        reconcile(&ctx).await;
        let (revoked, _) = client.candidate(&a).await;
        let _ = decision(&client,&ctx,&upstream,"p2-revoked-session",None).await;
        assert_eq!(client.request(Method::DELETE,"alpha","/sessions/current",&a).send().await.unwrap().status(),204);
        assert_eq!(client.complete(&a,&revoked).await.status(),401);
        assert_eq!(client.request(Method::GET,"alpha",IMAGE_PATH,&a).send().await.unwrap().status(),401);
        reconcile(&ctx).await;
        assert_eq!(client.request(Method::GET,"alpha",IMAGE_PATH,&a_second).send().await.unwrap().status(),200);
        assert!(client.own("alpha",&a_second,"/me/profile").await["avatar"].get("candidate").is_none());
        let prior_notice = client.reserve("alpha",&a_second,"image/jpeg").await;
        let next = boot(db,root.path(),stable.addr(),upstream.addr(),Some("https://media-fixture.example.invalid"),Some("p2-v2")).await;
        assert_eq!(client.upload(&prior_notice).await.status(),404);
        assert_eq!(client.request(Method::GET,"alpha",IMAGE_PATH,&a_second).send().await.unwrap().status(),404);
        assert!(client.own("alpha",&a_second,"/me/profile-data").await["profile"].get("avatar").is_none());
        db.execute_unprepared("UPDATE miniapp_profile_avatars SET next_check_at=clock_timestamp()").await?;
        reconcile(&next.app_context).await;
        db.execute_unprepared("DO $$ BEGIN IF EXISTS (SELECT FROM miniapp_profile_avatars) THEN RAISE EXCEPTION '未释放过版引用'; END IF; END $$;").await?;
        let report = PrivateFiles::get(&ctx).unwrap().reap(32).await.unwrap();
        assert!(report.removed >= 4);
        assert_eq!(report.failed,0);
        stop.send(()).unwrap();
        timeout(WAIT,server).await.unwrap().unwrap().unwrap();
        Ok(())
    }).await.unwrap();
}
