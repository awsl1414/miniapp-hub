#[derive(Clone, Copy, Debug)]
pub enum Application {
    PrecisionSpeed,
}

impl Application {
    /// 标识用于日志归因。改名会拆分同一小程序的历史事件。
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::PrecisionSpeed => "precision-speed",
        }
    }
}
