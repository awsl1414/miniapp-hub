# Proposal

## Why

`settings.products.precision_speed.public_egress.enabled` 从未在任何配置里出现，默认 `false`，使 `GET /api/v1/apps/{app}/precision-speed/network-info/public-egress` 恒返回 `503`。能力本身（可信来源判定、独立应用级配额、HEAD 与日志脱敏）已交付并被隔离用例覆盖，开关没有对应任何真实风险：真正决定能否返回地址的是「部署能否确认可信来源」。它还带来一个实现错误——先扣配额再判开关，关掉时仍消耗用户额度。

## What Changes

- 删除 `PublicEgressSettings.enabled`。`settings.products.precision_speed.public_egress` 只剩可选正整数 `requests_per_minute`（默认 60，按应用、进程计数）；写入 `enabled` 会被配置预检拒绝。
- 端点行为变为「能确认可信来源即按配额可用」：可信直连或受信代理给出公网地址时 `200 {"ipAddress":"…"}`，信任链不可确认或非公网时仍 `503`，配额耗尽 `429`。读取顺序为查询语法 → 配额 → 来源，超限时不读取连接来源。
- 停用自查改由来源配置承担：`ingress: unknown` 并清空 `trusted_proxies` 即回到 `503`。
- 同步更新 `docs/api/README.md`、`docs/wiki/precision-speed.md`、`docs/wiki/deployment.md` 与 `docs/wiki/status.md` 里对该开关的描述。

## Capabilities

### Modified Capabilities

- `precision-speed-testing`: 公网自查不再有独立启用开关，可用性只由可信来源与限额决定。

## Impact

- Hub 代码：`src/miniapps/precision_speed/public_egress.rs`（删除字段与开关判断，顺序变为配额后读来源）、`src/miniapps/precision_speed/public_egress_tests.rs`。
- 测试：`tests/requests/precision_speed_public_egress.rs` 去掉 `enabled` 用例并保留未知/直连/错误对端的闭锁与配额断言；`tests/config_check_cli.rs` 把 `enabled` 改为被拒绝的键。
- 客户端可观察变化：同一次请求在「可信来源可用」时由 `503` 变为 `200`，这是本变更唯一的行为差异，验收场景见规格增量。
- OpenAPI 形状不变（`PublicEgressResponse` 与错误码集合不变），`docs/api/openapi.json` 无需结构变更。
- 小程序仓无影响：候选只在有受信装配时才调用该端点，端点仍可能因来源不可确认返回 `503`。
