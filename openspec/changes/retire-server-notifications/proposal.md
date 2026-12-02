# Proposal

## Why

运维通知子系统从未在任何配置文件里启用：四份 YAML 都没有 `settings.platform.notifications` 段，`NotificationSettings` 恒为默认值，`route()` 恒返回 `None`。派发、模板、两个受管任务、Bark/Telegram/SMTP 三个渠道适配与 `mailers::operations` 的 SMTP 发信器全部不可达，只有测试覆盖得到它们。用户已裁定「APP 都没发布，没有任何负担」，按项目「简洁但不简单」原则，不可达的配置段和渠道适配不应继续留在仓库里表达「将来可能告警」。

## What Changes

- 删除 `settings.platform.notifications` 配置段（`NotificationSettings`、`Route`、`SmtpSettings`、`TelegramSettings`、`BarkSettings`）与其 `validate()`。`PlatformSettings` 保持 `deny_unknown_fields`，写入 `notifications` 现在会被配置预检拒绝。
- 删除 `src/platform/notifications/**`（派发、约束、模板与内部用例）与 `notifications_check`、`notifications_smoke` 两个受管任务及其注册。
- 删除 `src/integrations/notifications/**`（Bark、Telegram、共享 HTTP 客户端）与 `src/mailers/**`（`Operations`、`SmtpSettings`），并从 `loco-rs` 特性中移除 `mailer`。
- `purge_miniapp_sessions` 保留会话清理本身；SQL 失败只以任务退出码表达，不再派发「会话清理未确认」事件。
- 退役文档：删除 `docs/wiki/notifications.md` 与 `docs/server-notifications.md`，更新使用指南导航、状态页、配置页与运维路线图。

## Capabilities

### Removed Capabilities

- `server-notifications`: 平台运维通知的受信配置、会话清理告警派发、独立配置检查与固定样例投递。

## Impact

- Hub 代码：`src/platform/notifications/**`、`src/integrations/notifications/**`、`src/mailers/**`、`src/tasks/notifications_{check,smoke}.rs`、`src/tasks/purge_miniapp_sessions.rs`、`src/platform/settings.rs`、`src/app.rs`、`src/lib.rs`、`src/platform/mod.rs`、`src/integrations/mod.rs`。
- 依赖：`Cargo.toml` 去掉 `mailer` 特性，`Cargo.lock` 随之移除 `lettre`、`email-encoding`、`email_address`、`hostname` 等 72 行记录。
- 测试：`tests/notifications_ops.rs` 删除；`tests/tasks/purge_miniapp_sessions.rs` 仍覆盖清理语义。
- 无客户端可观察行为变化：通知从不对小程序暴露接口、状态码或字段，`/api` 契约与 OpenAPI 不变。
- 小程序仓无影响：该仓从未消费通知配置。
