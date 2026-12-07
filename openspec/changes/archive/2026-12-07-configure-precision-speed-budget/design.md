# Design

## Context

候选投影（`catalog/publication_gate.rs`）下发的 `budget` 是客户端的测速上限。桥接作业（`tasks/precision_speed_catalog_bridge.rs` → `catalog/bridge.rs::publish_catalog`）把它写进每个节点的端点事实 `payload_limits`，HTTP 进程只读这份事实，健康作业也用它做测量与自检。改动前这个值来自 `bridge.rs` 的 `DEFAULT_BUDGET` 常量，读侧再用 `Budget::limited_by_product()` 按 6000ms 与 `WIFI_PAYLOAD_MAX = 12_681_216` 字节二次裁剪。

用户裁定（2026-12-03）：上行、下行各测速 10 秒，或下行流量超过 1 GiB、上行流量超过 100 MiB 就结束测速；同时要求预算可配置。原话补充：「现在测速速度多数在 30m/s 以上，12m 一定测不出实际速度。禁止兼容设计。」

## Goals / Non-Goals

**Goals:**

- 预算只有一个来源（配置），读侧不再有第二套上限。
- 缺省配置就是用户裁定的规则，不改配置也能用。
- 越界配置在启动预检就失败，而不是被悄悄收窄。
- 客户端可观察的结束语义明确：时间先到与流量先到都是正常结束，都要产出读数。

**Non-Goals:**

- 不改 `selectionMaxMs`（默认 1200，上限 2000）与 `selectionMaxRequests`（固定 1）。
- 不把选择预算做成配置。
- 不为旧值保留分支或开关。
- 不改健康证据 TTL、名额轮换与失败关闭策略。
- 不在 Hub 侧采集或上报速度读数（读数由客户端测量后上报）。

## Decisions

- **配置放在 `settings.products.precision_speed.budget`。** 与 `catalog`、`health`、`results` 同级，由 `startup::BudgetSettings` 严格解析（`deny_unknown_fields`）。桥接作业本来就通过 `app::precision_speed_settings(&ctx.config)` 拿 `Startup`，预算随之成为 `Startup.budget`，不需要给任务新开一条配置通道；HTTP 启动与调度进程读同一份 YAML，因此不存在两套值。
- **只配四个方向上限，总量派生。** `total_max_bytes` 是下行与上行之和。单独配总量会和方向上限形成两套边界：健康测量按总量切分时会把上传目标悄悄削到剩余额度，正是「禁止兼容设计」要避免的两层表达。OpenAPI 仍输出 `totalMaxBytes`，值由两个方向相加得到；`budget.total_max_bytes` 作为配置键会被 `deny_unknown_fields` 拒绝。
- **越界值预检拒启，运行期不裁剪。** 删除 `limited_by_product()`。裁剪只能掩盖配置错误：同一件事由「配置值」和「产品上限」两层决定，运维改了配置却看不到实际生效值。改为在 `BudgetSettings::validated()` 里按契约上界（`DIRECTION_MAX_MS`、`DOWNLOAD_MAX_BYTES`、`UPLOAD_MAX_BYTES`）拒绝 0 与越界值，错误信息直接指出预算越界。运行期信任端点事实：它只能由这条写路径产生。
- **端点事实与计量的预算必须相等。** 读侧仍要求 `capacity.budget == endpoint_facts.payload_limits`（`publication_snapshot.rs`）。改预算后，旧端点事实与旧计量证据的预算不再相等，候选在健康作业重新测量前保持 `503`。这是期望行为：预算变了，旧证据不再代表新规则下的可用性。
- **健康探测用固定 64 KiB 载荷。** 健康作业只验证双向协议可用并写计量状态，不采集速度读数；把 1 GiB 当成每轮探测传输量会让每个节点每 30 分钟传上百 MB，慢节点还会因 10 秒到点被误判失败。探测载荷取 `min(64 KiB, 方向上限, 剩余总量)`，仍受预算约束，绝不超发。
- **schema 上界与配置上界同源。** utoipa 的 `maximum` 只接受字面量，因此 `Budget` 的 schema 属性写死数值，并用测试 `n04_schema_maxima_match_budget_contract` 把它们钉在 `DIRECTION_MAX_MS` 等常量上；配置预检用同一组常量。两处漂移会在测试阶段失败。

## 客户端可观察的行为

每个方向独立判定，两个正常结束条件谁先满足就停：

| 方向 | 时间先到（测满 10 秒） | 流量先到（达到方向上限） |
| --- | --- | --- |
| 下行 | 用 10 秒内实际读到的字节与耗时结算，产出 `DownloadEnd`，不标 `limited` | 读满 1 GiB 即停，产出 `DownloadEnd` 并标 `limited` |
| 上行 | 用 10 秒内实际发出的字节与耗时结算，产出 `UploadReceipt`，不标 `limited` | 发满 100 MiB 即停，产出 `UploadReceipt` 并标 `limited` |

`limited` 只表示「因达到字节上限提前结束」，与时间无关；时间到既不是 `limited`，也不是超时。只有该方向一个有效字节都没拿到才没有读数（失败）。`selectionMaxMs` 只覆盖延迟段的 `PING` 回显往返，不参与吞吐结束判定。

## Risks / Trade-offs

- **客户端未按新语义实现时会话变长**：旧客户端可能把 10 秒当成超时。缓解：`budget` 是响应字段，客户端按收到的值执行；小程序仓需同阶段对账（见任务的验收要求）。
- **改配置会让候选短暂 `503`**：端点事实的预算与旧计量证据失配，直到健康作业重测。缓解：这是有意的失败关闭；改预算后主动跑一次 `precision_speed_health_measure` 即可恢复。
- **配置写错会在启动期直接失败**：属预期，错误信息指向预算越界，不会静默收窄。
- **健康探测载荷固定 64 KiB**：只能证明双向可用，不能证明吞吐；吞吐读数本就由客户端测量与上报，不是健康作业的职责。

## Migration Plan

无数据迁移。改预算后旧端点事实与旧计量证据的预算不一致，候选在下一轮健康测量写入新证据前返回 `503`；不需要回填，也不保留旧值分支。回退只需还原配置值并重跑健康作业。
