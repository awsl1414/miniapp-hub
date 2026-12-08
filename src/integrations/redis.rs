use std::time::Duration;

use redis::{
    Client, ErrorKind, IntoConnectionInfo, ProtocolVersion, RedisError, ServerErrorKind,
    aio::{ConnectionManager, ConnectionManagerConfig},
};
use url::{Host, Url};

const CONNECT_ATTEMPT: Duration = Duration::from_secs(1);
const STARTUP: Duration = Duration::from_millis(2500);
const OPERATION: Duration = Duration::from_millis(500);

pub(crate) struct Redis {
    manager: ConnectionManager,
}

#[derive(Clone, Copy)]
pub(crate) enum RedisTransport {
    Development,
    TlsOnly,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum RedisFailure {
    #[error("Redis 连接配置无效")]
    InvalidConfig,
    #[error("Redis 身份验证失败")]
    Authentication,
    #[error("Redis ACL 拒绝操作")]
    Permission,
    #[error("Redis 操作超时")]
    Timeout,
    #[error("Redis 连接不可用")]
    Unavailable,
    #[error("Redis 响应无效或操作失败")]
    Response,
}

impl Redis {
    pub(crate) async fn connect(
        uri: &str,
        transport: RedisTransport,
    ) -> Result<Self, RedisFailure> {
        let client = validated_client(uri, transport)?;
        if matches!(
            client.get_connection_info().addr(),
            redis::ConnectionAddr::TcpTls { .. }
        ) {
            // 工作区同时启用了 ring 和 aws-lc；rustls 无法自动选择默认提供方。
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        }
        let config = ConnectionManagerConfig::new()
            .set_connection_timeout(Some(CONNECT_ATTEMPT))
            .set_response_timeout(Some(OPERATION))
            .set_number_of_retries(1)
            .set_min_delay(Duration::from_millis(40))
            .set_max_delay(Duration::from_millis(100));
        // 客户端延迟建立连接；实际的连接与认证均受首次 PING 的总期限约束。
        let manager = client
            .get_connection_manager_lazy(config)
            .map_err(classify)?;
        let instance = Self { manager };
        instance.ping_before(STARTUP).await?;
        Ok(instance)
    }

    async fn ping_before(&self, budget: Duration) -> Result<(), RedisFailure> {
        // 响应超时不包含等待重连的时间。
        tokio::time::timeout(budget, self.ping_inner())
            .await
            .map_err(|_| RedisFailure::Timeout)?
    }

    async fn ping_inner(&self) -> Result<(), RedisFailure> {
        let mut connection = self.manager.clone();
        let response: String = redis::cmd("PING")
            .query_async(&mut connection)
            .await
            .map_err(classify)?;
        if response == "PONG" {
            Ok(())
        } else {
            Err(RedisFailure::Response)
        }
    }
}

fn validated_client(uri: &str, transport: RedisTransport) -> Result<Client, RedisFailure> {
    if uri.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(RedisFailure::InvalidConfig);
    }
    let url = Url::parse(uri).map_err(|_| RedisFailure::InvalidConfig)?;
    if !matches!(url.path(), "" | "/" | "/0")
        || url.query().is_some()
        || url.fragment().is_some()
        || url.port() == Some(0)
    {
        return Err(RedisFailure::InvalidConfig);
    }
    let local_development =
        matches!(transport, RedisTransport::Development) && is_development_host(url.host());
    match url.scheme() {
        "rediss" => {}
        "redis" if local_development => {}
        _ => return Err(RedisFailure::InvalidConfig),
    }
    let info = url
        .into_connection_info()
        .map_err(|_| RedisFailure::InvalidConfig)?;
    let settings = info.redis_settings();
    let username = settings.username().unwrap_or("default");
    if username.trim().is_empty()
        || (username == "default" && !local_development)
        || !settings.password().is_some_and(|pw| !pw.trim().is_empty())
    {
        return Err(RedisFailure::InvalidConfig);
    }
    // RESP3 直接认证选定账号，避免 RESP2 在旧版 AUTH 响应后切换身份。
    let settings = settings
        .clone()
        .set_username(username)
        .set_protocol(ProtocolVersion::RESP3)
        .set_skip_set_lib_name();
    Client::open(info.set_redis_settings(settings)).map_err(|_| RedisFailure::InvalidConfig)
}

fn is_development_host(host: Option<Host<&str>>) -> bool {
    match host {
        Some(Host::Ipv4(ip)) => ip.is_loopback() || ip.is_private(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        // redis 不是 URL 标准特殊 scheme；IPv4 字面量可能由 URL 解析成 Domain。
        Some(Host::Domain(host)) => host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback() || ip.is_private()),
        None => false,
    }
}

fn classify(error: RedisError) -> RedisFailure {
    // 服务端和客户端都可能在 detail 中附带输入；不保留底层错误链。
    match (error.kind(), error.code()) {
        (ErrorKind::AuthenticationFailed, _) | (_, Some("NOAUTH" | "WRONGPASS")) => {
            RedisFailure::Authentication
        }
        (ErrorKind::Server(ServerErrorKind::NoPerm), _) => RedisFailure::Permission,
        _ if error.is_timeout() => RedisFailure::Timeout,
        _ if error.is_io_error() => RedisFailure::Unavailable,
        _ => RedisFailure::Response,
    }
}

#[cfg(test)]
mod tests;
