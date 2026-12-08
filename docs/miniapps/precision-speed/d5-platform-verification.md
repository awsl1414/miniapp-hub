# D5：平台通知正式接线候选验收

## 范围

基线为 Hub `dev@f024ee4` 和 [D5 受控切片](d5-controlled-verification.md)。前端仅核对 `dev@fc3b7d7`，HTTP API、准入和用户行为未变。按 D4 交接 `task_b9ac40530329` / `msg_ee75b3f1c450` 逐路径叠用 `src/platform/notifications/{catalog,mod,settings,templates,tests}.rs`、活动变更内的 `d4-verification.md` 和 `specs/server-notifications/spec.md`；核对差异和未跟踪文件，未改源工位。接线仅从平台候选移除 `dead_code` 预期，并为测试接入既有派发入口增加 `#[cfg(test)]` 转接；不开放生产注入。对照 A1 设计、规格和 6.5，保留 D2/D3 和共享迁移登记，不勾选 6.5，不写环境模板、运行手册、Wiki、B3 或平台认证。

## 正式入口与状态边界

- 手工、调度仍识别同一个 `precision_speed_sync` 任务；一次解析设置并持有同一文件槽直至本轮返回。只使用 `sync::sync` 确认本轮联网发布。用同一设置快照查找 `ops-catalog-discovery` 专路；关闭或缺路由均不认领、不进入秘密读取，也不回落到维护或试投路由。
- 只有 `Catalog::claim_discovery_batch` 本轮返回 `Ok(Some(ClaimedBatch))` 才传给正式平台事件。完整键仍由 PostgreSQL 账本保存；目录按 ASCII 主机、数值端口排序，使用平台的 `MAX_CATALOG_KEYS`（170）和 `min(total, 170)`，撤销受控切片的 16 项上限。只交封闭来源、正批次 ID、总数和域名端口前缀。实际正文裁剪、带省略数的模板和并发预算由 D4 处理。
- 逐路输出以持久批次 ID 和 UTC 日关联；只含渠道名和脱敏分类。可确认的状态原样保留，执行级失败且尚不可判定时，已选路为 `Unknown`、未选为 `Skipped`。失败退出不回滚发布、触发补发或重置日限额；`Accepted` 表示渠道接受，不是送达。输出不是持久逐路审计。进程在汇报前中断时，不能从无日志推定结果，也不能从账本恢复发送资格。

## 复验

使用 [数据库验证护栏](../../../tests/README.md)：新建 PostgreSQL 临时数据目录，仅监听 `127.0.0.1` 随机端口，专库为 `miniapp_hub_test`。管理员走临时 Unix socket 创建合成登录角色与 SCRAM 一次性密码；角色不拥有库、无提升权限，撤销公共库权限及 `public` 的 `CREATE`，仅授予角色专库 `CONNECT, CREATE`。清除开发 `DATABASE_URL`、`REDIS_URL` 和 `PG*`；只显式传入 `TEST_DATABASE_URL`，勿打印 URI。CLI 用例在专库随机隔离 schema 内把同一连接交给已清空环境的子进程，不连接 Redis。

```sh
cargo test --offline --locked --lib tasks::precision_speed_sync::platform_flow_tests -- --test-threads=1
cargo test --offline --locked --lib tasks::precision_speed_sync::discovery_alert -- --test-threads=1
cargo test --offline --locked --lib notifications -- --test-threads=1
cargo test --offline --locked --lib mailers::operations -- --test-threads=1
cargo test --offline --locked --test precision_speed_catalog_alert_flow --test notifications_ops -- --test-threads=1
cargo fmt --all -- --check
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
OPENSPEC_TELEMETRY=0 openspec validate --all --strict --no-interactive
CARGO_NET_OFFLINE=true cargo api-docs --check
git diff --exit-code HEAD -- docs/api/openapi.json
git diff --check
```

最终复跑：3 项任务联验、1 项执行级分类测试、33 项通知库测、7 项 SMTP 库测和 2 项 CLI 用例均通过。格式、Clippy、OpenAPI、差异格式及严格 OpenSpec（15 项）通过。最终专库 PostgreSQL 17.12 监听 `127.0.0.1:54087`（PID 69809）；运行前期的专库也已销毁。最终退出前剩余隔离 schema 与测试角色连接均为 0；停止后 `pg_isready` 无响应、`lsof` 无监听、`ps` 查不到原 PID，临时数据目录已删除。

证据分两层。真实 CLI 用例验证目录任务默认停用、双门开启而缺专路时通知检查失败，以及已有通知检查、试投和会话清理分支。成功及失败闭环从任务的同一编排入口注入回环 SHA/两列夹具读取器，经真实 PostgreSQL `publish_online`、D4 实际设置及路由、固定模板和 `DispatchRun`，只在本进程替换各渠道 future。已验 D2 的专属库测另覆盖固定上游 HTTP 获取和 CSV；本阶段不另跑 D2/D3 回归，也不称已经用正式 `sync::sync` 和真实供应商验证同一轮。

| 用例 | 断言 |
| --- | --- |
| `default_off_never_opens_upstream_or_dispatch` | 默认停用时上游和平台均未调用；CLI 另行核对默认设置。 |
| `ready_platform_dispatches_one_batch_with_sorted_prefix_and_no_retry` | 仅维护路由时留待发、未进派发秘密入口；补专路后合并 178 键；正文按主机再按数值端口取连续前缀，超过旧 16 项，省略计数正确且不含原始 URL。平台开始时可读已提交批次且同一槽仍持锁；三个本地替身各一次，拒绝与超时未知不影响其余一路接受，随后目录 head 和联网证据仍可读，重复或新连接不补发。 |
| `platform_not_called_when_publish_or_claim_commit_is_rejected` | 延迟约束触发器分别拒绝发布与认领提交，平台零调用；解除明确拒绝后由新的成功轮认领，三路各接受一次，重复零调用。 |
| `execution_error_leaves_only_selected_channels_unknown` | 无法确认的已选路归 `Unknown`，未选路仍为 `Skipped`。 |

## 未覆盖与后续窗口

D2 当前批次表只存 `id/source/claim_revision/claimed_at/utc_day`，没有逐路记录；持久状态必须另开共享迁移窗，验证派发前可核对的初始状态、结果原子记录、进程中断、结果写入失败和运营核对，不能靠日志或进程内缓存替代。尚未复现服务端提交成功而客户端失联未获确认，也没有运行生产渠道或受管调度；测试未设真实目标、AppID、设备或 DevTools。目录独立 Review、双仓文档签收、预生产受控演练与正式启用仍须独立授权和验收。止损时关闭目录事件独立路由门，保留目录及持久去重；恢复只处理尚未认领项，不回退迁移或重放旧批次。
