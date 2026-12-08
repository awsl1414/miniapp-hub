use serde_json::json;

use super::*;
use crate::integrations::wechat::phone::tests::{listener, read_request, response, stable_request};

const PROBE_CODE: &str = "p3-wire-late-component-code";
const UNKNOWN_CODE: &str = "p3-wire-unknown-component-code";
const TOKEN: &str = "p3-wire-stable-token";
const APPID: &str = "p3-app-1";
const APP_SECRET: &str = "p3-wire-synthetic-secret";

#[tokio::test]
async fn p3_persistence_real_wire_wait_does_not_hold_subject_lock_and_never_replays() {
    isolated(|db| async move {
        let stable = listener().await;
        let wire = listener().await;
        let actor = actor(&db, 1, 101, 1).await;
        let tokens = Arc::new(crate::integrations::wechat::access_token::AppAccessTokens::prepare(
            HashMap::from([(actor.app_id(), crate::integrations::wechat::WechatCredentials::new(APPID.into(), APP_SECRET.into()))]), Some(stable.local_addr().unwrap()), WINDOW).unwrap());
        let (enabled, _) = app_and_actor(actor.app_id(), APPID, APP_SECRET, Some(tokens));
        let wechat = WechatPhone::loopback_fixture(wire.local_addr().unwrap(), || UNIX_EPOCH + Duration::from_secs(1_800_000_000));
        let keys = keys();
        let not_sent = begin_for(&db,&actor,&keys,"synthetic-invalidated-before-send").await.unwrap();
        let subject = Subject::for_write(&db,&actor).await.unwrap();
        invalidate_in_transaction(&subject).await.unwrap();
        subject.commit().await.unwrap();
        assert!(matches!(not_sent.redeem(&db,&enabled,&actor,&wechat).await.result,Err(PrivacyError::Conflict)));
        assert!(tokio::time::timeout(Duration::from_millis(60),stable.accept()).await.is_err());
        assert!(tokio::time::timeout(Duration::from_millis(60),wire.accept()).await.is_err());
        let pending = begin_for(&db,&actor,&keys,PROBE_CODE).await.unwrap();
        let upstream = async {
            stable_request(&stable, APPID, APP_SECRET,TOKEN).await;
            let (stream,url,body) = read_request(&wire,"/wxa/business/getuserphonenumber").await;
            assert!(url.query_pairs().eq([("access_token".into(),TOKEN.into())]));
            assert!(body == json!({"code":PROBE_CODE,"openid":"p3-synthetic-open-00000000-0000-0000-0000-000000000065"}));
            let subject = Subject::for_write(&db,&actor).await.unwrap();
            invalidate_in_transaction(&subject).await.unwrap();
            subject.set_consent(VERSION,PURPOSE,false).await.unwrap();
            subject.commit().await.unwrap();
            consent(&db,&actor,VERSION,PURPOSE).await;
            response(stream,"200 OK","",json!({"errcode":0,"phone_info":{"phoneNumber":PHONE,"purePhoneNumber":"2025550107","countryCode":"1","watermark":{"appid":APPID,"timestamp":1_800_000_000}}}).to_string().as_bytes()).await;
        };
        let (_, reply) = tokio::join!(upstream,pending.redeem(&db,&enabled,&actor,&wechat));
        assert!(reply.result.is_ok());
        assert!(matches!(reply.finish(&db,&actor,&keys).await,Err(PrivacyError::Conflict)));
        assert!(matches!(begin_for(&db,&actor,&keys,PROBE_CODE).await,Err(PrivacyError::Rejected)));
        let pending = begin_for(&db,&actor,&keys,UNKNOWN_CODE).await.unwrap();
        let upstream = async {
            let (stream,_,body) = read_request(&wire,"/wxa/business/getuserphonenumber").await;
            assert!(body["code"] == UNKNOWN_CODE);
            drop(stream);
        };
        let (_, reply) = tokio::join!(upstream,pending.redeem(&db,&enabled,&actor,&wechat));
        assert!(matches!(reply.result,Err(PrivacyError::Unavailable)));
        assert!(matches!(reply.finish(&db,&actor,&keys).await,Err(PrivacyError::Unavailable)));
        assert!(matches!(begin_for(&db,&actor,&keys,UNKNOWN_CODE).await,Err(PrivacyError::Rejected)));
        assert!(tokio::time::timeout(Duration::from_millis(60),wire.accept()).await.is_err());
        assert_eq!(count(&db,"miniapp_phone_bindings").await,0);
    }).await;
}

