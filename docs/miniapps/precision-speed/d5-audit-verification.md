# D5：持久逐渠道审计候选

## 范围与迁移

基于 Hub `dev@f024ee4` 和 [D5 平台接线候选](d5-platform-verification.md)，对照 A1 的 6.5 与 D4 接缝。D2 迁移与 B3 工位逐字节相同；原样叠用 B3 的 `m20261129_221429_precision_speed_score_receipts` 迁移和登记，不叠用 B3 的源码。Loco 生成的 `m20261129_224926_precision_speed_catalog_delivery_audit` 排在 B3 之后。新表按来源、批次、渠道存审计，引用 D2 批次；不更新历史认领，不为旧批次填造渠道状态。删除此表会丢失新审计，不能把迁移回退当作停用方式。

前端只读核对 `dev@fc3b7d7`，HTTP API、OpenAPI、用户行为和配置开关未变。未改 D4 路由、模板和传输，未写真实目标、环境模板、正式运行手册或 Wiki；未提交、推送、启用或勾选 6.5。

## 如何核对

本轮已确认联网发布、同一已验证快照专路就绪，才进入 D2 的 UTC 日认领事务。事务同时为 SMTP、Telegram、Bark 写三行：已选 `Unknown`，未选 `Skipped`；初始行没有结果时间。无专路不读通知秘密、不认领；认领事务提交未确认不调用 D4。平台派发在事务外，仍持有 D3 文件槽，不改变模板或渠道行为。

任务将平台结果映射为目录自己的 `DeliveryStatus`。仅持有成功认领的 `ClaimedBatch` 可回写；按来源和批次限制为原三行、须尚未记录且匹配已选/未选。短事务用同一个语句时间原子保存三路具体分类。`Accepted` 表示上游接受而非送达；`Unknown` 不会按成功记，不保存重试提示、地址、秘密、正文、原 URL 或供应商错误。执行级错误没有可信逐路结果时不改初始行；回写失败或结果提交无法确认时，不重发、不撤目录、不重置资格。日志不是审计证据。

`Catalog::discovery_delivery_audit` 按持久批次 ID 内部只读查询：找不到批次返回 `None`；历史批次存在但 `channels` 为 `None`，表示没有持久渠道证据；当前批次有三路分类，有 `recorded_at` 表示结果事务已记录。未记录结果不代表确知未外送；已选初始未知和回写后的未知不能视为送达。此查询不返回认领权，也未新增 HTTP 或 CLI 接口。

## 受控复验

按 [专库护栏](../../../tests/README.md) 新建仅监听 `127.0.0.1` 随机端口的一次性 PostgreSQL；管理员通过临时 Unix socket 建专库、一次性 SCRAM 登录角色，撤公共库及 `public` schema 的创建权限，仅授测试角色专库 `CONNECT, CREATE`。角色非库 owner、无提升权限，显式注入 `TEST_DATABASE_URL`，不得打印 URI；清除 `DATABASE_URL`、`REDIS_URL` 和 `PG*`。生成迁移时也使用专库，生成后立即销毁第一轮实例；Loco 的 `test` 配置本身故意无法连接数据库。成功闭环用受控回环上游、真实数据库、真实 D4 模板与派发预算、进程内渠道替身，通知 CLI 在随机 schema 中用合成配置复验。不连接 Redis，不外呼供应商、真实节点或目标 AppID，不使用真机或 DevTools。

```sh
cargo test --offline --locked --lib tasks::precision_speed_sync -- --test-threads=1
cargo test --offline --locked --lib notifications -- --test-threads=1
cargo test --offline --locked --lib mailers::operations -- --test-threads=1
cargo test --offline --locked --test precision_speed_catalog_alert_flow --test notifications_ops --test precision_speed_catalog_discovery --test precision_speed_catalog --test precision_speed_catalog_sync -- --test-threads=1
cargo fmt --all -- --check
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
OPENSPEC_TELEMETRY=0 openspec validate --all --strict --no-interactive
CARGO_NET_OFFLINE=true cargo api-docs --check
git diff --exit-code HEAD -- docs/api/openapi.json
git diff --check
```

最终复跑通过 63 项：12 项同步任务、33 项通知库测、7 项 SMTP 库测和 11 项目录/CLI 集成。格式、Clippy、严格 OpenSpec（15 项）、OpenAPI 与差异检查通过。PostgreSQL 17.12 的生成实例 `127.0.0.1:56195`（PID 73782）、初验实例 `:57030`（PID 81508）和最终实例 `:60209`（PID 84316）均已销毁；最终退出前隔离 schema 与测试角色连接均为 0，退出后 `pg_isready` 无响应，`lsof` 无监听、`ps` 查不到原 PID，临时数据目录已删除。

- 升级从含 D2、B3 的版本建历史批次、再应用新增迁移；核对批次、UTC 日、全部成员保持原样，查不到历史渠道结果，同日不产生新认领。
- 两独立连接池竞争同日认领，只有一个得权；旁路连接只在提交后看见初始审计。明确拒绝认领提交时不留下批次或初始行。缺专路不进入读秘密的派发端口，不认领；补专路合并积存，保留 D4 的排序前缀与省略计数。
- 平台联验核对接受、明确拒绝、超时未知和结果时间；取消挂起派发后以新连接核对 `Unknown/Skipped`、尝试下一轮仍不重发。延迟约束触发器在真实 PostgreSQL 提交时拒绝其中一路结果，验证三路均仍为初始值且目录可读；再次调用不重发。

未复现「服务端已提交但客户端失联未获确认」的物理网络故障；延迟约束触发器模拟的是数据库明确拒绝提交，不充当该故障证据。新连接模拟任务重启后的审计读取，未杀外部生产进程。独立 Review、双仓正式文档签收、预生产演练及真实启用另行验收；未运行整个工作区测试套件。
