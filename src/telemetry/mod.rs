//! 小程序业务事件记录。

use crate::platform::applications::Application;

/// 事件名使用稳定的代码常量，便于部署后按小程序和事件聚合。
pub fn record_event(application: Application, event: &'static str) {
    tracing::info!(app = application.slug(), event, "miniapp_event");
}
