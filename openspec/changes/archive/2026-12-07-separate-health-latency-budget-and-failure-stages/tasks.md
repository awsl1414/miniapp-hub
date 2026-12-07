# Tasks

## 1. 延迟段的预算分界与失败归因

- [x] 1.1 `latency()` 的连接、TLS 握手与升级改由 `settings.timeout_ms` 限制，选择预算只覆盖 PING 回显往返。
- [x] 1.2 四段失败分别产出 `latency-tls`、`latency-upgrade`、`latency-accept`、`latency-echo`，`measure()` 原样透传。
- [x] 1.3 回环替身支持握手延迟、回显延迟与四种协议偏差，覆盖「握手 1.4s 而回显在预算内 → 通过」与「回显超预算 → 失败」。
- [x] 1.4 同步 `docs/wiki/precision-speed.md` 的测量预算与 503 排查口径。

## 2. 验收

- [x] 2.1 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`、`cargo test --workspace --locked`。
- [x] 2.2 在专库回环 PostgreSQL 上复跑 `precision_speed::catalog::health`，确认新用例在旧实现上失败、在新实现上通过。
