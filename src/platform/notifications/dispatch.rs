use std::{future::Future, time::Duration};

use tokio::time::{Instant, timeout_at};

const DISPATCH_BUDGET: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RetryHint {
    Within15Minutes,
    Beyond15Minutes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Delivery {
    Accepted,
    PermanentFailure,
    TemporaryRejected,
    RateLimited(Option<RetryHint>),
    NotSent,
    Skipped,
    Unknown,
}

impl Delivery {
    pub(super) fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::Accepted => ("accepted", "none"),
            Self::PermanentFailure => ("permanent_failure", "none"),
            Self::TemporaryRejected => ("temporary_rejected", "none"),
            Self::RateLimited(hint) => (
                "rate_limited",
                match hint {
                    None => "none",
                    Some(RetryHint::Within15Minutes) => "within_15m",
                    Some(RetryHint::Beyond15Minutes) => "beyond_15m",
                },
            ),
            Self::NotSent => ("not_sent", "none"),
            Self::Skipped => ("skipped", "none"),
            Self::Unknown => ("unknown", "none"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ChannelResults {
    pub smtp: Delivery,
    pub telegram: Delivery,
    pub bark: Delivery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DispatchResult {
    Completed(ChannelResults),
    Suppressed,
}

#[derive(Default)]
pub(crate) struct DispatchRun {
    claimed: bool,
}

impl DispatchRun {
    pub(crate) async fn dispatch<S, T, B>(
        &mut self,
        smtp: S,
        telegram: T,
        bark: B,
    ) -> DispatchResult
    where
        S: Future<Output = Delivery>,
        T: Future<Output = Delivery>,
        B: Future<Output = Delivery>,
    {
        self.dispatch_with_budget(DISPATCH_BUDGET, smtp, telegram, bark)
            .await
    }

    async fn dispatch_with_budget<S, T, B>(
        &mut self,
        budget: Duration,
        smtp: S,
        telegram: T,
        bark: B,
    ) -> DispatchResult
    where
        S: Future<Output = Delivery>,
        T: Future<Output = Delivery>,
        B: Future<Output = Delivery>,
    {
        // 传输取消时可能已被上游接受，不能释放本次认领后再投递。
        if std::mem::replace(&mut self.claimed, true) {
            return DispatchResult::Suppressed;
        }
        let deadline = Instant::now() + budget;
        let (smtp, telegram, bark) = tokio::join!(
            within(deadline, smtp),
            within(deadline, telegram),
            within(deadline, bark),
        );
        DispatchResult::Completed(ChannelResults {
            smtp,
            telegram,
            bark,
        })
    }
}

async fn within(deadline: Instant, attempt: impl Future<Output = Delivery>) -> Delivery {
    if Instant::now() >= deadline {
        return Delivery::NotSent;
    }
    timeout_at(deadline, attempt)
        .await
        .unwrap_or(Delivery::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::Cell,
        future::{pending, ready},
    };
    use tokio::time::timeout;

    #[tokio::test]
    async fn rejection_does_not_cancel_the_other_two_and_run_is_only_claimed_once() {
        let mut run = DispatchRun::default();
        let calls: [Cell<usize>; 3] = Default::default();
        let attempt = |i: usize, status| {
            let calls = &calls;
            async move {
                calls[i].set(calls[i].get() + 1);
                tokio::task::yield_now().await;
                status
            }
        };
        assert_eq!(
            run.dispatch(
                attempt(0, Delivery::PermanentFailure),
                attempt(1, Delivery::Accepted),
                attempt(2, Delivery::Accepted),
            )
            .await,
            DispatchResult::Completed(ChannelResults {
                smtp: Delivery::PermanentFailure,
                telegram: Delivery::Accepted,
                bark: Delivery::Accepted,
            }),
        );
        assert_eq!(
            run.dispatch(
                attempt(0, Delivery::Skipped),
                attempt(1, Delivery::Skipped),
                attempt(2, Delivery::Skipped),
            )
            .await,
            DispatchResult::Suppressed,
        );
        assert_eq!(calls.map(Cell::into_inner), [1, 1, 1]);
    }

    #[tokio::test]
    async fn same_deadline_bounds_all_branches_without_losing_other_results() {
        let mut run = DispatchRun::default();
        let started = Cell::new(false);
        let result = timeout(
            Duration::from_secs(1),
            run.dispatch_with_budget(
                Duration::from_millis(50),
                async {
                    started.set(true);
                    pending().await
                },
                ready(Delivery::RateLimited(Some(RetryHint::Within15Minutes))),
                ready(Delivery::RateLimited(Some(RetryHint::Beyond15Minutes))),
            ),
        )
        .await
        .unwrap();
        assert!(started.get());
        assert_eq!(
            result,
            DispatchResult::Completed(ChannelResults {
                smtp: Delivery::Unknown,
                telegram: Delivery::RateLimited(Some(RetryHint::Within15Minutes)),
                bark: Delivery::RateLimited(Some(RetryHint::Beyond15Minutes)),
            })
        );
    }

    #[tokio::test]
    async fn expired_budget_does_not_poll_channels() {
        let mut run = DispatchRun::default();
        let unpolled = || async { panic!("不应开始投递") };
        assert_eq!(
            run.dispatch_with_budget(Duration::ZERO, unpolled(), unpolled(), unpolled())
                .await,
            DispatchResult::Completed(ChannelResults {
                smtp: Delivery::NotSent,
                telegram: Delivery::NotSent,
                bark: Delivery::NotSent
            })
        );
    }

    #[tokio::test]
    async fn cancellation_does_not_allow_a_second_dispatch() {
        let mut run = DispatchRun::default();
        assert!(
            timeout(
                Duration::from_millis(20),
                run.dispatch(pending(), pending(), pending())
            )
            .await
            .is_err()
        );
        assert_eq!(
            run.dispatch(
                ready(Delivery::Skipped),
                ready(Delivery::Skipped),
                ready(Delivery::Skipped)
            )
            .await,
            DispatchResult::Suppressed
        );
    }
}
