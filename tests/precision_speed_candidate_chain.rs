//! 候选链路的标准 HTTP 验收：从已迁移的空库写入目录、双栏与证据，
//! 再通过真实路由读一次候选，断言 `200` 与候选形状。
//!
//! 证据由本用例显式写入，属于受控夹具：它们证明读取链路与排除规则正确，
//! 不证明真实节点已能双向测量。生产装载不登记适配器，因此真实数据仍为 503。

#[path = "common/db.rs"]
mod db;
#[allow(
    dead_code,
    reason = "复用未注册的产品内核：验收直接用内部写口准备发布事实与证据"
)]
#[path = "../src/miniapps/precision_speed/catalog/publication_gate.rs"]
mod publication_gate;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use loco_rs::app::Hooks;
use miniapp_hub::{
    app::App,
    integrations::wechat::{
        CodeSession, CodeSessionExchange, ExchangeError, SecretReadError, SecretReader,
        WechatCredentials,
    },
    platform::{auth::Dependencies, runtime::ControlledDependencies},
};
#[allow(
    unused_imports,
    reason = "计入内核的 platform 供被包含的发布模块解析 `crate::platform`"
)]
use miniapp_hub::{log_warn, miniapps, platform, telemetry};
use publication_gate::{
    Budget, Capacity, Completion, ConsumedPayload, DownloadEnd, HealthEvidence, MeasurementBinding,
    UploadReceipt,
    publication_facts::{
        Authority, Batch, ConfirmedInput, ControlFact, DomainColumns, Member, Publication, publish,
        with_current,
    },
    publication_snapshot::{
        EndpointFactRecord, HealthRecord, MeteringRecord, write_endpoint_fact, write_health,
        write_metering,
    },
};
use sea_orm::prelude::Uuid;
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tower::ServiceExt;

const HUB: &str = "https://hub.example.invalid";
const APP_KEY: &str = "chain-app";
const WECHAT_APP: &str = "wx00000000000000aa";
const ADAPTER: &str = "fixture-completion-v1";

const BUDGET: Budget = Budget {
    selection_max_ms: 1_200,
    selection_max_requests: 1,
    download_max_ms: 10_000,
    upload_max_ms: 10_000,
    download_max_bytes: 10_000_000_000,
    upload_max_bytes: 1_000_000_000,
    total_max_bytes: 11_000_000_000,
};

struct Secrets;

impl SecretReader for Secrets {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        match name {
            "CHAIN_APP_SECRET" => Ok("synthetic-secret".into()),
            _ => Err(SecretReadError),
        }
    }
}

