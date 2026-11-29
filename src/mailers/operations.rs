use std::{num::NonZeroU16, time::Duration};

use loco_rs::{
    Error,
    config::{MailerAuth, MailerTls, SmtpMailer},
    mailer::{Email, EmailSender},
};
use serde::Deserialize;
use tracing::instrument::WithSubscriber;

use crate::{
    integrations::wechat::SecretReader,
    platform::{
        notifications::{dispatch::Delivery, templates::Message},
        settings::SecretRef,
    },
};

const SMTP_BUDGET: Duration = Duration::from_secs(5);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SmtpSettings {
    host_env: SecretRef,
    port: NonZeroU16,
    tls: SmtpTls,
    user_env: SecretRef,
    password_env: SecretRef,
    from_env: SecretRef,
    to_env: SecretRef,
}

impl SmtpSettings {
    pub(crate) fn same_recipient_ref(&self, other: &Self) -> bool {
        self.to_env == other.to_env
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum SmtpTls {
    Implicit,
    Starttls,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SetupError {
    MissingValue,
    InvalidValue,
    Transport,
}

pub(crate) struct Operations {
    sender: EmailSender,
    from: String,
    to: String,
}

impl Operations {
    pub(crate) fn prepare(
        settings: &SmtpSettings,
        reader: &dyn SecretReader,
    ) -> Result<Self, SetupError> {
        let read =
            |reference: &SecretRef| reference.read_value(reader).ok_or(SetupError::MissingValue);
        let host = read(&settings.host_env)?;
        let from = read(&settings.from_env)?;
        let to = read(&settings.to_env)?;
        if !dns_name(&host) || !bare_mailbox(&from) || !bare_mailbox(&to) {
            return Err(SetupError::InvalidValue);
        }

        let user = read(&settings.user_env)?;
        let password = read(&settings.password_env)?;
        if !valid_credential(&user) || !valid_credential(&password) {
            return Err(SetupError::InvalidValue);
        }
        let config = SmtpMailer {
            enable: true,
            host,
            port: settings.port.get(),
            secure: true,
            tls: Some(match settings.tls {
                SmtpTls::Implicit => MailerTls::Implicit,
                SmtpTls::Starttls => MailerTls::Starttls,
            }),
            auth: Some(MailerAuth { user, password }),
            hello_name: None,
        };
        Ok(Self {
            sender: smtp_sender(&config)?,
            from,
            to,
        })
    }

    pub(crate) async fn send(&self, message: &Message) -> Delivery {
        self.send_with_budget(message, SMTP_BUDGET).await
    }

    async fn send_with_budget(&self, message: &Message, budget: Duration) -> Delivery {
        let email = self.email(message);
        // Loco 会记录构造错误；逐次 poll 隔离日志，不在 await 期间持有线程 guard。
        let attempt = self
            .sender
            .mail(&email)
            .with_subscriber(tracing::subscriber::NoSubscriber::default());
        match tokio::time::timeout(budget, attempt).await {
            Ok(Ok(())) => Delivery::Accepted,
            Ok(Err(Error::Smtp(error))) if error.is_permanent() => Delivery::PermanentFailure,
            Ok(Err(Error::Smtp(error))) if error.is_transient() => Delivery::TemporaryRejected,
            Ok(Err(Error::ParseAddress(_) | Error::EmailSender(_))) => Delivery::NotSent,
            Ok(Err(_)) | Err(_) => Delivery::Unknown,
        }
    }

    fn email(&self, message: &Message) -> Email {
        Email {
            from: Some(self.from.clone()),
            to: self.to.clone(),
            subject: message.title().to_owned(),
            text: message.body().to_owned(),
            html: plain_html(message.body()),
            ..Email::default()
        }
    }
}

fn smtp_sender(config: &SmtpMailer) -> Result<EmailSender, SetupError> {
    tracing::subscriber::with_default(tracing::subscriber::NoSubscriber::default(), || {
        EmailSender::smtp(config)
    })
    .map_err(|_| SetupError::Transport)
}

fn valid_credential(value: &str) -> bool {
    value.len() <= 1024 && !value.chars().any(char::is_control)
}

fn dns_name(name: &str) -> bool {
    name.len() <= 253
        && name.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn bare_mailbox(address: &str) -> bool {
    address.len() <= 254
        && address.split_once('@').is_some_and(|(local, domain)| {
            local.len() <= 64
                && local.split('.').all(|part| {
                    !part.is_empty()
                        && part
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
                })
                && domain.contains('.')
                && dns_name(domain)
        })
}

fn plain_html(text: &str) -> String {
    let mut html = String::from("<html><body><pre>");
    for c in text.chars() {
        match c {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            _ => html.push(c),
        }
    }
    html.push_str("</pre></body></html>");
    html
}

#[cfg(test)]
#[path = "operations/tests.rs"]
mod tests;
