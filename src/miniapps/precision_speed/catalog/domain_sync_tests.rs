//! 双栏同步的受控验收：本机回环微信替身 + 独享 PostgreSQL。
//!
//! 替身只实现官方文档给出的最小形状：`POST /cgi-bin/stable_token` 发凭证，
//! `POST /wxa/getwxadevinfo?access_token=…` 带请求体 `{"action":"getserverdomain"}`。
//! 全部用例只连接 `127.0.0.1`，不访问公网、不伪造真实 AppID 配置；它们证明
//! 读取、解析与写入边界，不证明任何真实小程序的域名已配置或已生效。

use std::{collections::HashMap, time::Duration};

use axum::{
    Router,
    body::Bytes,
    extract::State as AxumState,
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    sync::{mpsc, oneshot},
    task::JoinHandle,
    time::timeout,
};

use super::{Synced, sync_app};
use crate::miniapps::precision_speed::catalog::publication_gate::publication_facts::{
    Authority, Batch, ConfirmedInput, ControlFact, DomainColumns, Member, Publication, publish,
    with_current,
};
use crate::{
    integrations::wechat::{
        WechatCredentials,
        access_token::AppAccessTokens,
        domain_info::{DomainInfoError, WechatDomainInfo},
    },
    platform::{
        applications::{AppId, Binding},
        auth::{EnabledApp, phone_fixture::app_and_actor},
    },
};

#[path = "../../../../tests/common/db.rs"]
#[allow(
    clippy::duplicate_mod,
    reason = "复用独享 PostgreSQL 护栏，不注册生产迁移"
)]
mod db;

const APP_ID: u128 = 0x1d0;
const APP_KEY: &str = "domain-sync-app";
const WECHAT_APP: &str = "wx-domain-sync-fixture";
const SECRET: &str = "synthetic-domain-secret";
const TOKEN: &str = "synthetic-domain-token";

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn binding() -> Binding {
    Binding::new(
        AppId::new(sea_orm::prelude::Uuid::from_u128(APP_ID)).unwrap(),
        APP_KEY.into(),
        WECHAT_APP.into(),
    )
    .unwrap()
}

fn authority(binding: &Binding) -> Authority<'_> {
    Authority {
        binding,
        catalog_source: crate::miniapps::precision_speed::catalog::CATALOG_SOURCE,
        domain_source: crate::miniapps::precision_speed::catalog::DOMAIN_SOURCE,
    }
}

/// 构造启用应用。`with_token` 为假时模拟缓存不可用（无启用凭证），
/// 用于证明 `NoToken` 仍只在两种发证方式都不可用时出现。
fn app(binding: &Binding, wire: std::net::SocketAddr, with_token: bool) -> EnabledApp {
    let tokens = with_token.then(|| {
        std::sync::Arc::new(
            AppAccessTokens::prepare(
                HashMap::from([(
                    binding.id(),
                    WechatCredentials::new(WECHAT_APP.into(), SECRET.into()),
                )]),
                Some(wire),
                std::time::Duration::from_secs(5),
            )
            .unwrap(),
        )
    });
    app_and_actor(binding.id(), WECHAT_APP, SECRET, tokens).0
}

fn member() -> Member {
    Member {
        id: "node-domain".into(),
        label: "合成域名节点".into(),
        operator: None,
        province: None,
        city: None,
        lat: None,
        lon: None,
        adapter_id: "speedtest-cn-v2".into(),
        socket_url: "wss://node.example.invalid:8443/ws".into(),
        download_url: "https://node.example.invalid:8443/download".into(),
        upload_url: "https://node.example.invalid:8443/upload".into(),
        control: ControlFact::Socket,
    }
}

async fn seed_catalog(db: &sea_orm::DatabaseConnection, binding: &Binding, now: u64) {
    crate::models::miniapp_applications::ensure_bindings(db, std::slice::from_ref(binding))
        .await
        .unwrap();
    assert_eq!(
        publish(
            db,
            &authority(binding),
            None,
            &Batch {
                generation: 1,
                batch_id: "domain-catalog-1".into(),
                observed_at_ms: now - 1_000,
                expires_at_ms: Some(now + 300_000),
            },
            ConfirmedInput::Catalog(&[member()]),
            || Ok(now),
        )
        .await
        .unwrap(),
        Publication::Applied
    );
}

/// 当前已发布双栏的修订号：健康证据按它绑定，内容未变时必须保持同一个值。
async fn published_revision(db: &sea_orm::DatabaseConnection, binding: &Binding) -> String {
    with_current(db, &authority(binding), now_ms(), async |_, facts| {
        Ok(facts.domains.revision())
    })
    .await
    .unwrap()
    .expect("双栏应已发布")
}