#[async_trait::async_trait]
impl CodeSessionExchange for Secrets {
    async fn exchange(
        &self,
        _: &WechatCredentials,
        _: &str,
    ) -> std::result::Result<CodeSession, ExchangeError> {
        Err(ExchangeError::InvalidCode)
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn settings() -> Value {
    json!({
        "platform": {"apps": [{
            "key": APP_KEY,
            "id": Uuid::from_u128(1),
            "enabled": true,
            "product": "precision-speed",
            "wechat": {"app_id": WECHAT_APP, "secret_env": "CHAIN_APP_SECRET"}
        }]},
        "products": {"precision_speed": {
            "candidates": {"adapters": [ADAPTER], "download_source": "node"}
        }}
    })
}

fn member() -> Member {
    Member {
        id: "node-a".into(),
        label: "合成站 A".into(),
        operator: None,
        province: None,
        city: None,
        lat: None,
        lon: None,
        adapter_id: ADAPTER.into(),
        socket_url: "wss://node-a.example.invalid:8443/ws".into(),
        download_url: "https://node-a.example.invalid:8443/download".into(),
        upload_url: "https://node-a.example.invalid:8443/upload".into(),
        control: ControlFact::Socket,
    }
}

fn columns() -> DomainColumns {
    DomainColumns {
        requestdomain: vec![HUB.into(), "https://node-a.example.invalid:8443".into()],
        wsrequestdomain: vec!["wss://node-a.example.invalid".into()],
    }
}

async fn seed(db: &sea_orm::DatabaseConnection, now: u64) -> Value {
    use miniapp_hub::platform::applications::{AppId, Binding};
    let app = Binding::new(
        AppId::new(Uuid::from_u128(1)).unwrap(),
        APP_KEY.into(),
        WECHAT_APP.into(),
    )
    .unwrap();
    miniapp_hub::models::miniapp_applications::ensure_bindings(db, std::slice::from_ref(&app))
        .await
        .unwrap();
    let authority = Authority {
        binding: &app,
        catalog_source: "speedtest.cn/nodes-api",
        domain_source: "wechat/get-domain-info",
    };
    for (id, generation, input, observed) in [
        (
            "chain-catalog-1",
            1,
            ConfirmedInput::Catalog(&[member()]),
            now - 1_000,
        ),
        (
            "chain-domains-1",
            1,
            ConfirmedInput::Domains(&columns()),
            now - 1_000,
        ),
    ] {
        assert_eq!(
            publish(
                db,
                &authority,
                if generation == 1 {
                    None
                } else {
                    Some(generation - 1)
                },
                &Batch {
                    generation,
                    batch_id: id.into(),
                    observed_at_ms: observed,
                    expires_at_ms: Some(now + 600_000),
                },
                input,
                || Ok(now),
            )
            .await
            .unwrap(),
            Publication::Applied
        );
    }
    let revisions = with_current(db, &authority, now, async |_, facts| {
        Ok((
            facts.catalog.revision(),
            facts.domains.revision(),
            facts.members[0].endpoints().fingerprint(),
        ))
    })
    .await
    .unwrap()
    .unwrap();
    let measurement = MeasurementBinding {
        app_id: WECHAT_APP.into(),
        node_id: "node-a".into(),
        snapshot_version: revisions.0.clone(),
        catalog_revision: revisions.0.clone(),
        endpoint_revision: "endpoint-1".into(),
        domain_revision: revisions.1.clone(),
        endpoint_fingerprint: revisions.2,
        adapter_id: ADAPTER.into(),
    };
    write_endpoint_fact(
        db,
        app.id(),
        &revisions.0,
        &EndpointFactRecord {
            node_id: "node-a".into(),
            endpoint_revision: "endpoint-1".into(),
            adapter_id: ADAPTER.into(),
            endpoint_fingerprint: revisions.2,
            socket_port: 8443,
            payload_limits: BUDGET,
            expires_at_ms: now + 300_000,
        },
    )
    .await
    .unwrap();
    write_health(
        db,
        app.id(),
        &HealthRecord {
            binding: measurement.clone(),
            completed_at_ms: now - 10,
            expires_at_ms: now + 300_000,
            current_round: "round-1".into(),
            failure_streak: 0,
            evidence: HealthEvidence::Healthy {
                completion: Completion {
                    round: "round-1".into(),
                    download_end: Some(DownloadEnd {
                        round: "round-1".into(),
                        effective_bytes: 65_536,
                        elapsed_ms: 1_024,
                    }),
                    upload_end_receipt: Some(UploadReceipt {
                        ack_round: "round-1".into(),
                        server_received_bytes: 65_536,
                        elapsed_ms: 512,
                    }),
                    consumed_payload: ConsumedPayload {
                        download_bytes: 65_536,
                        upload_bytes: 65_536,
                    },
                },
            },
        },
    )
    .await
    .unwrap();
    write_metering(
        db,
        app.id(),
        &MeteringRecord {
            binding: measurement,
            budget: BUDGET,
            state: Capacity::Available,
            expires_at_ms: now + 300_000,
        },
    )
    .await
    .unwrap();
    json!({
        "catalog": revisions.0,
        "domains": revisions.1,
        "fingerprint": revisions.2,
        "endpoint_revision": "endpoint-1",
        "adapter": ADAPTER,
        "socket": "wss://node-a.example.invalid:8443/ws",
        "control": {"kind": "socket"},
        "budget": serde_json::to_value(BUDGET).unwrap(),
    })
}

async fn router(db: sea_orm::DatabaseConnection) -> loco_rs::Result<axum::Router> {
    let mut config = App::load_config(&loco_rs::environment::Environment::Test).await?;
    config.server.host = HUB.to_owned();
    config.settings = Some(settings());
    let ctx = crate::db::context::<App>(config, db).await?;
    let secrets = Arc::new(Secrets);
    ControlledDependencies::new(Dependencies {
        secrets: secrets.clone(),
        exchange: secrets,
        unix_millis: Arc::new(now_ms),
    })
    .stage(&ctx)?;
    loco_rs::boot::run_app::<App>(&loco_rs::boot::StartMode::ServerOnly, ctx)
        .await?
        .router
        .ok_or_else(|| loco_rs::Error::string("标准候选路由未注册"))
}

#[tokio::test]
async fn standard_route_answers_200_for_a_complete_catalog_and_evidence_chain() {
    db::Scope::run(async |scope| {
        // 空库：没有目录与证据，路由必须保持 503。
        let empty = router(scope.db().clone()).await?;
        let response = empty
            .clone()
            .oneshot(
                Request::get(format!(
                    "/api/v1/apps/{APP_KEY}/precision-speed/speed-tests/candidates"
                ))
                .body(Body::empty())
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");

        // 写入同一应用的目录、双栏与证据后，标准路由返回 200。
        let now = now_ms();
        let expected = seed(scope.db(), now).await;
        let router = router(scope.db().clone()).await?;
        let response = router
            .oneshot(
                Request::get(format!(
                    "/api/v1/apps/{APP_KEY}/precision-speed/speed-tests/candidates"
                ))
                .body(Body::empty())
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 32 * 1024).await.unwrap())
                .unwrap();
        assert_eq!(body["version"], 1);
        assert_eq!(body["snapshotVersion"], expected["catalog"]);
        assert_eq!(body["candidates"].as_array().unwrap().len(), 1);
        let candidate = &body["candidates"][0];
        assert_eq!(candidate["id"], "node-a");
        assert_eq!(candidate["adapterId"], expected["adapter"]);
        assert_eq!(candidate["socketUrl"], expected["socket"]);
        assert_eq!(candidate["control"], expected["control"]);
        assert_eq!(candidate["budget"], expected["budget"]);
        // 节点模式下地址跟着候选走：响应级只有来源标签，候选自带自己的 `/download`，
        // 下行的与上行的因此永远落在同一个节点上。
        assert_eq!(body["download"]["source"], "node");
        assert!(body["download"].get("url").is_none());
        assert_eq!(candidate["downloadUrl"], member().download_url);
        Ok(())
    })
    .await
    .unwrap();
}

/// 线上故障的 HTTP 回归：健康表里留着一条旧 schema 残留行（缺 `evidence` 等字段）
/// 时，标准候选路由必须仍是 200，只淘汰那一行对应的节点。
///
/// 修复前 `DatabaseEvidence::read` 把单行解码失败升级成整表 `Inconsistent`，
/// 整批候选 503。读侧的跳过会留下 `precision_speed_evidence_row_unreadable`
/// warn（断言在 `catalog::chain_tests` 的单元用例里，那里能捕获日志）。
#[tokio::test]
async fn legacy_evidence_row_keeps_the_standard_route_at_200() {
    use sea_orm::{ConnectionTrait, DbBackend, Statement};
    db::Scope::run(async |scope| {
        let now = now_ms();
        let expected = seed(scope.db(), now).await;
        // 旧 schema 的形状：只有 binding/completion/expiresAtMs/currentRound。
        let legacy = json!({
            "binding": {
                "appId": WECHAT_APP,
                "nodeId": "node-legacy",
                "snapshotVersion": "141-legacy",
                "catalogRevision": "141-legacy",
                "endpointRevision": "endpoint-legacy",
                "domainRevision": "141-legacy",
                "endpointFingerprint": vec![0u8; 32],
                "adapterId": ADAPTER,
            },
            "completion": {"round": "round-legacy"},
            "expiresAtMs": now + 300_000,
            "currentRound": "round-legacy",
        });
        scope
            .db()
            .execute_raw(Statement::from_sql_and_values(
                DbBackend::Postgres,
                "INSERT INTO precision_speed_node_health (app_id, member_key, evidence)
                 VALUES ($1, 'node-legacy', $2)",
                [Uuid::from_u128(1).into(), legacy.into()],
            ))
            .await
            .unwrap();

        let router = router(scope.db().clone()).await?;
        let response = router
            .oneshot(
                Request::get(format!(
                    "/api/v1/apps/{APP_KEY}/precision-speed/speed-tests/candidates"
                ))
                .body(Body::empty())
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 32 * 1024).await.unwrap())
                .unwrap();
        assert_eq!(body["snapshotVersion"], expected["catalog"]);
        let candidates = body["candidates"].as_array().unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0]["id"], "node-a");
        Ok(())
    })
    .await
    .unwrap();
}
