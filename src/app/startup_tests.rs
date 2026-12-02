use std::sync::Mutex;

use sea_orm::DatabaseConnection;
use serde_json::{Value, json};

use super::*;
use crate::{
    integrations::wechat::{SecretReadError, SecretReader, WechatClient},
    miniapps::precision_speed::community::Community,
    platform::{auth::Dependencies, runtime::ControlledDependencies},
};

#[derive(Default)]
struct Reader {
    reads: Mutex<Vec<String>>,
}

impl SecretReader for Reader {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        self.reads.lock().unwrap().push(name.to_owned());
        match name {
            "SYNTHETIC_APP_SECRET" => Ok("synthetic-wechat".into()),
            _ => Err(SecretReadError),
        }
    }
}

pub(crate) fn stage_synthetic_auth(ctx: &AppContext) {
    ControlledDependencies::new(Dependencies {
        secrets: Arc::new(Reader::default()),
        exchange: Arc::new(WechatClient::new(std::time::Duration::from_secs(1)).unwrap()),
        unix_millis: Arc::new(|| 0),
    })
    .stage(ctx)
    .unwrap();
}

async fn context(settings: Value, reader: Arc<Reader>) -> AppContext {
    let mut config = App::load_config(&Environment::Test).await.unwrap();
    config.settings = Some(settings);
    let ctx = AppContext::builder(Environment::Test, DatabaseConnection::default(), config).build();
    let ctx = App::after_context(ctx).await.unwrap();
    ControlledDependencies::new(Dependencies {
        secrets: reader,
        exchange: Arc::new(WechatClient::new(std::time::Duration::from_secs(1)).unwrap()),
        unix_millis: Arc::new(|| 0),
    })
    .stage(&ctx)
    .unwrap();
    ctx
}

#[tokio::test]
async fn unbound_start_installs_no_community_and_reads_no_secrets() {
    let reader = Arc::new(Reader::default());
    let ctx = context(json!({"products":{"precision_speed":{}}}), reader.clone()).await;
    assert!(resolve_community(&ctx, "example").is_err());
    App::before_run(&ctx).await.unwrap();
    assert!(resolve_community(&ctx, "example").unwrap().is_none());
    assert!(Community::get(&ctx).is_none());
    assert!(reader.reads.lock().unwrap().is_empty());
}
