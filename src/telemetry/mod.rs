//! 小程序业务事件记录与日志域。

mod log;
mod tracing;

/// 供其他测试模块复用：按给定过滤层捕获日志文本。
#[cfg(test)]
pub(crate) use self::log::capture;
pub(crate) use self::tracing::{SPAN_TARGET, init, shutdown};
pub use self::{log::LogDomain, tracing::build_subscriber};

use crate::platform::applications::Application;

/// 依赖调用失败时能落进日志的具体依据。
///
/// 只有 `outcome` 一个分类不足以诊断：上游把「配置错」「限流」「上游故障」都回成
/// 同一个失败分类，最终只剩 503 可看。实现方只暴露稳定短字段，响应体、用户内容
/// 和凭据一律不进来。
pub(crate) trait DependencyFailure {
    /// 上游错误码，例如微信 `errcode`。
    fn errcode(&self) -> Option<i64> {
        None
    }

    /// 上游 HTTP 状态码；只有收到明确响应时才有值。
    fn http_status(&self) -> Option<u16> {
        None
    }
}

/// 数据库错误没有上游错误码，但仍要作为依赖失败记录操作名与分类。
impl DependencyFailure for sea_orm::DbErr {}

/// 模型层错误只携带分类，没有额外的上游字段。
impl DependencyFailure for loco_rs::model::ModelError {}

/// 统一 `outcome` 分类的推断入口。
///
/// 直接在宏里调用闭包时，闭包参数类型会先被判成按值持有，再与 `&result` 冲突；
/// 这里用函数签名把参数类型钉成引用。
pub(crate) fn classify<T, E>(
    result: &Result<T, E>,
    classify: impl FnOnce(&Result<T, E>) -> &'static str,
) -> &'static str {
    classify(result)
}

/// 记录一次外部或底层依赖调用，并在失败时落成事件。
///
/// 必须写成宏而不是函数：tracing 的 `target` 要参与 callsite 静态常量的构造，
/// 运行期传入的域无法成为过滤维度。因此域由调用点以常量给出。
///
/// 失败事件除了 `outcome` 分类，还带 `DependencyFailure` 提供的错误码和状态码：
/// 「上游不可用」这一分类会吞掉微信的 errcode，缺少它就只能看到 503。
#[macro_export]
macro_rules! observe_dependency {
    ($domain:expr, $operation:expr, $call:expr, $classify:expr $(,)?) => {
        async {
            let span = ::tracing::info_span!(
                target: $crate::telemetry::SPAN_TARGET, "dependency_call",
                otel.name = $operation, otel.kind = "client",
                otel.status_code = ::tracing::field::Empty,
                outcome = ::tracing::field::Empty,
            );
            let result = ::tracing::Instrument::instrument($call, span.clone()).await;
            let outcome = $crate::telemetry::classify(&result, $classify);
            ::tracing::Span::record(&span, "outcome", outcome);
            if let Err(error) = &result {
                ::tracing::Span::record(&span, "otel.status_code", "ERROR");
                // span 字段在紧凑格式里不输出，导入的链路也不保证可查。
                $crate::log_warn!(
                    $domain,
                    // 用 Display 而不是 Debug 记录操作名与分类：日志里要能直接
                    // grep 到 `operation=wechat.msg_sec_check.profile`，不要引号。
                    operation = %$operation,
                    outcome = %outcome,
                    errcode = $crate::telemetry::DependencyFailure::errcode(error),
                    http_status = $crate::telemetry::DependencyFailure::http_status(error),
                    "dependency_call_failed"
                );
            }
            result
        }
    };
}

/// 事件名使用稳定的代码常量，便于部署后按小程序和事件聚合。
pub fn record_event(application: Application, event: &'static str) {
    crate::log_info!(
        LogDomain::MINIAPP,
        app = application.slug(),
        event,
        "miniapp_event"
    );
}

#[cfg(test)]
mod tests {
    use std::{
        io,
        sync::{Arc, Mutex},
    };

    use ::tracing::instrument::WithSubscriber;
    use tracing_subscriber::{EnvFilter, Layer, layer::SubscriberExt};

    use super::*;

    /// 只携带上游错误码的失败样本。
    struct UpstreamError;

    impl DependencyFailure for UpstreamError {
        fn errcode(&self) -> Option<i64> {
            Some(45009)
        }

        fn http_status(&self) -> Option<u16> {
            Some(200)
        }
    }

    /// 收集日志的写入端。
    #[derive(Clone, Default)]
    struct Sink(Arc<Mutex<String>>);

    impl io::Write for Sink {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0
                .lock()
                .unwrap()
                .push_str(&String::from_utf8_lossy(bytes));
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn dependency_failure_becomes_an_event_with_upstream_codes() {
        // 这条事件是「微信审核为什么失败」的唯一抓手：之前只写 span 字段，
        // 紧凑格式不输出 span 字段，导入的链路也不保证可查。
        let logs = Sink::default();
        let writer = logs.clone();
        let subscriber = tracing_subscriber::registry().with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(move || writer.clone())
                .with_filter(
                    EnvFilter::try_new("miniapp_hub::log::integration::wechat=trace").unwrap(),
                ),
        );

        let result: Result<(), UpstreamError> = observe_dependency!(
            LogDomain::INTEGRATION_WECHAT,
            "wechat.msg_sec_check.post_or_topic",
            async { Err(UpstreamError) },
            |result| if result.is_ok() {
                "ok"
            } else {
                "upstream_unavailable"
            },
        )
        .with_subscriber(subscriber)
        .await;

        assert!(result.is_err());
        let logs = logs.0.lock().unwrap().clone();
        for expected in [
            "dependency_call_failed",
            "operation=wechat.msg_sec_check.post_or_topic",
            "outcome=upstream_unavailable",
            "errcode=45009",
            "http_status=200",
            "domain=integration::wechat",
        ] {
            assert!(logs.contains(expected), "缺少 {expected}：{logs}");
        }
    }
}