async fn published_domains(
    db: &sea_orm::DatabaseConnection,
    binding: &Binding,
    now: u64,
) -> Option<DomainColumns> {
    with_current(db, &authority(binding), now, async |_, facts| {
        Ok(DomainColumns {
            requestdomain: facts.domain_evidence.requestdomain,
            wsrequestdomain: facts.domain_evidence.wsrequestdomain,
        })
    })
    .await
    .unwrap()
}

fn success_body(request: &[&str], socket: &[&str]) -> Value {
    json!({
        "errcode": 0,
        "errmsg": "ok",
        "requestdomain": request,
        "wsrequestdomain": socket,
        "uploaddomain": [],
        "downloaddomain": [],
        "udpdomain": [],
        "bizdomain": []
    })
}

struct Call {
    uri: Uri,
    body: Bytes,
    reply: oneshot::Sender<Response>,
}

impl Call {
    fn token(self) {
        self.serve(
            StatusCode::OK,
            json!({"access_token": TOKEN, "expires_in": 7200}),
        );
    }

    fn serve(self, status: StatusCode, body: Value) {
        self.reply
            .send((status, body.to_string()).into_response())
            .unwrap();
    }
}

/// 同时承接稳定凭证与域名查询的本机替身。
struct Wire {
    addr: std::net::SocketAddr,
    calls: mpsc::UnboundedReceiver<Call>,
    task: JoinHandle<()>,
}

