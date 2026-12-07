//! 示例小程序：给 Bruno 全量用例和联调提供一个最小、干净的 CRUD 靶子。
//!
//! 内部按这个应用自己的业务切分（当前只有 `items`），不要求与其他小程序同名或同层。
//! HTTP 入口在 `crate::controllers::miniapps::miniprogram_demo`；这里只放条目规则和表读写。
//! 它不参与任何产品能力，也不要因为「写得通用」被上提成平台能力。

pub(crate) mod items;
