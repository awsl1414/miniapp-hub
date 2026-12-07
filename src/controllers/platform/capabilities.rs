//! 能力发现：把启动时算好的装配结果原样交给客户端。

use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, State, rejection::PathRejection},
    http::StatusCode,
    response::IntoResponse,
};
use loco_rs::prelude::{AppContext, Routes, get};
use std::sync::Arc;

use crate::{
    dtos::common::Capabilities,
    platform::{
        applications::Product,
        settings::{ValidatedPlatform, domain},
    },
};

pub(crate) const CAPABILITIES_PATH: &str = "/api/v1/apps/{app}/platform/capabilities";

pub fn routes() -> Routes {
    Routes::new().add(CAPABILITIES_PATH, get(read))
}

/// 按应用键索引的装配结果。
///
/// 请求期只查这张表，不重新推导依赖：`capabilities` 的可信度来自它与启动日志用的是
/// 同一份 `Assembly`。停用应用不在表内，因此「未登记」与「已停用」返回同一个 404。
#[derive(Default)]
pub(crate) struct Catalog {
    apps: HashMap<String, Capabilities>,
}

impl Catalog {
    pub(crate) fn from_assembly(platform: &ValidatedPlatform) -> Self {
        let mut apps = HashMap::new();
        for app in &platform.enabled {
            let key = app.binding.key();
            let product = platform.products.product_for(app.binding.id());
            apps.insert(
                key.to_owned(),
                Capabilities {
                    app: key.to_owned(),
                    product: product.map(module_name).map(str::to_owned),
                    capabilities: app
                        .assembly
                        .assembled
                        .iter()
                        .filter_map(|name| capability_symbol(name))
                        .map(str::to_owned)
                        .collect(),
                    modules: std::iter::once(MODULE_PLATFORM)
                        .chain(product.map(module_name))
                        .map(str::to_owned)
                        .collect(),
                },
            );
        }
        Self { apps }
    }

    /// 装配结果由启动流程写入；缺失说明运行环境不是标准装配，按不存在处理。
    pub(crate) fn get(ctx: &AppContext) -> Option<Arc<Self>> {
        ctx.shared_store.get::<Arc<Self>>()
    }

    pub(crate) fn entry(&self, key: &str) -> Option<&Capabilities> {
        self.apps.get(key)
    }
}

const MODULE_PLATFORM: &str = "platform";

/// 域 → 分组 `x-gate` 符号。
///
/// 闭集与 `api-design.yaml` 的 `x-gate` 一致：内容安全与客服没有客户端入口，不进
/// `capabilities`；`app_enabled` 也不进——能读到这份响应本身就说明应用已启用。
fn capability_symbol(domain_name: &str) -> Option<&'static str> {
    match domain_name {
        domain::PROFILE_PRIVACY => Some("profile_privacy"),
        domain::PROFILE_PHONE => Some("phone_verification"),
        domain::PROFILE_AVATAR => Some("profile_avatar"),
        domain::FILES => Some("private_files"),
        _ => None,
    }
}

/// 产品键就是 URL 第一段，所以模块名直接取产品键。
fn module_name(product: Product) -> &'static str {
    match product {
        Product::PrecisionSpeed => "precision-speed",
        Product::DemoB => "demo-b",
    }
}

#[utoipa::path(get, operation_id = "platform.capabilities.read", path = "/api/v1/apps/{app}/platform/capabilities", tag = "platform-capabilities",
    params(("app" = String, Path, pattern = "^[a-z0-9]+(?:-[a-z0-9]+)*$", max_length = 63)),
    responses((status = 200, description = "当前应用启用的能力与模块清单", body = Capabilities)))]
pub(crate) async fn read(
    extracted: std::result::Result<Path<String>, PathRejection>,
    State(ctx): State<AppContext>,
) -> impl IntoResponse {
    let (Ok(Path(key)), Some(catalog)) = (extracted, Catalog::get(&ctx)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match catalog.entry(&key) {
        Some(entry) => Json(entry).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}
