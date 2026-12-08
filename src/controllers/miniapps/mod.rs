//! 各小程序的 API 入口。

use crate::dtos::common::{RoutePolicies, RoutePolicy};

pub(crate) mod miniprogram_demo;
pub mod precision_speed;
pub mod precision_speed_community;
pub mod precision_speed_results;

/// 产品路由对平台中间件的统一声明。
///
/// 各控制器只声明自己的入口；这里汇总，避免通用中间件反向依赖具体产品。
pub(crate) const ROUTE_POLICIES: RoutePolicies = &[
    (
        miniprogram_demo::ITEMS_PATH,
        miniprogram_demo::items_policy(),
    ),
    (
        miniprogram_demo::ITEM_PATH,
        miniprogram_demo::items_policy(),
    ),
    (precision_speed::CANDIDATES_PATH, candidates_policy()),
    (precision_speed::PUBLIC_EGRESS_PATH, egress_policy()),
    (
        precision_speed_results::GUEST_CREDENTIALS_PATH,
        precision_speed_results::results_policy(),
    ),
    (
        precision_speed_results::RESULTS_PATH,
        precision_speed_results::results_policy(),
    ),
    (
        precision_speed_results::RESULT_PATH,
        precision_speed_results::results_policy(),
    ),
    (
        precision_speed_results::PUBLICATION_PREVIEW_PATH,
        precision_speed_results::results_policy(),
    ),
    (
        precision_speed_results::PUBLICATION_PATH,
        precision_speed_results::results_policy(),
    ),
    (
        precision_speed_results::CLAIM_PREVIEW_PATH,
        precision_speed_results::results_policy(),
    ),
    (
        precision_speed_results::CLAIM_PATH,
        precision_speed_results::results_policy(),
    ),
    (
        precision_speed_results::RECEIPT_PATH,
        precision_speed_results::results_policy(),
    ),
    (
        precision_speed_results::LEADERBOARD_PATH,
        precision_speed_results::results_policy(),
    ),
    (
        precision_speed_results::COMPARISON_PATH,
        precision_speed_results::results_policy(),
    ),
];

const fn candidates_policy() -> RoutePolicy {
    RoutePolicy {
        no_store: true,
        force_request_id: true,
        timeout_as_unavailable: true,
        normalize_errors: true,
        public_egress: false,
    }
}

const fn egress_policy() -> RoutePolicy {
    RoutePolicy {
        no_store: true,
        force_request_id: true,
        timeout_as_unavailable: true,
        normalize_errors: true,
        public_egress: true,
    }
}
