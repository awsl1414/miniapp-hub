pub(crate) const MAX_TITLE_BYTES: usize = 128;
pub(crate) const MAX_BODY_BYTES: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Event {
    SessionPurgeUnconfirmed,
    ConfigSmoke,
}

impl Event {
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::SessionPurgeUnconfirmed => "session_purge_unconfirmed",
            Self::ConfigSmoke => "config_smoke",
        }
    }

    pub(crate) const fn target_alias(self) -> &'static str {
        match self {
            Self::SessionPurgeUnconfirmed => "ops-maintenance",
            Self::ConfigSmoke => "smoke-sink",
        }
    }
}

pub(crate) struct EnvironmentLabel<'a>(&'a str);

impl<'a> EnvironmentLabel<'a> {
    pub(crate) fn new(label: &'a str) -> Option<Self> {
        let mut bytes = label.bytes();
        (label.len() <= 32
            && matches!(bytes.next(), Some(b'a'..=b'z'))
            && bytes.all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_')))
        .then_some(Self(label))
    }

    pub(super) fn as_str(&self) -> &str {
        self.0
    }
}

pub(crate) struct Message {
    title: String,
    body: String,
}

impl Message {
    pub(crate) fn render(event: Event, environment: &EnvironmentLabel<'_>) -> Option<Self> {
        let (title, note) = match event {
            Event::SessionPurgeUnconfirmed => (
                "会话清理未确认",
                "本次会话清理未能确认结果。请检查维护任务的退出状态，不要据此判断清理是否已提交。",
            ),
            Event::ConfigSmoke => ("通知配置试投递", "这是固定的通知试投递，不代表业务故障。"),
        };
        Self::bounded(
            format!("[{}][platform] {title}", environment.0),
            format!("事件：{}\n{note}", event.code()),
        )
    }

    fn bounded(title: String, body: String) -> Option<Self> {
        (!title.is_empty()
            && title.len() <= MAX_TITLE_BYTES
            && !title.chars().any(char::is_control)
            && !body.is_empty()
            && body.len() <= MAX_BODY_BYTES
            && !body.chars().any(|c| c != '\n' && c.is_control()))
        .then_some(Self { title, body })
    }

    pub(crate) fn title(&self) -> &str {
        &self.title
    }

    pub(crate) fn body(&self) -> &str {
        &self.body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_fixed_events_with_different_routes() {
        let label = EnvironmentLabel::new("isolated-r0").unwrap();
        let alert = Message::render(Event::SessionPurgeUnconfirmed, &label).unwrap();
        let smoke = Message::render(Event::ConfigSmoke, &label).unwrap();
        assert_eq!(alert.title(), "[isolated-r0][platform] 会话清理未确认");
        assert_eq!(smoke.title(), "[isolated-r0][platform] 通知配置试投递");
        assert!(alert.body().contains("不要据此判断清理是否已提交"));
        assert!(
            alert
                .body()
                .starts_with("事件：session_purge_unconfirmed\n")
        );
        assert!(smoke.body().starts_with("事件：config_smoke\n"));
        assert_eq!(
            Event::SessionPurgeUnconfirmed.target_alias(),
            "ops-maintenance"
        );
        assert_eq!(Event::ConfigSmoke.target_alias(), "smoke-sink");
    }

    #[test]
    fn bounds_utf8_in_bytes_without_truncation() {
        let title = format!("{}ab", "会".repeat(42));
        let body = format!("{}x", "话".repeat(341));
        assert_eq!(title.len(), MAX_TITLE_BYTES);
        assert_eq!(body.len(), MAX_BODY_BYTES);
        assert!(Message::bounded(title.clone(), body.clone()).is_some());
        assert!(Message::bounded(format!("{title}a"), body.clone()).is_none());
        assert!(Message::bounded(title.clone(), format!("{body}a")).is_none());
        assert!(Message::bounded("标题\r\n伪造".into(), body).is_none());
        assert!(Message::bounded(title, "x\0y".into()).is_none());
    }

    #[test]
    fn validates_trusted_environment_label_before_rendering() {
        assert!(EnvironmentLabel::new(&"a".repeat(32)).is_some());
        for label in [
            "",
            "<a>",
            "a\nline",
            "a x",
            "生产",
            "1a",
            "A",
            &"a".repeat(33),
        ] {
            assert!(EnvironmentLabel::new(label).is_none());
        }
    }
}
