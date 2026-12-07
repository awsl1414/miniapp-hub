# Proposal

## Why

T60 调研（`.git/preserved-reports/t60-health-latency/t60-health-latency-report.md` 建议 9.1、9.2）在真实节点上确认：延迟段把 TLS 握手算进 `selectionMaxMs`（默认 1200ms），本机 8 个参考健康节点里有 5 个四段全部成功却因握手慢被判失败，并因此删掉了已通过节点的健康证据；同时四类失败（TLS 握手、HTTP 升级、`Sec-WebSocket-Accept` 校验、PING 回显）全部塌成 `reason=latency`，日志无法区分「节点停摆」与「本机链路慢」，T14 就把 TLS 的 `SSLEOF` 记成了延迟失败。

## What Changes

- 延迟段的失败原因按阶段拆成四个稳定取值：`latency-tls`、`latency-upgrade`、`latency-accept`、`latency-echo`，`precision_speed_health_failed` 的 `reason` 不再是合并的 `latency`。
- 连接、TLS 握手与 WS 升级改由健康作业的 `settings.products.precision_speed.health.timeout_ms`（默认 4000ms）限制；端点事实里的选择预算 `selectionMaxMs` 只覆盖 PING 回显往返。**行为变更**：放宽准入，握手慢而回显快的节点现在判通过。
- 同步 `docs/wiki/precision-speed.md` 的健康测量与 503 排查口径。

## Capabilities

### Modified Capabilities

- precision-speed-testing：健康测量延迟段的时长预算分界与失败原因归因。

## Impact

影响 `src/miniapps/precision_speed/catalog/health.rs` 的延迟段与其回环用例、`precision_speed_health_failed` 日志的可观测字段，以及 `docs/wiki/precision-speed.md`。候选响应契约、选举排序与「失败关闭」语义不变；`ttl_ms`、`max_nodes` 与 TLS 校验强度不改。
