# Tasks

## 1. 上下文读维护角色表

- [x] 1.1 在 `moderation/roles.rs` 增加只读判定 `Maintainer::holds`，与事务内 `require_in` 共用 `app_id` + `user_id` 过滤；`require_in` 的共享锁语义不变。
- [x] 1.2 `context` handler 用 `holds` 填 `canModerate`，昵称与能力读同一次请求的 `Author`；`POST /reports`、队列、详情与处置的授权不动。
- [x] 1.3 运行 `cargo api-docs` 更新 `docs/api/openapi.json` 的字段与响应描述。

## 2. 验收

- [x] 2.1 隔离专库 Rust 用例覆盖维护者 `true`、同应用非维护者 `false`、撤销后 `false`、无凭据 `401`、跨应用既有 `401`，并保留举报对非维护者开放的原断言。
- [x] 2.2 Bruno `moderation` 套件的维护者上下文断言改为 `true`；`text` 套件的游客、未开放应用与首次上下文断言保持。
- [x] 2.3 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`、`cargo test --workspace --locked` 通过。

## 3. 文档对账

- [x] 3.1 更新 `docs/api/README.md`、`docs/miniapps/precision-speed/api-integration-audit.md`、`docs/wiki/precision-speed.md` 与 `docs/wiki/status.md` 中「`can_moderate` 恒为 `false`」的表述，补维护能力的核对命令与失败判断。
- [x] 3.2 记录小程序仓无变更依据：本变更只改 Hub 的 `me/context` 字段值与 OpenAPI 描述，前端尚未调用该端点；接线属于小程序仓后续候选。
