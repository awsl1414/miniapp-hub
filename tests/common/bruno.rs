use axum::Router;
use loco_rs::{Error, Result};
use std::{net::Ipv4Addr, net::SocketAddr};
use tokio::net::TcpListener;
#[cfg(unix)]
use tokio::signal::unix::{Signal, SignalKind, signal};

pub struct Server {
    listener: TcpListener,
    #[cfg(unix)]
    interrupt: Signal,
    #[cfg(unix)]
    terminate: Signal,
}

impl Server {
    pub async fn bind() -> Result<Self> {
        let port = std::env::var("BRUNO_PORT")
            .unwrap_or_else(|_| "0".into())
            .parse::<u16>()
            .map_err(|_| Error::string("BRUNO_PORT 必须是有效端口"))?;
        // 迁移前注册信号。初始化尚未完成时收到 TERM，也要经过 schema 清理。
        #[cfg(unix)]
        let (interrupt, terminate) = (
            signal(SignalKind::interrupt())?,
            signal(SignalKind::terminate())?,
        );
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
        Ok(Self {
            listener,
            #[cfg(unix)]
            interrupt,
            #[cfg(unix)]
            terminate,
        })
    }

    pub fn addr(&self) -> std::io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    pub async fn serve(self, router: Router) -> Result<()> {
        #[cfg(unix)]
        let shutdown = async move {
            let (mut interrupt, mut terminate) = (self.interrupt, self.terminate);
            tokio::select! {
                _ = interrupt.recv() => (),
                _ = terminate.recv() => (),
            }
        };
        #[cfg(not(unix))]
        let shutdown = loco_rs::boot::shutdown_signal();
        axum::serve(self.listener, router)
            .with_graceful_shutdown(shutdown)
            .await?;
        Ok(())
    }
}
