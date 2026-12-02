# T63 健康检查：失败原因分段 + 握手移出选择预算

基线 Hub `dev`（含 `ca5ae8c`），工作树 `t63-health-budget`。依据 `.git/preserved-reports/t60-health-latency/t60-health-latency-report.md` 的建议 9.1 与 9.2。两项改动都在 `src/miniapps/precision_speed/catalog/health.rs` 的延迟段内，未触碰协议、候选契约与「失败关闭」。

## 一、改动位置

| 改动 | 文件:行 | 内容 |
| --- | --- | --- |
| 失败原因载荷类型 | `src/miniapps/precision_speed/catalog/health.rs:132` | `type Failure = &'static str`，保留 `Attempt::Failed(&'static str)` 载荷，不引入新枚举 |
| 握手超时归入 `connect_timeout` | `health.rs:624-648`（`dial()`） | 去掉 `dial()` 内只包 `tls.connect` 的局部 `timeout`；整个「TCP 连接 + TLS 握手」共用一份 `timeout(self.connect_timeout, …)`，超时或错误一律 `latency-tls` |
| 升级段用 `connect_timeout` | `health.rs:665-683` | 写升级请求 + 读响应头由 `timeout(self.connect_timeout, …)` 限制；非 101 或超时 → `latency-upgrade`，`Sec-WebSocket-Accept` 不符 → `latency-accept` |
| 选择预算只覆盖 PING | `health.rs:684-697` | `timeout(Duration::from_millis(budget.selection_max_ms), …)` 只包掩码帧写出与回显校验；不符或超时 → `latency-echo` |
| 原因透传 | `health.rs:806-810`（`measure()`） | `match self.latency(..)`，`Err(reason) => Attempt::Failed(reason)`，不再统一返回 `"latency"` |
| 模块文档 | `health.rs:9-13` | 说明四段失败原因分开记录 |
| 回环替身 | `health_tests.rs:252-280`（`Ws` 枚举、`Service.handshake`/`echo`）、`:319`、`:344-378`、`:613` | 支持握手延迟、回显延迟与四种协议偏差 |
| 新用例 | `health_tests.rs:1084`、`:1106`、`:1123` | 见第四节 |
| wiki 口径 | `docs/wiki/precision-speed.md:124`、`:279`、`:285-286` | 索引表失败列、`reason` 清单、`503` 排查口径 |

## 二、新的失败原因字符串清单

`precision_speed_health_failed` 日志的 `reason` 字段现在取以下稳定值：

| `reason` | 阶段 | 触发条件 | 超时来源 |
| --- | --- | --- | --- |
| `budget` | 测量前 | 预算不足以拆分下载/上传目标字节 | — |
| `latency-tls` | 连接 + TLS 握手 | TCP 连接失败、TLS 握手失败、证书/主机名校验失败、握手超时 | `health.timeout_ms`（默认 4000ms） |
| `latency-upgrade` | WS 升级 | 请求写出失败、响应头非 101、响应头畸形、升级超时或连接被关 | `health.timeout_ms` |
| `latency-accept` | 升级校验 | `Sec-WebSocket-Accept` 不等于 `base64(sha1(key + GUID))` | 同上（在升级响应内判定） |
| `latency-echo` | PING 回显 | 帧写出失败、`opcode != 1`、回显字节与 `PING <ts>\n` 不一致、回显超时 | 端点事实 `selectionMaxMs`（默认 1200ms，上限 2000ms） |
| `download` | 下载 | 非 200、`Content-Length` 小于目标、截断、8 字节存活标记、超预算时长 | `download_max_ms` |
| `upload` | 上传 | 非 200、回执 `-1`、回执与发送字节不符、超预算时长 | `upload_max_ms` |

原 `latency` 取值已不存在；`docs/miniapps/precision-speed/t8-health-writer-verification.md:58` 仍写着 `Attempt::Failed("latency")`，该文件不在本任务的可写路径内，需文档归口人后续对齐。

## 三、两段时间预算的分界

- **分界点**：`health.rs:684`。分界之前（连接、TLS 握手、`GET … Upgrade` 往返与 `101`/`Accept` 校验）全部只用 `self.connect_timeout`，即 `settings.products.precision_speed.health.timeout_ms`（`validated()` 限 1000–15000ms，默认 4000ms，`health.rs:56-80`）。
- **分界之后**：只有 `PING <ts>` 掩码文本帧的写出与回显读取受 `budget.selection_max_ms`（端点事实下发，`bridge.rs:111` 默认 1200ms，`publication_gate.rs:89` 收窄上限 2000ms）。
- `latency_ms` 的计时起点仍是 `PING` 帧写出之前（`health.rs:687`），因此记录值只含回显往返；它不落库，只进 `precision_speed_health_measured` 日志。
- 预算语义没有新增开关：两份额度本来就存在，改动只是让它们各自表达一件事——`timeout_ms` 管「能不能连上并升级」，`selectionMaxMs` 管「PING 往返够不够快」。

