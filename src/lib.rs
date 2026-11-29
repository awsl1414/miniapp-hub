pub mod app;
pub mod controllers;
pub mod dtos;
pub mod initializers;
pub mod integrations;
pub mod mailers;
mod middleware;
pub mod miniapps;
pub mod models;
pub mod openapi;
pub mod platform;
pub mod tasks;
pub mod telemetry;
pub mod workers;

#[cfg(test)]
#[allow(clippy::duplicate_mod, reason = "内联手机号测试复用独享库护栏")]
#[path = "../tests/common/db.rs"]
mod phone_db_fixture;
