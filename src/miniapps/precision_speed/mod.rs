//! Precision Speed 的测速、历史和排行能力。

pub(crate) mod candidates;
pub mod catalog;
pub mod community;
pub(crate) mod ingress;
pub mod ip_region;
pub(crate) mod public_egress;
pub(crate) mod results;
pub(crate) mod startup;

/// 进程内的应用级配额窗。匿名入口既无凭据也无需付费，只有按应用计数才能挡住放大。
mod quota {
    use std::{num::NonZeroU32, time::Duration};

    use tokio::time::Instant;

    const WINDOW: Duration = Duration::from_secs(60);

    #[derive(Default)]
    pub(super) struct QuotaWindow(Option<(Instant, u32)>);

    impl QuotaWindow {
        /// 取用一次配额；超限返回距窗口重置的整秒数（向上取整，至少 1）。
        pub(super) fn take(&mut self, now: Instant, limit: NonZeroU32) -> Result<(), u64> {
            let (started, count) = self.0.get_or_insert((now, 0));
            let elapsed = now.saturating_duration_since(*started);
            if elapsed >= WINDOW {
                *started = now;
                *count = 0;
            }
            if *count == limit.get() {
                let remaining = WINDOW - elapsed;
                return Err(remaining.as_secs() + u64::from(remaining.subsec_nanos() != 0));
            }
            *count += 1;
            Ok(())
        }
    }
}