## 四、测试用例

新增三条，均在 `src/miniapps/precision_speed/catalog/health_tests.rs`，回环替身 + 独享 PostgreSQL：

1. `handshake_slower_than_the_selection_budget_still_measures`（`:1084`）：替身在 TLS 握手前 `sleep(1400ms)`，选择预算 `BUDGET.selection_max_ms = 1200`，连接额度给 5s。断言 `Attempt::Measured` 且 `evidence.latency_ms < 1200`（证明延迟值只含 PING 往返），并断言 PING 帧确实发出（`ws_frames == 1`）。
2. `echo_beyond_the_selection_budget_fails`（`:1106`）：替身收到 `PING` 后 `sleep(1400ms)` 再回显。断言 `Attempt::Failed("latency-echo")`。
3. `latency_failures_name_the_failing_stage`（`:1123`）：逐一断言四段归因——端口无监听 → `latency-tls`；`200` 而非 `101` → `latency-upgrade`；`101` 但 accept 用另一把 key → `latency-accept`；回显改成 `PONG 0\n` → `latency-echo`；收下升级请求不回应（连接额度 300ms）→ `latency-upgrade`。

**先失败后通过**（回归证据）：`git stash push src/miniapps/precision_speed/catalog/health.rs` 保留新用例、还原旧实现，三条全部 FAILED（旧实现的握手 1.4s 落在 1.2s 预算内 → 整体判失败；四段原因都塌成 `latency`）；`git stash pop` 后三条全部 ok。

## 五、OpenSpec 变更

变更名：`openspec/changes/separate-health-latency-budget-and-failure-stages/`（`proposal.md`、`design.md`、`specs/precision-speed-testing/spec.md`、`tasks.md`，`openspec validate --strict` 通过）。

规格增量摘要（`precision-speed-testing`，新增 Requirement「健康测量的延迟判据只覆盖 PING 往返」）：

- 延迟段 MUST 把「连接 + TLS 握手 + WS 升级」与「PING 回显」分开计时；前一段 MUST 只受 `health.timeout_ms` 限制且 MUST NOT 计入 `selectionMaxMs`。
- 失败原因 MUST 给出 `latency-tls`/`latency-upgrade`/`latency-accept`/`latency-echo`，MUST NOT 合并为单一原因。
- 任一段失败 MUST 仍按失败关闭删除该节点当前代的健康与计量。
- 验收场景：握手慢但回显快 → 通过；回显超预算 → `latency-echo` 失败；握手超 `timeout_ms` → `latency-tls` 失败（失败关闭不变）；四段失败可区分。

明确不做（沿用 T60 判定）：不放宽 `ttl_ms` 上限、不加 TLS 跳过校验开关、不改「失败即删证据」。

## 六、验证输出

一次性回环 PostgreSQL（`initdb` 新建实例，仅听 `127.0.0.1` 随机端口，库 `miniapp_hub_test` 由管理员所有，`miniapp_hub_test_runner` 非 owner、非超管、仅 `CONNECT, CREATE`，`public` schema 撤公共 `CREATE`；显式注入 `TEST_DATABASE_URL`，清空 `DATABASE_URL`/`REDIS_URL`/`PG*`）：

```sh
cargo fmt --all -- --check                                    # 通过
cargo clippy --workspace --all-targets --locked -- -D warnings # 通过，无 warning
cargo api-docs --check                                        # docs/api/openapi.json 已同步（未改动）
cargo test --workspace --locked --no-fail-fast                # exit 0，31 个测试目标，600 passed / 0 failed
```

定向：

```text
cargo test --locked --lib precision_speed::catalog::health
test result: ok. 17 passed; 0 failed   （新增 3 条全绿）
```

lib 全体：`367 passed; 0 failed; 7 ignored`。任务说明里提到的本机 PG 18 既有失败 `postgres_public_migration_reversible_and_rejects_dirty_rows` 在本轮新建的一次性实例上 **通过**（`/tmp/t63-tests.log:290`），未成为阻塞项。
