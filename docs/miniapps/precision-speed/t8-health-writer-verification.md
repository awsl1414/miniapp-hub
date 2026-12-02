# T8：Hub 健康与计量写入作业验收

工作树 `t8-health-writer`，基线 `dev@53eeafa`。本页记录 2026-12-02 的交付范围、证据表列映射和自测命令与输出。所有测量用例只连接本机回环 TLS/WSS 替身和本机独享 PostgreSQL，**没有访问公网节点，也没有伪造任何真实吞吐数字**。

## 一、交付范围

| 项 | 位置 |
| --- | --- |
| 测量与写证据模块 | `src/miniapps/precision_speed/catalog/health.rs` |
| 任务入口 | `src/tasks/precision_speed_health_measure.rs`（任务名 `precision_speed_health_measure`） |
| 注册 | `src/app.rs` `register_tasks` |
| 调度 | `config/scheduler.yaml`，`run_on_start: false` |
| 产品设置 | `config/development.yaml`、`config/production.yaml` 的 `settings.products.precision_speed.health` |
| 读侧清零口 | `src/miniapps/precision_speed/catalog/publication_snapshot.rs` `clear_node_evidence` |
| 单元与环回用例 | `src/miniapps/precision_speed/catalog/health_tests.rs` |
| 任务注册用例 | `tests/tasks/precision_speed_health_measure.rs` |
| 调度列表断言 | `tests/requests/precision_speed_candidates_cli.rs` |
| 夹具证书 | `tests/fixtures/precision_speed/health/{ca,server,server.key}.der` |

任务曾用旧名 `precision_speed_health` 被否决：该名字是已退役任务，`tests/requests/precision_speed_candidates_cli.rs` 断言它必须缺席。新名字不复用旧语义，也不与旧操作步骤混淆。

## 二、测量协议（按 T5 实测）

| 测量 | 请求 | 成功判据 |
| --- | --- | --- |
| 延迟 | `wss://<host>:<port>/ws`，`PING <ts>` 文本帧 | 101 且 `Sec-WebSocket-Accept` = `SHA1(key+GUID)` 的 base64；回显字节与发送完全一致 |
| 下载 | `GET https://<host>:<port>/download?size=N&r=<rand>` | 200，`Content-Length ≥ N`，实际读到 `N` 字节；`N` 取下载目标 |
| 上传 | `POST https://<host>:<port>/upload?r=<rand>`，正文随机字节 | 200，回执匹配 `upload size:<N>` 且 `N` 等于发送字节 |

八字节 `download` 标记（无 `size` 或非法 `size`）因小于目标字节数直接判失败；`upload size:-1`、回执不符、非 200、超时都判失败。计时用单调时钟，四舍五入到毫秒并至少为 1ms；超过额度毫秒即失败。

## 三、预算

> **T79 更新**：下发给客户端的测速预算改为可配置（`settings.products.precision_speed.budget`），默认每方向「10 秒或流量上限，先到先停」：时长上限各 10000ms，下行 1 GiB、上行 100 MiB，总量为两者之和。本节的 1024/1024/1536 是用例额度，仍是有效的回环证据；产品上限不再是 6000ms 与 12,681,216 字节。

- 单方向时长：`download_max_ms`、`upload_max_ms`，默认各 10000ms（配置上界也是 10000）；延迟用 `selection_max_ms`（默认 1200ms，≤2000ms）。
- 字节：先 `download = min(download_max_bytes, 64 KiB, total_max_bytes - 1)`，再 `upload = min(upload_max_bytes, 64 KiB, total_max_bytes - download)`；两者都 ≥1。健康探测载荷固定 64 KiB，不按客户端预算（1 GiB／100 MiB）传输。
- 计量记录写回端点事实的**原值** `payload_limits`（读侧要求 `capacity.budget == endpoint_facts.payload_limits`），测量时使用同一份额度，读侧不再裁剪。
- 用例把额度设为 1024 / 1024 / 1536，替身观测到的下载 1024 字节、上传 512 字节与计划一致，没有超发。

## 四、证据表列映射

迁移 `m20261202_010000_precision_speed_publication_evidence` 定义三张表（`evidence jsonb` 由 Rust 强类型校验）。健康作业只写后两张，端点事实由桥接维护：

| 表 | 键列 | 写入内容 |
| --- | --- | --- |
| `precision_speed_node_health` | `(app_id, member_key)` | `HealthRecord { binding, expiresAtMs, currentRound, completion }` |
| `precision_speed_node_metering` | `(app_id, member_key)` | `MeteringRecord { binding, budget, state, expiresAtMs }` |

`HealthRecord.completion` 是 `Completion`：`binding`（`MeasurementBinding`，`snake_case`）、`round`、`completedAtMs`、`downloadEnd { round, effectiveBytes, elapsedMs }`、`uploadEndReceipt { ackRound, serverReceivedBytes, elapsedMs }`、`consumedPayload { downloadBytes, uploadBytes }`。读侧 `DatabaseEvidence` 从 `precision_speed_endpoint_facts` 重新计算指纹并核对代次，因此健康记录必须与当前端点事实同代。失败关闭用 SQL 按 `evidence->'binding'->>'endpoint_revision' = $3` 删除；该列名是 `snake_case`，写错会让删除静默不生效（见第六节）。

