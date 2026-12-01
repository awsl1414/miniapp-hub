// 成绩领域已进入模块树；生产适配见 `production`，仍只被隔离测试使用的构造函数
// 保留本豁免，避免把测试准备误报成生产入口。
#![allow(dead_code, reason = "部分构造函数与读辅助只由隔离测试或后续接缝使用")]

pub(crate) mod consent;
pub(crate) mod consent_receipt;
pub(crate) mod private_store;
pub(crate) mod production;
pub(crate) mod public_projection;
pub(crate) mod records;
pub(crate) mod scope;
pub(crate) mod summary;

#[cfg(test)]
mod tests;
