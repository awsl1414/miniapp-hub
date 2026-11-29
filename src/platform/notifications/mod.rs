pub(crate) mod dispatch;
pub(crate) mod settings;
pub(crate) mod templates;

use std::time::Duration;

use loco_rs::{Error, Result, app::AppContext};

use crate::{
    integrations::{
        notifications::{Bark, DeliveryOutcome, NotificationText, Telegram},
        wechat::{EnvSecretReader, SecretReader},
    },
    mailers::operations::Operations,
};

use self::{
    dispatch::{Delivery, DispatchResult, DispatchRun, RetryHint},
    settings::{BarkSettings, NotificationSettings, Route, TelegramSettings},
    templates::{Event, Message},
};
use super::settings::PlatformSettings;

const EVENTS: [Event; 2] = [Event::SessionPurgeUnconfirmed, Event::ConfigSmoke];

pub(crate) async fn session_purge_unconfirmed(ctx: &AppContext) {
    match PlatformSettings::parse(&ctx.config) {
        Ok(platform) => {
            let _ = send(
                &platform.notifications,
                Event::SessionPurgeUnconfirmed,
                &EnvSecretReader,
            )
            .await;
        }
        Err(_) => tracing::warn!(
            event = Event::SessionPurgeUnconfirmed.code(),
            "通知配置不可用"
        ),
    }
}

pub(crate) fn check(ctx: &AppContext) -> Result<()> {
    let settings = PlatformSettings::parse(&ctx.config)?.notifications;
    check_settings(&settings, &EnvSecretReader)
}

fn check_settings(settings: &NotificationSettings, reader: &dyn SecretReader) -> Result<()> {
    let mut selected = false;
    let mut valid = true;
    for event in EVENTS {
        let Some(route) = settings.route(event) else {
            continue;
        };
        selected = true;
        for (channel, ready) in [
            (
                "smtp",
                route
                    .smtp()
                    .map(|config| Operations::prepare(config, reader).is_ok()),
            ),
            (
                "telegram",
                route
                    .telegram()
                    .map(|config| telegram(config, reader).is_some()),
            ),
            (
                "bark",
                route.bark().map(|config| bark(config, reader).is_some()),
            ),
        ] {
            let status = match ready {
                None => "disabled",
                Some(true) => "ready",
                Some(false) => {
                    valid = false;
                    "invalid"
                }
            };
            println!("{} {channel} {status}", event.target_alias());
        }
    }
    if !selected {
        println!("disabled");
    }
    if valid {
        Ok(())
    } else {
        Err(Error::string("通知配置检查失败"))
    }
}

pub(crate) async fn smoke(ctx: &AppContext) -> Result<()> {
    let settings = PlatformSettings::parse(&ctx.config)?.notifications;
    send(&settings, Event::ConfigSmoke, &EnvSecretReader).await
}

async fn send(
    settings: &NotificationSettings,
    event: Event,
    reader: &dyn SecretReader,
) -> Result<()> {
    let Some(route) = settings.route(event) else {
        return Ok(());
    };
    let label = settings
        .label()
        .ok_or_else(|| Error::string("通知部署环境标签无效"))?;
    let message = Message::render(event, &label).ok_or_else(|| Error::string("通知模板无效"))?;
    let mut run = DispatchRun::default();
    match dispatch(&mut run, route, &message, reader).await {
        DispatchResult::Completed(results) => {
            let mut all_accepted = true;
            for (channel, delivery) in [
                ("smtp", results.smtp),
                ("telegram", results.telegram),
                ("bark", results.bark),
            ] {
                let (status, hint) = delivery.labels();
                if event == Event::ConfigSmoke {
                    println!("{channel} {status} {hint}");
                }
                tracing::info!(
                    event = event.code(),
                    environment = label.as_str(),
                    scope = "platform",
                    channel,
                    status,
                    retry_hint = hint,
                    "通知投递结果"
                );
                all_accepted &= matches!(delivery, Delivery::Accepted | Delivery::Skipped);
            }
            if all_accepted {
                Ok(())
            } else {
                Err(Error::string("部分通知未获上游接受"))
            }
        }
        DispatchResult::Suppressed => Err(Error::string("通知重复派发已抑制")),
    }
}

async fn dispatch(
    run: &mut DispatchRun,
    route: &Route,
    message: &Message,
    reader: &dyn SecretReader,
) -> DispatchResult {
    let text = NotificationText {
        title: message.title(),
        body: message.body(),
    };
    run.dispatch(
        async {
            match route
                .smtp()
                .map(|config| Operations::prepare(config, reader))
            {
                None => Delivery::Skipped,
                Some(Ok(sender)) => sender.send(message).await,
                Some(Err(_)) => Delivery::NotSent,
            }
        },
        async {
            match route.telegram().map(|config| telegram(config, reader)) {
                None => Delivery::Skipped,
                Some(Some(sender)) => map_http(sender.send(&text).await),
                Some(None) => Delivery::NotSent,
            }
        },
        async {
            match route.bark().map(|config| bark(config, reader)) {
                None => Delivery::Skipped,
                Some(Some(sender)) => map_http(sender.send(&text).await),
                Some(None) => Delivery::NotSent,
            }
        },
    )
    .await
}

fn telegram(config: &TelegramSettings, reader: &dyn SecretReader) -> Option<Telegram> {
    let token = config.bot_token_env.read_value(reader)?;
    let chat = config.chat_id_env.read_value(reader)?;
    let digits = chat.strip_prefix('-').unwrap_or(&chat);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Telegram::new(&token, chat.parse().ok()?).ok()
}

fn bark(config: &BarkSettings, reader: &dyn SecretReader) -> Option<Bark> {
    let origin = config.origin_env.read_value(reader)?;
    let key = config.device_key_env.read_value(reader)?;
    Bark::new(&origin, &key).ok()
}

fn map_http(outcome: DeliveryOutcome) -> Delivery {
    match outcome {
        DeliveryOutcome::Accepted => Delivery::Accepted,
        DeliveryOutcome::Rejected => Delivery::PermanentFailure,
        DeliveryOutcome::NotSent => Delivery::NotSent,
        DeliveryOutcome::Unknown(_) => Delivery::Unknown,
        DeliveryOutcome::RateLimited { retry_after } => {
            Delivery::RateLimited(retry_after.map(|wait| {
                if wait <= Duration::from_secs(900) {
                    RetryHint::Within15Minutes
                } else {
                    RetryHint::Beyond15Minutes
                }
            }))
        }
    }
}

#[cfg(test)]
mod tests;