截止时间取 `now + ttl_ms` 与目录、双栏、端点事实截止的最小值，读侧要求严格大于当前时刻。

T14 追加了迁移 `m20261202_020000_precision_speed_health_attempts`，只新建调度辅助表 `precision_speed_health_attempts`（每节点最近一次尝试时间与结果），用于名额轮换；它不进入候选投影，健康与计量证据仍只来自上面两张表。详见 [T14 节点选择轮换验收](t14-health-selection-verification.md)。

## 五、失败即不写健康

| 情形 | 行为 |
| --- | --- |
| 延迟握手失败、回显不符、超时 | `Attempt::Failed("latency")`，删除同代旧健康与计量 |
| 下载八字节标记、非 200、截断、超时长 | `Failed("download")`，不上传、删除旧证据 |
| 上传 `-1`、回执不符、非 200、超时长 | `Failed("upload")`，删除旧证据 |
| 写前 `Completion::is_valid` 不通过 | 不写新证据并删除旧证据 |
| 无当前目录 / 双栏 / 端点事实 | 不建立网络客户端、不外呼，`skipped` 计数 |

## 六、自测命令与输出

测试库为本机独享回环 PostgreSQL 18.7（端口 5432，库 `miniapp_hub_test`，角色 `miniapp_hub_test_runner`）；运行者只在本机设置 `TEST_DATABASE_URL`，本页不记录其密码。

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo api-docs --check
```

三项均通过（`cargo api-docs --check` 输出「docs/api/openapi.json 已同步」「docs/api/openapi-service.json 已同步」）。本任务不修改任何 HTTP 契约，OpenAPI 无字段变化。

```sh
TEST_DATABASE_URL=... cargo test --lib --locked miniapps::precision_speed::catalog -- --test-threads=1
```

`test result: ok. 49 passed; 0 failed`，含 9 项健康用例：

- `measured_node_becomes_readable_evidence_and_a_200_candidate`：替身测量 → 写健康/计量 → `DatabaseEvidence` 读回 → 投影为可下发候选。
- `download_marker_failure_writes_no_health_and_clears_stale_rows`：先写旧证据，八字节标记测量失败后两表清零。
- `upload_receipt_mismatch_never_constructs_completion`：`-1` 与少一字节两种回执都不写证据。
- `no_endpoint_facts_means_no_probe_and_no_connection`：删除端点事实后计划为空，替身零连接。
- `plan_caps_nodes_at_the_configured_maximum`、`payload_targets_leave_room_for_both_directions`、`prober_reports_each_protocol_failure`、`masked_frame_roundtrips_and_marker_is_rejected`、`websocket_accept_matches_rfc_example`。

```sh
TEST_DATABASE_URL=... cargo test --test mod --locked tasks::precision_speed_health_measure
```

`test result: ok. 2 passed; 0 failed`：任务注册、拒绝参数、空目录任务成功返回且不外呼；旧名 `precision_speed_health` 不在任务表。

### 全工作区结果与既有失败

```sh
TEST_DATABASE_URL=... cargo test --workspace --locked --no-fail-fast
```

`precision_speed_*` 集成目标结果：候选链路 16/16、发布事实 16/16、双栏缺失 18/18、迁移账本 18/18、结果路由 5/5 通过；快照 15/17，2 项失败见下。健康测量用例按单线程运行全部通过。

两类失败与本任务无关，均可在基线上复现：

1. **既有 PG 并发上限**：`cargo test --lib` 并行跑 300+ 个各自建 schema 的用例时，PostgreSQL 报 `53200 out of shared memory`（提示提高 `max_locks_per_transaction`），成批用例失败；改成 `--test-threads=1` 后同一批 49 项全绿。这是本机测试实例资源上限，不是代码回归。
2. **既有快照与媒体用例**：`precision_speed_publication_snapshot` 的 `fail_closed_without_current_qualified_evidence`、`old_view_never_joins_new_publication_or_revocation`，以及媒体上传 `p2_real_upload_review_projection_and_release`（`408 ≠ 202`）在干净基线上同样失败，与 T8 无关。快照用例失败在 `project(...).unwrap()` 取到 `None`，运行基线时复现一致。

## 七、未完成项与真实节点启用条件

未完成：

- 真实公网节点、境内出口与 DNS、运营额度的实测；本任务按任务红线**不声称**任何真实吞吐证据。
- 微信 `getDomainInfo` 双栏读取已由 T9 接入（`precision_speed_domain_sync`，默认关闭），但真实 AppID 未启用前双栏仍缺失，候选仍 `503`；见 [T9 双栏同步验收](t9-domain-sync-verification.md)。
- 生产启用、调度实际触发与 Linux 进程监管验收未做。

真实节点启用条件：

1. 目录采集与桥接已产出当前代端点事实，且微信双栏已写入。
2. 应用与 PostgreSQL 时钟同步；节点协议仍为 T5 所测的 `ver=2`（否则需重新调研并升 `adapter_id`）。
3. 单实例调度、独立出口与运营额度已确认，按需把 `config/scheduler.yaml` 的 `precision_speed_health_measure` 接入定时触发。
4. 先手动执行一次 `task precision_speed_health_measure`，核对日志中的 `measured/failed/skipped` 与两张证据表，再用同应用候选请求确认 `200`；异常时停止调度并按上表失败路径排查。
