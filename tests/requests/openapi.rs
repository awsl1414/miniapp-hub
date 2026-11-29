use std::collections::BTreeSet;

use loco_rs::{app::Hooks, testing::prelude::boot_test};
use miniapp_hub::{app::App, openapi::ApiDoc};
use serial_test::serial;
use utoipa::OpenApi;

#[tokio::test]
#[serial]
async fn openapi_matches_registered_api_routes() {
    let boot = boot_test::<App>().await.unwrap();
    let registered: BTreeSet<_> = App::routes(&boot.app_context)
        .collect()
        .into_iter()
        .filter(|route| route.uri == "/api" || route.uri.starts_with("/api/"))
        .flat_map(|route| {
            route
                .actions
                .into_iter()
                .map(move |method| (method.to_string(), route.uri.clone()))
        })
        .collect();

    let document = ApiDoc::openapi();
    let documented: BTreeSet<_> = document
        .paths
        .paths
        .iter()
        .flat_map(|(path, item)| {
            [
                ("GET", item.get.is_some()),
                ("PUT", item.put.is_some()),
                ("POST", item.post.is_some()),
                ("DELETE", item.delete.is_some()),
                ("OPTIONS", item.options.is_some()),
                ("HEAD", item.head.is_some()),
                ("PATCH", item.patch.is_some()),
                ("TRACE", item.trace.is_some()),
            ]
            .into_iter()
            .filter(|(_, present)| *present)
            .map(move |(method, _)| (method.to_owned(), path.clone()))
        })
        .collect();

    let missing: Vec<_> = registered.difference(&documented).collect();
    let stale: Vec<_> = documented.difference(&registered).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "OpenAPI 缺少的路由：{missing:?}，已失效的文档路由：{stale:?}"
    );
}
