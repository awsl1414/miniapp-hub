// 成绩领域已进入模块树但尚无生产消费者与 HTTP 入口；接入调用方后删除本豁免，
// 让仍未接线的实现重新暴露为 dead_code 告警。
#![allow(dead_code, reason = "成绩领域尚无生产消费者")]

mod consent;
mod consent_receipt;
#[cfg(test)]
mod private_store;
#[cfg(test)]
mod public_projection;
mod records;
mod scope;
mod summary;

#[cfg(test)]
mod tests;