#[tokio::test]
async fn p3_same_code_cross_subject_single_post_and_independent_app_lease() {
    isolated(async |db| {
        use crate::integrations::wechat::{WechatCredentials, access_token::AppAccessTokens};
        let stable = listener().await;
        let wire = listener().await;
        let a = actor(&db, 1, 101, 1).await;
        let other = actor(&db, 1, 102, 2).await;
        let b = actor(&db, 2, 201, 3).await;
        const OPEN: &str = "p3-shared-open-synthetic";
        const APP_B: &str = "p3-app-2";
        const SECRET_B: &str = "p3-wire-other-secret";
        const TOKEN_B: &str = "p3-wire-other-token";
        run(&db, "UPDATE miniapp_identities SET open_id=$1 WHERE id IN ($2,$3)", [OPEN.into(), a.user_id().into(), b.user_id().into()]).await;
        let tokens = Arc::new(AppAccessTokens::prepare(HashMap::from([
            (a.app_id(), WechatCredentials::new(APPID.into(), APP_SECRET.into())),
            (b.app_id(), WechatCredentials::new(APP_B.into(), SECRET_B.into())),
        ]), Some(stable.local_addr().unwrap()), WINDOW).unwrap());
        let (app_a, _) = app_and_actor(a.app_id(), APPID, APP_SECRET, Some(Arc::clone(&tokens)));
        let (app_b, _) = app_and_actor(b.app_id(), APP_B, SECRET_B, Some(tokens));
        let keys = keys();
        let wechat = WechatPhone::loopback_fixture(wire.local_addr().unwrap(), || UNIX_EPOCH + Duration::from_secs(1_800_000_000));
        let (p, q) = tokio::join!(begin_for(&db,&a,&keys,PROBE_CODE),begin_for(&db,&other,&keys,PROBE_CODE));
        let (winner, first) = match (p, q) {
            (Ok(first), Err(PrivacyError::Rejected)) => (&a, first),
            (Err(PrivacyError::Rejected), Ok(first)) => (&other, first),
            _ => panic!("同一应用同一码只应有一个认领"),
        };
        let upstream = async {
            stable_request(&stable, APPID, APP_SECRET, TOKEN).await;
            let (socket, url, body) = read_request(&wire, "/wxa/business/getuserphonenumber").await;
            assert!(url.query_pairs().eq([("access_token".into(), TOKEN.into())]));
            let open = if winner.user_id() == a.user_id() { OPEN.into() } else { format!("p3-synthetic-open-{}", other.user_id()) };
            assert_eq!(body, json!({"code":PROBE_CODE,"openid":open}));
            response(socket, "200 OK", "", b"{\"errcode\":40029}").await;
        };
        let ((), result) = tokio::join!(upstream, first.redeem(&db,&app_a,winner,&wechat));
        assert!(matches!(result.result, Err(PrivacyError::Rejected)));
        assert!(tokio::time::timeout(Duration::from_millis(50), wire.accept()).await.is_err());
        let second = begin_for(&db,&b,&keys,PROBE_CODE).await.unwrap();
        let upstream = async {
            stable_request(&stable, APP_B, SECRET_B, TOKEN_B).await;
            let (socket, url, body) = read_request(&wire, "/wxa/business/getuserphonenumber").await;
            assert!(url.query_pairs().eq([("access_token".into(), TOKEN_B.into())]));
            assert_eq!(body, json!({"code":PROBE_CODE,"openid":OPEN}));
            response(socket, "200 OK", "", json!({"errcode":0,"phone_info":{"phoneNumber":PHONE,"purePhoneNumber":"2025550107","countryCode":"1","watermark":{"appid":APP_B,"timestamp":1_800_000_000}}}).to_string().as_bytes()).await;
        };
        let ((), result) = tokio::join!(upstream, second.redeem(&db,&app_b,&b,&wechat));
        assert!(result.finish(&db,&b,&keys).await.is_ok());
        assert!(own(&db,&b,&keys).await.unwrap().is_some());
        assert!(own(&db,&a,&keys).await.unwrap().is_none());
        assert_eq!(count(&db,"miniapp_phone_claims").await,2);
    }).await;
}
