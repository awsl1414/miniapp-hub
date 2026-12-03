//! 测试小程序 b 的条目 DTO。字段名与查询参数都用 camelCase。

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// 单个条目。`id` 由服务端生成，客户端只把它当路径参数用。
#[derive(Serialize, ToSchema)]
pub(crate) struct Item {
    #[schema(format = "uuid")]
    pub id: String,
    pub title: String,
    pub done: bool,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct Items {
    pub items: Vec<Item>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CreateItem {
    /// 裁剪后须为 1–80 个字符。
    #[schema(min_length = 1, max_length = 80)]
    pub title: String,
    /// 缺省为 false。
    #[serde(default)]
    pub done: bool,
}

/// 部分更新：只写给出的字段。两个字段都不给、给出 `null` 或未知字段都是 422。
#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct UpdateItem {
    #[serde(default)]
    #[schema(min_length = 1, max_length = 80)]
    pub title: Option<String>,
    #[serde(default)]
    pub done: Option<bool>,
}
