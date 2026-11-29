use std::time::Duration;

use reqwest::Url;
use serde_json::Value;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

const IO_DEADLINE: Duration = Duration::from_secs(3);

pub(crate) struct Mock(TcpListener);

impl Mock {
    pub(crate) async fn bind() -> Self {
        Self(
            TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
                .await
                .unwrap(),
        )
    }

    pub(crate) fn origin(&self) -> Url {
        Url::parse(&format!("http://{}", self.0.local_addr().unwrap())).unwrap()
    }

    pub(crate) async fn request(&self) -> (TcpStream, Request) {
        timeout(IO_DEADLINE, async {
            let (mut stream, _) = self.0.accept().await.unwrap();
            let mut buf = Vec::new();
            let head_end = loop {
                read_more(&mut stream, &mut buf).await;
                if let Some(end) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
                    break end + 4;
                }
            };
            let head = String::from_utf8(buf[..head_end].to_vec()).unwrap();
            let len = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            while buf.len() < head_end + len {
                read_more(&mut stream, &mut buf).await;
            }
            let json = serde_json::from_slice(&buf[head_end..]).unwrap();
            (stream, Request { head, json })
        })
        .await
        .unwrap()
    }

    pub(crate) async fn assert_no_connection(&self) {
        assert!(
            timeout(Duration::from_millis(120), self.0.accept())
                .await
                .is_err()
        );
    }
}

pub(crate) struct Request {
    pub(crate) head: String,
    pub(crate) json: Value,
}

async fn read_more(stream: &mut TcpStream, bytes: &mut Vec<u8>) {
    let mut buf = [0; 2048];
    let n = stream.read(&mut buf).await.unwrap();
    assert!(n > 0 && bytes.len() + n <= 160 * 1024);
    bytes.extend_from_slice(&buf[..n]);
}

pub(crate) async fn reply(mut stream: TcpStream, status: &str, headers: &str, body: &str) {
    let head = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{headers}\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.write_all(body.as_bytes()).await.unwrap();
}
