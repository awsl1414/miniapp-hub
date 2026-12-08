use sea_orm::prelude::Uuid;

use super::*;

pub(crate) fn with_session(
    mut actor: Authenticated,
    user: Uuid,
    digest: [u8; 32],
) -> Authenticated {
    actor.user = user;
    actor.digest = digest;
    actor
}

pub(crate) fn app_and_actor(
    app_id: AppId,
    appid: &str,
    secret: &str,
    stable_tokens: Option<Arc<AppAccessTokens>>,
) -> (EnabledApp, Authenticated) {
    let credentials = WechatCredentials::new(appid.into(), secret.into());
    (
        EnabledApp {
            id: app_id,
            credentials,
            quota: Mutex::default(),
            stable_tokens,
        },
        Authenticated {
            app: app_id,
            user: Uuid::from_u128(300),
            digest: [3; 32],
        },
    )
}
