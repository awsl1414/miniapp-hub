# Tasks

## 1. 删除开关并保留端点约束

- [x] 1.1 删除 `PublicEgressSettings.enabled` 与 `read_at` 里的开关判断，保留「查询语法 → 配额 → 来源」顺序与 `Unavailable` 的剩余来源（配额锁故障、来源不可确认）。
- [x] 1.2 更新单元用例：默认值只剩 `requests_per_minute`，`enabled` 作为未知键被拒绝；不可确认来源仍计配额。
- [x] 1.3 更新 HTTP 与配置预检用例：`tests/requests/precision_speed_public_egress.rs` 的未知/直连/错误对端闭锁与配额断言保留，`tests/config_check_cli.rs` 把 `enabled` 列为非法键。

## 2. 文档与验收

- [x] 2.1 同步 `docs/api/README.md`、`docs/wiki/precision-speed.md`、`docs/wiki/deployment.md`、`docs/wiki/status.md`，说明停用改由 `ingress`/`trusted_proxies` 承担。
- [ ] 2.2 在本机合成反代下重跑 `tests/requests/precision_speed_public_egress.rs` 与 `python3 tests/bruno/run.py public-egress`，确认真实入口、防旁路与日志脱敏仍分别签收，不用合成结果代替生产启用。
