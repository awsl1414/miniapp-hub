use std::time::Duration;

use loco_rs::{Result, app::AppContext, config::Config, logger};
use opentelemetry::trace::TracerProvider;
use opentelemetry_otlp::{Protocol, RetryPolicy, SpanExporter, WithExportConfig, WithHttpConfig};
use opentelemetry_sdk::{
    Resource,
    trace::{BatchConfigBuilder, BatchSpanProcessor, Sampler, SdkTracerProvider},
};
use serde::Deserialize;
use tracing::{Dispatch, Metadata};
use tracing_subscriber::{
    Layer, filter::filter_fn, fmt::MakeWriter, layer::SubscriberExt, util::SubscriberInitExt,
};

use crate::app::App;

pub(crate) const SPAN_TARGET: &str = "miniapp_hub::telemetry::request";
const EXPORT_TIMEOUT: Duration = Duration::from_secs(2);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct TelemetrySettings {
    otlp_traces_endpoint: String,
}

#[derive(Default, Deserialize)]
struct Settings {
    #[serde(default)]
    telemetry: TelemetrySettings,
}

/// 允许以局部订阅器和独立日志输出验收同一套追踪配置。
///
/// # Errors
/// 观测配置格式无效时返回错误，不输出配置原文。
pub fn build_subscriber<W>(config: &Config, writer: W) -> Result<(Dispatch, SdkTracerProvider)>
where
    W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    let settings = config
        .settings::<Settings>()
        .map_err(|_| loco_rs::Error::string("链路追踪配置格式无效"))?;
    let endpoint = settings.telemetry.otlp_traces_endpoint.trim();
    let exporter = (!endpoint.is_empty())
        .then(|| make_exporter(endpoint))
        .flatten();
    let failed = !endpoint.is_empty() && exporter.is_none();
    let mut provider = SdkTracerProvider::builder()
        .with_resource(
            Resource::builder_empty()
                .with_service_name("miniapp-hub")
                .build(),
        )
        .with_sampler(Sampler::AlwaysOn);
    if let Some(exporter) = exporter {
        let batch = BatchSpanProcessor::builder(exporter)
            .with_batch_config(
                BatchConfigBuilder::default()
                    .with_max_queue_size(1024)
                    .with_max_export_batch_size(128)
                    .with_scheduled_delay(Duration::from_millis(500))
                    .build(),
            )
            .build();
        provider = provider.with_span_processor(batch);
    }
    let provider = provider.build();
    let otel = tracing_opentelemetry::layer()
        .with_tracer(provider.tracer("miniapp-hub"))
        .with_location(false)
        .with_threads(false)
        .with_filter(filter_fn(|meta| {
            meta.is_span() && meta.target() == SPAN_TARGET
        }));
    let logs = config.logger.enable.then(|| {
        logger::init_layer(writer, &config.logger.format, true)
            .with_filter(logger::init_env_filter::<App>(
                config.logger.override_filter.as_ref(),
                &config.logger.level,
            ))
            .with_filter(filter_fn(safe_log_target))
    });
    let subscriber = tracing_subscriber::registry().with(logs).with(otel);
    let dispatch = tracing::Dispatch::new(subscriber);
    if failed {
        tracing::dispatcher::with_default(&dispatch, || {
            tracing::warn!("otlp_exporter_unavailable");
        });
    }
    Ok((dispatch, provider))
}

fn make_exporter(endpoint: &str) -> Option<SpanExporter> {
    let url = reqwest::Url::parse(endpoint).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    SpanExporter::builder()
        .with_http()
        .with_protocol(Protocol::HttpBinary)
        .with_endpoint(url.as_str())
        .with_timeout(EXPORT_TIMEOUT)
        .with_retry_policy(RetryPolicy::disabled())
        .build()
        .ok()
}

fn safe_log_target(metadata: &Metadata<'_>) -> bool {
    // 客户端、ORM 与 Loco 的错误处理可能记录查询、请求路径和底层错误链。
    let target = metadata.target();
    ![
        "reqwest",
        "hyper",
        "hyper_util",
        "h2",
        "tower_http",
        "rustls",
        "sqlx",
        "sea_orm",
        "opentelemetry",
        "opentelemetry_sdk",
        "opentelemetry_otlp",
        "opentelemetry_http",
        "loco_rs::controller::middleware::logger",
        "loco_rs::controller::middleware::catch_panic",
        "loco_rs::controller::monitoring",
    ]
    .iter()
    .any(|prefix| {
        target == *prefix
            || target
                .strip_prefix(prefix)
                .is_some_and(|s| s.starts_with("::"))
    }) && target != "loco_rs::controller"
}

pub(crate) fn init(ctx: &AppContext) -> Result<()> {
    let (dispatch, provider) = build_subscriber(&ctx.config, std::io::stdout)?;
    dispatch
        .try_init()
        .map_err(|_| loco_rs::Error::string("无法初始化应用日志订阅器"))?;
    ctx.shared_store.insert(provider);
    Ok(())
}

pub(crate) async fn shutdown(ctx: &AppContext) {
    if let Some(provider) = ctx.shared_store.get::<SdkTracerProvider>() {
        let _ =
            tokio::task::spawn_blocking(move || provider.shutdown_with_timeout(SHUTDOWN_TIMEOUT))
                .await;
    }
}