impl Wire {
    async fn start() -> Self {
        let (send, calls) = mpsc::unbounded_channel();
        let route = Router::new()
            .route("/cgi-bin/stable_token", post(Self::capture))
            .route("/cgi-bin/token", axum::routing::get(Self::capture))
            .route("/wxa/getwxadevinfo", post(Self::capture))
            .with_state(send);
        let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(socket, route).await.unwrap() });
        Self { addr, calls, task }
    }

    async fn capture(
        AxumState(send): AxumState<mpsc::UnboundedSender<Call>>,
        uri: Uri,
        _headers: HeaderMap,
        body: Bytes,
    ) -> Response {
        let (reply, response) = oneshot::channel();
        send.send(Call { uri, body, reply }).unwrap();
        response
            .await
            .unwrap_or_else(|_| StatusCode::SERVICE_UNAVAILABLE.into_response())
    }

    async fn next(&mut self) -> Call {
        timeout(Duration::from_secs(2), self.calls.recv())
            .await
            .unwrap()
            .unwrap()
    }

    async fn no_more(&mut self) {
        assert!(
            timeout(Duration::from_millis(50), self.calls.recv())
                .await
                .is_err(),
            "不应产生额外外部请求"
        );
    }

    fn client(&self) -> WechatDomainInfo {
        WechatDomainInfo::loopback(self.addr)
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[tokio::test]
async fn successful_read_publishes_both_columns() {
    db::Scope::run(async |scope| {
        let now = now_ms();
        let binding = binding();
        seed_catalog(scope.db(), &binding, now).await;
        let mut wire = Wire::start().await;
        let app = app(&binding, wire.addr, true);
        let client = wire.client();

        let upstream = async {
            let token = wire.next().await;
            assert_eq!(token.uri.path(), "/cgi-bin/stable_token");
            token.token();
            let query = wire.next().await;
            assert_eq!(query.uri.path(), "/wxa/getwxadevinfo");
            assert!(
                query
                    .uri
                    .query()
                    .unwrap()
                    .split('&')
                    .any(|pair| pair == format!("access_token={TOKEN}"))
            );
            assert_eq!(
                serde_json::from_slice::<Value>(&query.body).unwrap(),
                json!({"action": "getserverdomain"})
            );
            query.serve(
                StatusCode::OK,
                success_body(
                    &[
                        "https://hub.example.invalid",
                        "https://node.example.invalid:8443",
                    ],
                    &["wss://node.example.invalid"],
                ),
            );
        };
        let ((), outcome) = tokio::join!(
            upstream,
            sync_app(scope.db(), &app, &binding, &client, now_ms)
        );
        assert_eq!(outcome.unwrap(), Synced::Applied { generation: 1 });
        let published = published_domains(scope.db(), &binding, now_ms())
            .await
            .expect("双栏应已发布");
        assert_eq!(
            published.requestdomain,
            vec![
                "https://hub.example.invalid".to_owned(),
                "https://node.example.invalid:8443".to_owned()
            ]
        );
        assert_eq!(
            published.wsrequestdomain,
            vec!["wss://node.example.invalid".to_owned()]
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn rejected_token_is_reported_without_writing_domains() {
    db::Scope::run(async |scope| {
        let now = now_ms();
        let binding = binding();
        seed_catalog(scope.db(), &binding, now).await;
        let mut wire = Wire::start().await;
        let app = app(&binding, wire.addr, true);
        let client = wire.client();

        let upstream = async {
            wire.next().await.token();
            wire.next().await.serve(
                StatusCode::OK,
                json!({"errcode": 40001, "errmsg": "invalid credential"}),
            );
        };
        let ((), outcome) = tokio::join!(
            upstream,
            sync_app(scope.db(), &app, &binding, &client, now_ms)
        );
        assert_eq!(
            outcome.unwrap(),
            Synced::FetchFailed(DomainInfoError::RejectedToken)
        );
        assert!(
            published_domains(scope.db(), &binding, now_ms())
                .await
                .is_none()
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn malformed_response_keeps_previous_domains() {
    db::Scope::run(async |scope| {
        let now = now_ms();
        let binding = binding();
        seed_catalog(scope.db(), &binding, now).await;
        let original = DomainColumns {
            requestdomain: vec!["https://node.example.invalid:8443".into()],
            wsrequestdomain: vec!["wss://node.example.invalid".into()],
        };
        assert_eq!(
            publish(
                scope.db(),
                &authority(&binding),
                None,
                &Batch {
                    generation: 1,
                    batch_id: "domain-seed-1".into(),
                    observed_at_ms: now - 1_000,
                    expires_at_ms: Some(now + 600_000),
                },
                ConfirmedInput::Domains(&original),
                || Ok(now),
            )
            .await
            .unwrap(),
            Publication::Applied
        );

        let mut wire = Wire::start().await;
        let app = app(&binding, wire.addr, true);
        let client = wire.client();
        let upstream = async {
            wire.next().await.token();
            // 缺 wsrequestdomain：结构不完整，按畸形拒绝。
            wire.next().await.serve(
                StatusCode::OK,
                json!({"errcode": 0, "requestdomain": ["https://x.example"]}),
            );
        };
        let ((), outcome) = tokio::join!(
            upstream,
            sync_app(scope.db(), &app, &binding, &client, now_ms)
        );
        assert_eq!(
            outcome.unwrap(),
            Synced::FetchFailed(DomainInfoError::Malformed)
        );
        let kept = published_domains(scope.db(), &binding, now_ms())
            .await
            .expect("旧双栏应保留");
        assert_eq!(kept.requestdomain, original.requestdomain);
        assert_eq!(kept.wsrequestdomain, original.wsrequestdomain);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn app_without_token_cache_never_calls_out() {
    db::Scope::run(async |scope| {
        let now = now_ms();
        let binding = binding();
        seed_catalog(scope.db(), &binding, now).await;
        let mut wire = Wire::start().await;
        let app = app(&binding, wire.addr, false);
        let client = wire.client();
        let outcome = sync_app(scope.db(), &app, &binding, &client, now_ms).await;
        assert_eq!(outcome.unwrap(), Synced::NoToken);
        wire.no_more().await;
        assert!(
            published_domains(scope.db(), &binding, now_ms())
                .await
                .is_none()
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 稳定端点不可用（如 `40125`）时回退普通端点拿到凭证，并据此读取双栏。
/// 这是真实 AppID 的典型形态：同一 AppSecret 在普通端点可用。
#[tokio::test]
async fn stable_rejection_falls_back_to_plain_token_and_publishes_domains() {
    db::Scope::run(async |scope| {
        let now = now_ms();
        let binding = binding();
        seed_catalog(scope.db(), &binding, now).await;
        let mut wire = Wire::start().await;
        let app = app(&binding, wire.addr, true);
        let client = wire.client();

        let upstream = async {
            let stable = wire.next().await;
            assert_eq!(stable.uri.path(), "/cgi-bin/stable_token");
            stable.serve(
                StatusCode::OK,
                json!({"errcode": 40125, "errmsg": "invalid appsecret"}),
            );
            let plain = wire.next().await;
            assert_eq!(plain.uri.path(), "/cgi-bin/token");
            plain.token();
            let query = wire.next().await;
            assert_eq!(query.uri.path(), "/wxa/getwxadevinfo");
            assert!(
                query
                    .uri
                    .query()
                    .unwrap()
                    .split('&')
                    .any(|pair| pair == format!("access_token={TOKEN}"))
            );
            query.serve(
                StatusCode::OK,
                success_body(
                    &["https://hub.example.invalid"],
                    &["wss://node.example.invalid"],
                ),
            );
        };
        let ((), outcome) = tokio::join!(
            upstream,
            sync_app(scope.db(), &app, &binding, &client, now_ms)
        );
        assert_eq!(outcome.unwrap(), Synced::Applied { generation: 1 });
        let published = published_domains(scope.db(), &binding, now_ms())
            .await
            .expect("回退取得的凭证应能读取并发布双栏");
        assert_eq!(
            published.requestdomain,
            vec!["https://hub.example.invalid".to_owned()]
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn missing_catalog_skips_without_token_or_network() {
    db::Scope::run(async |scope| {
        let binding = binding();
        crate::models::miniapp_applications::ensure_bindings(
            scope.db(),
            std::slice::from_ref(&binding),
        )
        .await
        .unwrap();
        let mut wire = Wire::start().await;
        let app = app(&binding, wire.addr, true);
        let client = wire.client();
        let outcome = sync_app(scope.db(), &app, &binding, &client, now_ms).await;
        assert_eq!(outcome.unwrap(), Synced::NoCatalog);
        wire.no_more().await;
        Ok(())
    })
    .await
    .unwrap();
}

/// 连续两轮读到完全相同的内容：第二轮只续期，不换修订号。
///
/// 双栏修订号是健康证据的归属之一：换修订号就会把刚测完的健康证据作废，
/// 而内容一字未改时这属于无谓作废，候选会在每个周期固定空窗一段。
#[tokio::test]
async fn unchanged_content_renews_without_changing_revision() {
    db::Scope::run(async |scope| {
        let now = now_ms();
        let binding = binding();
        seed_catalog(scope.db(), &binding, now).await;
        let mut wire = Wire::start().await;
        let app = app(&binding, wire.addr, true);
        let client = wire.client();
        // 观察时间必须严格递增：同一毫秒内的两轮会被发布层判为内容冲突。
        let clock = std::sync::atomic::AtomicU64::new(now);
        let next_ms = || clock.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut first_revision = String::new();
        for generation in 1..=2 {
            let upstream = async {
                // 第一轮取凭证；第二轮凭证仍在有效期内，可能不再请求稳定凭证。
                let first = wire.next().await;
                if first.uri.path() == "/cgi-bin/stable_token" {
                    first.token();
                    wire.next().await.serve(
                        StatusCode::OK,
                        success_body(
                            &["https://hub.example.invalid"],
                            &["wss://node.example.invalid"],
                        ),
                    );
                } else {
                    first.serve(
                        StatusCode::OK,
                        success_body(
                            &["https://hub.example.invalid"],
                            &["wss://node.example.invalid"],
                        ),
                    );
                }
            };
            let ((), outcome) = tokio::join!(
                upstream,
                sync_app(scope.db(), &app, &binding, &client, &next_ms)
            );
            let revision = published_revision(scope.db(), &binding).await;
            match generation {
                // 首次读到完整双栏：内容从无到有，修订号随之建立。
                1 => {
                    assert_eq!(outcome.unwrap(), Synced::Applied { generation });
                    first_revision = revision;
                }
                // 第二轮内容完全相同：批次代次继续前进（有效期必须续），但修订号不变。
                _ => {
                    assert_eq!(outcome.unwrap(), Synced::Unchanged);
                    assert_eq!(revision, first_revision, "同内容重发不得换修订号");
                }
            }
        }
        let published = published_domains(scope.db(), &binding, now_ms())
            .await
            .expect("双栏应已发布");
        assert_eq!(
            published.requestdomain,
            vec!["https://hub.example.invalid".to_owned()]
        );
        Ok(())
    })
    .await
    .unwrap();
}

/// 内容变化时必须换修订号：旧健康证据不能继承到新的双栏。
#[tokio::test]
async fn changed_content_advances_revision() {
    db::Scope::run(async |scope| {
        let now = now_ms();
        let binding = binding();
        seed_catalog(scope.db(), &binding, now).await;
        let mut wire = Wire::start().await;
        let app = app(&binding, wire.addr, true);
        let client = wire.client();
        let clock = std::sync::atomic::AtomicU64::new(now);
        let next_ms = || clock.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut revisions = Vec::new();
        for (generation, request, socket) in [
            (
                1,
                "https://hub.example.invalid",
                "wss://node.example.invalid",
            ),
            (
                2,
                "https://hub.example.invalid",
                "wss://node2.example.invalid",
            ),
        ] {
            let upstream = async {
                let first = wire.next().await;
                let body = success_body(&[request], &[socket]);
                if first.uri.path() == "/cgi-bin/stable_token" {
                    first.token();
                    wire.next().await.serve(StatusCode::OK, body);
                } else {
                    first.serve(StatusCode::OK, body);
                }
            };
            let ((), outcome) = tokio::join!(
                upstream,
                sync_app(scope.db(), &app, &binding, &client, &next_ms)
            );
            assert_eq!(outcome.unwrap(), Synced::Applied { generation });
            revisions.push(published_revision(scope.db(), &binding).await);
        }
        assert_ne!(revisions[0], revisions[1], "内容变化必须换修订号");
        Ok(())
    })
    .await
    .unwrap();
}

/// 回环构造函数拒绝非回环地址，替身端点不能被误用到生产。
#[test]
fn loopback_endpoint_rejects_non_loopback_addresses() {
    let result =
        std::panic::catch_unwind(|| WechatDomainInfo::loopback("203.0.113.1:443".parse().unwrap()));
    assert!(result.is_err());
}
