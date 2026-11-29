use std::fmt::Write as _;

use aws_lc_rs::{
    cipher::{AES_256, EncryptingKey, EncryptionContext, UnboundCipherKey},
    digest::{SHA1_FOR_LEGACY_USE_ONLY, digest},
    iv::FixedLength,
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use miniapp_hub::{
    integrations::wechat::{
        callback::{CallbackVerifier, VerifiedCallback},
        customer_service_events::{CustomerServiceEvent, CustomerText, parse},
    },
    platform::applications::{AppId, Binding, ensure_bindings},
};
use sea_orm::{DatabaseConnection, prelude::Uuid};
use serde_json::json;

pub const NOW: u64 = 1_750_000_000;
pub const WEEK: u64 = 7 * 86400;
pub const SENDER: &str = "synthetic-k1-sender";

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

pub struct Isolation {
    pub db: DatabaseConnection,
}

impl Isolation {
    pub async fn open(scope: &crate::common::db::Scope) -> Self {
        let db = scope.db().clone();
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
        Self { db }
    }
}
