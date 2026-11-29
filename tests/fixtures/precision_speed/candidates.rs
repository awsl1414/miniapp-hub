use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime},
};

use async_trait::async_trait;
use loco_rs::{
    Error, Result,
    app::Hooks,
    boot::{self, StartMode},
    environment::Environment,
};
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    miniapps::precision_speed::catalog::{
        ApprovalEvidence, Catalog, CatalogNode, EndpointUrls, ProbeResult, SyncSnapshot,
    },
    platform::{applications::AppId, auth::Dependencies, runtime::ControlledDependencies},
};
use sea_orm::{
    DatabaseConnection,
    prelude::{DateTimeUtc, DateTimeWithTimeZone as Timestamp, Uuid},
};
use serde_json::json;

#[derive(Default)]
pub struct Wechat(AtomicUsize);

impl SecretReader for Wechat {
    fn read(&self, _: &str) -> std::result::Result<String, SecretReadError> {
        Ok("synthetic-secret".into())
    }
}

#[async_trait]
impl CodeSessionExchange for Wechat {
    async fn exchange(
        &self,
        _: &WechatCredentials,
        _: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Err(ExchangeError::InvalidCode)
    }
}

impl Wechat {
    pub fn exchanges(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

pub fn app(index: u128) -> AppId {
    AppId::new(Uuid::from_u128(index)).unwrap()
}

pub async fn router(
    db: DatabaseConnection,
    enabled: bool,
    limit: u32,
    deadline: u64,
) -> Result<(axum::Router, Arc<Wechat>)> {
    let mut config = App::load_config(&Environment::Test).await?;
    let apps = [
        "candidate-a",
        "candidate-b",
        "candidate-empty",
        "candidate-disabled",
        "candidate-off",
        "candidate-limited",
        "candidate-other",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, key)| {
        json!({
            "key": key,
            "id": app(i as u128 + 1).as_uuid(),
            "enabled": i != 3,
            "wechat": {"app_id": key, "secret_env": "CANDIDATE_TEST_SECRET"},
            "capabilities": {"speed_test_candidates": enabled && matches!(i, 0..=2 | 5 | 6)}
        })
    })
    .collect::<Vec<_>>();
    config.settings = Some(json!({"platform": {
        "apps": apps,
        "speed_test_candidates": {"requests_per_minute": limit, "query_timeout_ms": deadline}
    }}));
    let ctx = crate::common::db::context::<App>(config, db).await?;
    let wechat = Arc::new(Wechat::default());
    ControlledDependencies::new(Dependencies {
        secrets: wechat.clone(),
        exchange: wechat.clone(),
        unix_millis: Arc::new(|| 0),
    })
    .stage(&ctx)?;
    let router = boot::run_app::<App>(&StartMode::ServerOnly, ctx)
        .await?
        .router
        .ok_or_else(|| Error::string("合成候选路由未注册"))?;
    Ok((router, wechat))
}

pub fn urls(host: &str) -> EndpointUrls {
    EndpointUrls {
        ping_url: format!("https://{host}.example.invalid/hello"),
        download_url: format!("https://{host}.example.invalid/download"),
        upload_url: format!("https://{host}.example.invalid/upload"),
    }
}

pub fn now() -> Timestamp {
    DateTimeUtc::from(SystemTime::now()).fixed_offset()
}

pub async fn publish(db: &DatabaseConnection, host_a: &str) -> Result<String> {
    let node = |host: &str, known: bool| CatalogNode {
        country_code: "CN".into(),
        province: known.then(|| "广东".into()),
        city: None,
        operator: known.then(|| "电信".into()),
        urls: urls(host),
    };
    let snapshot = SyncSnapshot::new(
        format!("synthetic-{host_a}"),
        host_a.as_bytes(),
        now(),
        [
            ("a".into(), node(host_a, true)),
            ("b".into(), node("b", false)),
        ],
    )
    .map_err(Error::wrap)?;
    let head = Catalog::head(db).await.map_err(Error::wrap)?;
    let head = Catalog::publish(db, head.revision, snapshot)
        .await
        .map_err(Error::wrap)?;
    Ok(head
        .version
        .ok_or_else(|| Error::string("合成目录未发布"))?
        .to_string())
}

pub async fn seed(db: &DatabaseConnection) -> Result<String> {
    let version = publish(db, "a").await?;
    approve_nodes(db, [(1, "a"), (2, "b"), (6, "a"), (7, "b")]).await?;
    Ok(version)
}

pub async fn approve_nodes(
    db: &DatabaseConnection,
    nodes: impl IntoIterator<Item = (u128, &'static str)>,
) -> Result<()> {
    for (i, node) in nodes {
        let app = app(i);
        let checked_at = now();
        Catalog::approve(
            db,
            app,
            node,
            &urls(node),
            ApprovalEvidence {
                mainland_exit_ref: "synthetic-mainland".into(),
                free_operator_permission_ref: "synthetic-permission".into(),
                max_probes_per_hour: 6,
                wechat_registration_ref: "synthetic-wechat".into(),
                device_acceptance_ref: "synthetic-device".into(),
                valid_until: checked_at + Duration::from_secs(3600),
            },
            checked_at,
        )
        .await
        .map_err(Error::wrap)?;
        for target in Catalog::probe_targets(db, app, checked_at)
            .await
            .map_err(Error::wrap)?
        {
            Catalog::record_probe(
                db,
                &target,
                checked_at,
                checked_at,
                ProbeResult::Success { latency_ms: 12 },
            )
            .await
            .map_err(Error::wrap)?;
        }
    }
    Ok(())
}
