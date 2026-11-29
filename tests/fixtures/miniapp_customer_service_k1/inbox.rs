use std::{
    fmt::Write as _,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};

use aws_lc_rs::{
    cipher::{AES_256, EncryptingKey, EncryptionContext, UnboundCipherKey},
    digest::{SHA1_FOR_LEGACY_USE_ONLY, digest},
    iv::FixedLength,
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use migration::{Migrator, MigratorTrait};
use miniapp_hub::{
    integrations::wechat::{
        callback::{CallbackVerifier, VerifiedCallback},
        customer_service_events::{CustomerServiceEvent, CustomerText, parse},
    },
    platform::applications::{AppId, Binding, ensure_bindings},
};
use reqwest::Url;
use sea_orm::{ConnectOptions, ConnectionTrait, Database, DatabaseConnection, prelude::Uuid};
use serde_json::json;

pub const NOW: u64 = 1_750_000_000;
pub const WEEK: u64 = 7 * 86400;
pub const SENDER: &str = "synthetic-k1-sender";
const DATABASE: &str = "miniapp_hub_customer_k1_clean_implementation_test";

pub fn app(id: u8) -> AppId {
    AppId::new(Uuid::from_u128(id.into())).unwrap()
}

pub struct Envelope {
    verifier: CallbackVerifier<AppId>,
    query: String,
    body: Vec<u8>,
}

impl Envelope {
    pub fn request_parts(&self) -> (&str, Vec<u8>) {
        (&self.query, self.body.clone())
    }

    pub fn verify(&self, now: u64) -> VerifiedCallback<AppId> {
        self.verifier
            .verify_post(&self.query, &self.body, now)
            .unwrap()
    }
}

pub fn envelope(id: u8, msg: u64, created: u64, signed: u64, body: &str) -> Envelope {
    signed_payload(
        id,
        signed,
        json!({"ToUserName": "gh_synthetic", "FromUserName": SENDER,
        "MsgType": "text", "CreateTime": created, "MsgId": msg, "Content": body}),
    )
}

pub fn signed_payload(id: u8, signed: u64, payload: serde_json::Value) -> Envelope {
    let wx_app = format!("wxSynthK1{id}");
    let token = format!("SyntheticK1Token{id}");
    let key = [id; 32];
    let payload = payload.to_string();
    let mut frame = b"0123456789012345".to_vec();
    frame.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_be_bytes());
    frame.extend_from_slice(payload.as_bytes());
    frame.extend_from_slice(wx_app.as_bytes());
    let padding = 32 - frame.len() % 32;
    frame.resize(frame.len() + padding, u8::try_from(padding).unwrap());
    let cipher = EncryptingKey::cbc(UnboundCipherKey::new(&AES_256, &key).unwrap()).unwrap();
    let iv = FixedLength::from(<[u8; 16]>::try_from(&key[..16]).unwrap());
    cipher
        .less_safe_encrypt(&mut frame, EncryptionContext::Iv128(iv))
        .unwrap();
    let encrypted = STANDARD.encode(frame);
    let timestamp = signed.to_string();
    let nonce = "syntheticNonce";
    let mut signed = [token.as_str(), &timestamp, nonce, &encrypted];
    signed.sort_unstable();
    let signature = digest(&SHA1_FOR_LEGACY_USE_ONLY, signed.concat().as_bytes());
    let mut hex = String::new();
    for byte in signature.as_ref() {
        write!(hex, "{byte:02x}").unwrap();
    }
    Envelope {
        verifier: CallbackVerifier::new(app(id), &wx_app, &token, &STANDARD_NO_PAD.encode(key))
            .unwrap(),
        query: format!("timestamp={timestamp}&nonce={nonce}&msg_signature={hex}"),
        body: serde_json::to_vec(&json!({"Encrypt": encrypted})).unwrap(),
    }
}

pub fn text(event: VerifiedCallback<AppId>) -> CustomerText {
    let CustomerServiceEvent::Text(text) = parse(event).unwrap() else {
        panic!("合成客服文本未映射");
    };
    text
}

pub fn allowed_database(url: &Url) -> Option<&str> {
    if !matches!(url.scheme(), "postgres" | "postgresql") {
        return None;
    }
    let name = url.path().strip_prefix('/')?;
    let is_loopback = url
        .host_str()
        .and_then(|host| host.trim_matches(['[', ']']).parse::<IpAddr>().ok())
        .is_some_and(|ip| {
            ip == IpAddr::V4(Ipv4Addr::LOCALHOST) || ip == IpAddr::V6(Ipv6Addr::LOCALHOST)
        });
    match name {
        DATABASE
            if !url.query_pairs().any(|(key, _)| {
                matches!(key.as_ref(), "dbname" | "database" | "host" | "port")
            }) =>
        {
            Some(name)
        }
        "miniapp_hub_test" if is_loopback && url.query().is_none() => Some(name),
        _ => None,
    }
}

pub struct Isolation {
    uri: String,
    admin: DatabaseConnection,
    schema: String,
    pub db: DatabaseConnection,
}

impl Isolation {
    pub async fn open() -> Self {
        let uri = std::env::var("TEST_DATABASE_URL").expect("必须提供 K1 专库");
        let url = Url::parse(&uri).expect("K1 专库连接格式无效");
        let expected =
            allowed_database(&url).expect("测试库必须是 K1 专库或指定无查询参数的回环库");
        let mut options = ConnectOptions::new(uri.clone());
        options.sqlx_logging(false).max_connections(8);
        let admin = Database::connect(options.clone())
            .await
            .unwrap_or_else(|_| panic!("K1 专库连接失败"));
        let actual: String = admin
            .query_one_raw(sea_orm::Statement::from_string(
                sea_orm::DbBackend::Postgres,
                "SELECT current_database() AS name",
            ))
            .await
            .unwrap()
            .unwrap()
            .try_get("", "name")
            .unwrap();
        assert_eq!(actual, expected);
        let schema = format!("customer_k1_{}", Uuid::new_v4().simple());
        admin
            .execute_unprepared(&format!("CREATE SCHEMA {schema}"))
            .await
            .unwrap();
        let db = Database::connect(options.set_schema_search_path(schema.clone()).clone())
            .await
            .unwrap_or_else(|_| panic!("K1 隔离 schema 连接失败"));
        let current: String = db
            .query_one_raw(sea_orm::Statement::from_string(
                sea_orm::DbBackend::Postgres,
                "SELECT current_schema() AS name",
            ))
            .await
            .unwrap()
            .unwrap()
            .try_get("", "name")
            .unwrap();
        assert_eq!(current, schema);
        Migrator::up(&db, None).await.unwrap();
        ensure_bindings(
            &db,
            &[1, 2].map(|id| {
                Binding::new(
                    app(id),
                    format!("customer-k1-{id}"),
                    format!("wxSynthK1{id}"),
                )
                .unwrap()
            }),
        )
        .await
        .unwrap();
        Self {
            uri,
            admin,
            schema,
            db,
        }
    }

    pub fn uri(&self) -> &str {
        &self.uri
    }

    pub async fn close(self) {
        self.db.close().await.unwrap();
        self.admin
            .execute_unprepared(&format!("DROP SCHEMA {} CASCADE", self.schema))
            .await
            .unwrap();
        self.admin.close().await.unwrap();
    }
}
