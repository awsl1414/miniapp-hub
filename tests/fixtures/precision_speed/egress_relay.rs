use axum::{Router, extract::Request, http::HeaderValue, response::IntoResponse};
use std::{net::SocketAddr, time::Duration};

pub const SOURCE: &str = "x-precision-speed-client-ip";
pub const V4: &str = "8.8.4.4";

pub fn relay(backend: SocketAddr, sources: &'static [&'static str]) -> Router {
    assert!(backend.ip().is_loopback());
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap();
    Router::new().fallback(move |request: Request| {
        let client = client.clone();
        async move {
            let mut headers = request.headers().clone();
            for name in [
                SOURCE,
                "host",
                "connection",
                "content-length",
                "transfer-encoding",
            ] {
                headers.remove(name);
            }
            // 只在测试反代覆盖离线字面量；转发目标始终是本轮实际监听的回环端口。
            for source in sources {
                headers.append(SOURCE, HeaderValue::from_static(source));
            }
            let mut url = reqwest::Url::parse(&format!("http://{backend}/")).unwrap();
            url.set_path(request.uri().path());
            url.set_query(request.uri().query());
            let response = client
                .request(request.method().clone(), url)
                .headers(headers)
                .send()
                .await
                .unwrap();
            let status = response.status();
            let headers = response.headers().clone();
            (status, headers, response.bytes().await.unwrap()).into_response()
        }
    })
}
