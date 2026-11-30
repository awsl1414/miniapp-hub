# D5：未选通知渠道截止分类修正

基于 Hub `dev@f024ee4` 和已审查的 [D5 持久审计候选](d5-audit-verification.md)，对应审查 `task_260b1bd2f30b` / `msg_146f4c00efda`。仅修改目录平台发送边界及其测试，不修改通用 `DispatchRun`、会话清理或试投、数据库约束、迁移、配置和前端。不勾 6.5，不替代独立复核或正式启用签收。

`within()` 在首轮询前已到共享截止时可返回 `NotSent`，调用方的惰性选择尚未执行，所以未选渠道也可能得到该分类。目录认领事务已按路由快照持久化未选 `Skipped`；把错误分类原样写回会因选路不匹配而回滚三路结果。目录平台 `send_via` 在返回完成结果时以同一 `CatalogRoute` 快照把未选强制为 `Skipped`，所选分类保持原样，包括 `NotSent`、`Unknown` 与 `Accepted`。执行级错误保持原返回行为。无路由仍不认领、不读秘密，持久认领后不补发。

## 修前与修后证据

两个新增用例在派发测试边界直接注入共享截止未轮询分支的 `NotSent`，不依赖真实计时或 future 轮询顺序，也不改通用派发器或增加可配置预算。

| 用例 | 修前 | 修后断言 |
| --- | --- | --- |
| `catalog_masks_only_unselected_pre_poll_deadline_outcomes` | 未选 SMTP 返回 `NotSent`，断言失败 | 未选 SMTP 为 `Skipped`；Telegram 的 `Accepted` 保留；逐次验证所选 Bark 的 `NotSent`、`Unknown`、`Accepted` 均保留。 |
| `partial_route_keeps_deadline_skip_and_selected_success_in_one_audit` | PostgreSQL 结果事务未满足三路写回约束，任务报「结果提交未确认」 | 独立连接先读 `Skipped/Unknown/Unknown`，再在同一批次读 `Skipped/Accepted/NotSent` 和写回时戳。已知成功未被抹为初始未知；再次同步无派发，记录不变。 |

使用 [专库护栏](../../../tests/README.md) 新建独享 PostgreSQL 17.12，仅监听 `127.0.0.1` 随机端口；管理员经临时 Unix socket 创建库和一次性 SCRAM 登录角色，撤公共权限，仅授测试角色库级 `CONNECT, CREATE`，角色非库所有者且无提升权限。清除开发连接和 `PG*`，仅传合成的 `TEST_DATABASE_URL`；没有 Redis、真实通知目标或真实节点。本轮不重跑原审查；以下命令在候选工位执行：

```sh
# 先不应用生产修正，两个用例均应因分类不符失败
cargo test --offline --locked --lib catalog_masks_only_unselected_pre_poll_deadline_outcomes -- --test-threads=1
cargo test --offline --locked --lib partial_route_keeps_deadline_skip_and_selected_success_in_one_audit -- --test-threads=1
# 应用修正后运行命中回归
cargo test --offline --locked --lib tasks::precision_speed_sync::platform_flow_tests -- --test-threads=1
cargo test --offline --locked --lib notifications -- --test-threads=1
cargo test --offline --locked --test notifications_ops -- --test-threads=1
cargo fmt --all -- --check
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
OPENSPEC_TELEMETRY=0 openspec validate --all --strict --no-interactive
CARGO_NET_OFFLINE=true cargo api-docs --check
git diff --exit-code HEAD -- docs/api/openapi.json
git diff --check
```

修正后共通过 41 项：6 项目录平台联验、34 项通知库测和 1 项旧通知 CLI；格式、Clippy、严格 OpenSpec（15 项）、OpenAPI 和差异检查通过。修前专库为 `127.0.0.1:64420`（PID 2025），修后为 `127.0.0.1:49675`（PID 3355）；两轮退出前隔离 schema 和测试角色连接均为 0，退出后 `pg_isready` 无响应、`lsof` 无监听、`ps` 无原 PID，临时目录已删除。

实际 UTC 调度、坏 CSV 真实取数、跨日不重放和物理提交未确认不属于本轮复核证据。未使用真机、DevTools、目标 AppID 或生产环境，未提交或推送。可观测性、凭据类型、DNS 样本及运维文档另行处理。
