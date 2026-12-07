# Tasks

## 1. 删除不可达的通知子系统

- [x] 1.1 删除 `src/platform/notifications/**`、`src/integrations/notifications/**`、`src/mailers/**`，并从 `src/platform/mod.rs`、`src/integrations/mod.rs`、`src/lib.rs` 摘除模块声明。
- [x] 1.2 从 `PlatformSettings` 与 `ValidatedPlatform` 摘除 `notifications` 字段、默认值与 `validate()` 调用，保留 `deny_unknown_fields`。
- [x] 1.3 删除 `notifications_check`、`notifications_smoke` 任务及 `App::register_tasks` 注册；`purge_miniapp_sessions` 只保留清理调用，失败以任务退出码表达。
- [x] 1.4 从 `loco-rs` 特性移除 `mailer`，同步 `Cargo.lock`。

## 2. 验证与退役文档

- [x] 2.1 删除 `tests/notifications_ops.rs`，确认 `tests/tasks/purge_miniapp_sessions.rs` 仍覆盖清理与批次边界。
- [x] 2.2 删除 `docs/wiki/notifications.md`、`docs/server-notifications.md`，更新使用指南导航、状态页、配置页、部署页与运维路线图；历史验证记录保留原样。
- [x] 2.3 跑 `cargo fmt`、`cargo clippy -D warnings`、`cargo api-docs --check` 与工作区测试，确认无残留引用和未使用依赖。
