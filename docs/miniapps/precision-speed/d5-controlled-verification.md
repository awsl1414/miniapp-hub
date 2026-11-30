# D5：目录发现告警受控验收

## 范围与来源

- Hub 固定基线是 `dev@f024ee442cf089d88711bac5c6085c762e6838b8`；前端只读核对 `dev@fc3b7d77071c1aceab2bb24dc380f8c2d28c29c0`。前端、HTTP API、OpenAPI、用户行为和准入规则未变。
- 从 `ps-d2-domain-discovery-pg` 对照 `git diff HEAD --name-status` 和 `git ls-files --others --exclude-standard`，逐路径叠用目录、模型、迁移登记、D2 夹具与验收报告；另对照 D1 工位，两个投影文件逐字节一致。未新建或改号迁移，登记只作本地验证。
- 从 D3 候选原样应用 `config/scheduler.yaml`、`src/platform/settings.rs`、任务文件的跟踪差异，叠用专属测试。只在任务文件上继续接线；未复制整个配置文件或本机环境配置。未写来源工位或双仓主工作树。D3 原工位 `ps-d3-catalog-schedule` 已通过 Orca 移除；任务 `task_5e77caa0ce8a` 的独立候选差异与证据可从归档恢复。
- 对照 `ps-a1-catalog-contract` 的 `add-precision-speed-testing` 6.5 和 [D2 接缝](d2-verification.md)。本轮不改合同、不勾 6.5，不改通知平台、共享启动或新增开关。没有启动受管调度，没有真实通知、微信 DevTools、真机、真实 AppID 或生产发布。

## 接线与失败边界

任务通过 D3 的同一非阻塞文件槽运行发布、路由准备、认领与外送。默认关闭时整轮不启动；手工和调度都调用 `precision_speed_sync`，不会各建槽。正式任务的唯一联网调用仍是 `sync::sync`，通知路由注入固定为无，本切片不能发通知。

发布成功才准备显式路由；没有路由或路由准备失败时不认领。用本轮确认的 `head.revision` 调 D2，只消费 `Ok(Some(ClaimedBatch))`。旧目录 head、审计记录、补导和回退都不是外送入口。一次性端口只接固定来源 `speedtest-cn/CN.csv`、持久批次 ID、总数及按主机和有效端口排序后的前 16 项。宿主、端口来自 D2 已见账本，不传 URL、节点原文、消息模板或收件人。完整清单按批次 ID 内部核对；最终消息字节预算、路由快照和逐路状态归 D4。

发布或认领未确认则停止；外送端口失败也不修改已经提交的目录或认领，不查询历史补发。若已有待发项但无路由，后续成功发布并取得当日资格时可以合并，已经认领的不参与合并。已知拒绝、超时或未知结果不等于成功，也不恢复资格。

## 复验

按 [专库护栏](../../../tests/README.md) 新建且只授权一次性 PostgreSQL：`initdb` 创建空实例，`pg_ctl` 仅监听 `127.0.0.1` 的随机端口，Unix socket 放临时目录。仅测试登录角色在该库通过 SCRAM 访问 TCP；管理员经本机 socket 创建专库和角色、撤销公共角色的库权限及 `public` schema 的 `CREATE`，只向测试角色授予专库 `CONNECT, CREATE`。不读取开发连接，不使用 Redis；用 `TEST_DATABASE_URL` 显式注入一次性合成密码（勿输出 URI），清除 `DATABASE_URL`、`REDIS_URL` 及 `PG*` 环境变量。测试护栏会核对地址、角色无提升权限且非数据库 owner、连接池和随机 schema。测试与监控只服务本次隔离实例。

```sh
cargo fmt --all -- --check
cargo test --offline --locked --test precision_speed_catalog_alert_flow --test precision_speed_catalog_discovery --test precision_speed_catalog --test precision_speed_catalog_sync -- --test-threads=1
cargo test --offline --locked --lib miniapps::precision_speed::catalog -- --test-threads=1
cargo test --offline --locked --lib tasks::precision_speed_sync -- --test-threads=1
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
OPENSPEC_TELEMETRY=0 openspec validate --all --strict --no-interactive
CARGO_NET_OFFLINE=true cargo api-docs --check
git diff --exit-code HEAD -- docs/api/openapi.json
git diff --check
```

最终实测：PostgreSQL 17.12 使用 `127.0.0.1:62323`（PID 24680）；四个 D5 用例、四个 D2 集成用例、四个既有目录集成用例、23 个目录库测及六个 D3 任务库测通过。初跑既有健康文件锁用例 `timed_out_blocking_dns_keeps_all_four_permits_and_the_file_lock` 一次报 `WouldBlock`，最终串行复跑通过，未改其实现或测试。格式、严格 OpenSpec（15 项）、Clippy、OpenAPI 与差异格式检查通过。退出前 `verify_` schema 和测试角色连接均为 0；仅停止本轮实例，`pg_isready` 返回无响应，`lsof` 和 `ps` 未发现原监听或 PID，临时数据目录已删除。

两层证据不能混用：D2 原有库测用回环响应覆盖正式 HTTP 获取的固定仓库/提交/文件、错误处理、CAS 和失败时保留目录；D5 通过同一任务接缝注入发布器，它从回环读取合成引用和两列夹具，然后调用公开 `Catalog::publish_online` 在真实专库事务中发布。D5 并未把正式 HTTP 获取函数连到外送替身，也没有放开生产 URL。通知替身只在测试中记录模拟各路输入和状态，不调用真实渠道。

| D5 用例 | 核对内容 |
| --- | --- |
| `default_off_skips_publication_and_route_preparation` | 默认停用，上游、路由及认领路径不运行。 |
| `routes_merge_unclaimed_items_bound_payload_and_never_replay` | 静默基线；无路由仍发布但不认领；后启用合并新旧 23 键，端口只收到排序前 16 键和全量计数。模拟一路明确拒绝、一路未知、后续一路接受，各一次；无原始 URL，发布目录仍可供准入读取。重复及新连接、新替身不补发。 |
| `publish_rejection_and_claim_commit_failure_never_dispatch` | 延迟约束触发器在事务提交时拒绝发布或认领，端口零调用；无部分写入或借旧 head 认领。路由准备失败也不认领；排除合成故障后成功认领、发送一次，重复不发。 |
| `manual_and_schedule_share_slot_through_dispatch_cancellation` | 从调度配置识别同一任务，手工与调度先后顺序互换，竞争者在外送挂起时零调用；取消发生在替身实际尝试之前或模拟状态未知之后，已认领的批次均不补发。重启资格用新连接和新替身模拟；另由 D3 库测验证子进程退出释放文件槽。 |

## 停用、恢复与待合流

在本切片中，保持生产任务的空路由即可停止认领，不用停掉已有目录读取，也不删除账本或回退迁移。受控验证要模拟恢复时，先以无路由积存，再注入显式路由并完成一次新的成功发布；只会认领未尝试的项。未知结果应按批次 ID 核对持久审计，不自动重试或重置日限额。

D4 合入后需要把任务的空路由替换为平台显式路由准备，核对固定事件字段、排序和字节截断（包括省略数），验证禁用时不读秘密、逐路隔离、有界执行和未知结果的脱敏诊断。正式固定上游与平台端口同轮贯通、运行手册/Wiki 和独立监控演练仍待合流验证，生产启用另需授权。未复现「服务端已提交但客户端断连未获确认」；合成数据库提交拒绝只验证无确认时不外送，不代表已验证真实断连。未运行整个 workspace 测试套件。
