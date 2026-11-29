use std::sync::Mutex;

use serde_json::{Value, json};

use super::*;
use crate::integrations::wechat::SecretReadError;

#[derive(Default)]
struct Readers(Mutex<Vec<String>>);

impl SecretReader for Readers {
    fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
        self.0.lock().unwrap().push(name.to_owned());
        Err(SecretReadError)
    }
}

fn valid_settings(raw: Value) -> NotificationSettings {
    let settings: NotificationSettings = serde_json::from_value(raw).unwrap();
    settings.validate().unwrap();
    settings
}

#[tokio::test]
async fn disabled_and_unselected_routes_do_not_read_secrets() {
    let reader = Readers::default();
    for raw in [
        json!({}),
        json!({"enabled":false,"smoke_enabled":true, "routes":{"smoke-sink":{"bark":{"origin_env":"SMOKE_ORIGIN","device_key_env":"SMOKE_KEY"}}}}),
    ] {
        let settings = valid_settings(raw);
        check_settings(&settings, &reader).unwrap();
        for event in EVENTS {
            send(&settings, event, &reader).await.unwrap();
        }
    }
    let settings = valid_settings(
        json!({"enabled":true,"environment_label":"test","routes":{"smoke-sink":{"bark":{"origin_env":"SMOKE_ORIGIN","device_key_env":"SMOKE_KEY"}}}}),
    );
    check_settings(&settings, &reader).unwrap();
    for event in EVENTS {
        send(&settings, event, &reader).await.unwrap();
    }
    assert!(reader.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn selected_channel_reads_only_own_references_and_missing_secret_is_not_sent() {
    let settings = valid_settings(
        json!({"enabled":true,"environment_label":"test","smoke_enabled":true,"routes":{
            "smoke-sink":{"bark":{"origin_env":"SMOKE_ORIGIN","device_key_env":"SMOKE_KEY"}},
            "ops-maintenance":{"telegram":{"chat_id_env":"OPS_CHAT","bot_token_env":"OPS_TOKEN"}}
        }}),
    );
    let reader = Readers::default();
    let route = settings.route(Event::ConfigSmoke).unwrap();
    let message = Message::render(Event::ConfigSmoke, &settings.label().unwrap()).unwrap();
    let observed = dispatch(&mut DispatchRun::default(), route, &message, &reader).await;
    let DispatchResult::Completed(results) = observed else {
        panic!()
    };
    assert_eq!(results.bark, Delivery::NotSent);
    assert_eq!(results.telegram, Delivery::Skipped);
    assert_eq!(results.smtp, Delivery::Skipped);
    assert_eq!(*reader.0.lock().unwrap(), ["SMOKE_ORIGIN"]);
    assert!(check_settings(&settings, &reader).is_err());
    assert_eq!(
        *reader.0.lock().unwrap(),
        ["SMOKE_ORIGIN", "OPS_TOKEN", "SMOKE_ORIGIN"]
    );
}

#[test]
fn each_channel_can_be_the_only_enabled_channel() {
    struct Only(Vec<(&'static str, &'static str)>);
    impl SecretReader for Only {
        fn read(&self, name: &str) -> std::result::Result<String, SecretReadError> {
            self.0
                .iter()
                .find_map(|&(key, value)| (key == name).then(|| value.to_owned()))
                .ok_or(SecretReadError)
        }
    }
    for (route, values) in [
        (
            json!({"smtp":{"host_env":"SMTP_HOST","port":465,"tls":"implicit","from_env":"SMTP_FROM","to_env":"SMTP_TO","user_env":"SMTP_USER","password_env":"SMTP_PASS"}}),
            vec![
                ("SMTP_HOST", "relay.example.invalid"),
                ("SMTP_FROM", "from@example.invalid"),
                ("SMTP_TO", "to@example.invalid"),
                ("SMTP_USER", "synthetic_user"),
                ("SMTP_PASS", "synthetic_pass"),
            ],
        ),
        (
            json!({"telegram":{"bot_token_env":"BOT","chat_id_env":"CHAT"}}),
            vec![("BOT", "123:synthetic_bot"), ("CHAT", "-100123")],
        ),
        (
            json!({"bark":{"origin_env":"ORIGIN","device_key_env":"DEVICE"}}),
            vec![
                ("ORIGIN", "https://bark.example.invalid"),
                ("DEVICE", "synthetic_device"),
            ],
        ),
    ] {
        let settings = valid_settings(
            json!({"enabled":true,"environment_label":"test","routes":{"ops-maintenance":route}}),
        );
        check_settings(&settings, &Only(values)).unwrap();
    }
}

#[test]
fn malformed_or_duplicate_routes_are_refused() {
    let mut raw = json!({"enabled":true,"environment_label":"test","smoke_enabled":true,"routes":{
        "smoke-sink":{"telegram":{"chat_id_env":"OPS_CHAT","bot_token_env":"SMOKE_TOKEN"}},
        "ops-maintenance":{"telegram":{"chat_id_env":"OPS_CHAT","bot_token_env":"OPS_TOKEN"}}
    }});
    assert!(
        serde_json::from_value::<NotificationSettings>(raw.clone())
            .unwrap()
            .validate()
            .is_err()
    );
    raw["routes"]["smoke-sink"]["telegram"] = Value::Null;
    assert!(serde_json::from_value::<NotificationSettings>(raw).is_err());
    for raw in [
        r#"{"routes":{"ops-maintenance":{},"ops-maintenance":{}}}"#,
        r#"{"routes":{"another-app":{}}}"#,
        r#"{"routes":{"ops-maintenance":{"smtp":[]}}}"#,
    ] {
        assert!(serde_json::from_str::<NotificationSettings>(raw).is_err());
    }
}
