//! 小程序业务事件记录。

mod tracing;

pub use self::tracing::build_subscriber;
pub(crate) use self::tracing::{SPAN_TARGET, init, shutdown};

use std::future::Future;

use ::tracing::{Instrument, field};

use crate::platform::applications::Application;

pub(crate) async fn observe_dependency<T, E>(
    operation: &'static str,
    call: impl Future<Output = Result<T, E>>,
    classify: impl FnOnce(&Result<T, E>) -> &'static str,
) -> Result<T, E> {
    let span = ::tracing::info_span!(
        target: SPAN_TARGET, "dependency_call",
        otel.name = operation, otel.kind = "client", otel.status_code = field::Empty,
        outcome = field::Empty,
    );
    let result = call.instrument(span.clone()).await;
    span.record("outcome", classify(&result));
    if result.is_err() {
        span.record("otel.status_code", "ERROR");
    }
    result
}

/// 事件名使用稳定的代码常量，便于部署后按小程序和事件聚合。
pub fn record_event(application: Application, event: &'static str) {
    ::tracing::info!(app = application.slug(), event, "miniapp_event");
}
