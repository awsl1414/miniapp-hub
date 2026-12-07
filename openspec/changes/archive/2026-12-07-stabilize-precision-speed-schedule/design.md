# Design

## 1. 修订号只由内容决定

`precision_speed_fact_batches` 里每批都记 `generation`、`batch_id`、内容指纹与有效期。修订号原本是 `{generation}-{指纹}`，而 `generation` 每轮必涨，所以「同一份内容」每轮都得到一个新身份。

改为：

```text
revision = hex(sha256(payload))
```

`generation` 仍然单调递增，继续承担它真正该承担的两件事：`stage()` 的推进顺序判定（`current > batch.generation` 即 `Superseded`，`current != expected_generation` 即回退）与批次定位。修订号不再参与顺序判定。

这样同内容重发时：

- 目录/双栏批次仍然落库并续期（有效期必须前进，否则证据到期）；
- 修订号不变，于是健康证据的 `MeasurementBinding { catalog_revision, domain_revision }` 仍与当前事实相等；
- 端点事实按修订号登记，重写是幂等的 upsert，不产生孤儿行。

内容真的变了（节点地址、双栏栏目）时指纹变、修订号变，健康证据如设计那样作废，并在同一轮的 `:02` 健康测量重建。这一点不能省：新端点没有测量过就不能下发。

`snapshotVersion` 因此变成「目录内容版本」。客户端只用它在同一轮内绑定读数（`candidate-measurement.ts` 校验 `fact.snapshotVersion === identity.snapshotVersion`），响应带 `no-store`，没有以它作失效键的缓存，所以同内容轮次不变化正是想要的语义。

## 2. 有效期不变量

周期与余量都以代码常量表达，并在启动预检校验：

```text
覆盖轮数 rounds = ceil(可测节点数 / max_nodes)
不变量：ttl_ms > rounds × HEALTH_PERIOD_MS + RENEWAL_MARGIN_MS
```

`max_nodes` 不足目录规模时任务拒跑（见 §3），因此稳态 `rounds = 1`，校验可以在不知道目录规模时做：`ttl_ms > HEALTH_PERIOD_MS + RENEWAL_MARGIN_MS`。目录规模在运行时另作一次硬校验。

`HEALTH_PERIOD_MS` 是健康作业的排程周期（30 分钟）。它必须与 `config/scheduler.yaml` 的 cron 一致，因此加一条单测直接读该文件：解析 `precision_speed_health_measure` 的 `schedule`，断言相邻触发点的间隔等于常量。排程改了而常量没改时测试失败，避免两处口径漂移。

`RENEWAL_MARGIN_MS` 的推导（写进注释，不只给数字）：

- 一轮四段作业实测约 40 秒；单段最慢的是健康测量（15 个节点、4 路并发、单节点三个 4 秒超时上限）。
- 余量必须覆盖「一轮四段最坏耗时 + 调度抖动 + 一轮漏跑」中的前两项，并让一次漏跑仍然落在有效期内：
  `RENEWAL_MARGIN_MS = 10 分钟`（≈ 15 倍实测轮次耗时，且是周期 30 分钟的三分之一）。

目录与双栏 TTL 用同一口径：`周期 + 余量 = 40 分钟` 是下限，取 60 分钟与健康 TTL 同值，等于「容忍连续一轮失败」——某一轮采集、桥接或双栏读取失败，证据在下一轮写入前仍然有效，候选不出现空窗。

禁止把 TTL 设为无限或关掉健康校验：健康证据的意义就是会过期，下面的校验只收紧不放松。

## 3. 名额不足拒跑

`health::plan()` 把「超出 `max_nodes` 的节点数」单独记进 `Plan::overflow`（不再混进 `skipped`；`skipped` 只表示成员本身没有当前代端点事实、无法测量）。任务层看到 `overflow > 0` 就以错误结束，日志给出 `members`、`max_nodes`、`overflow` 三个字段，并列出被排除的节点 ID。选择错误而不是静默跳过：目录规模超过名额时，「有节点永远轮不到」是配置错误，不是运行时噪声。

## 4. 周期性兜底

`precision_speed_evidence_chain` 改为每 10 分钟一次（`0 7,17,27,37,47,57 * * * *`，避开四段作业的 `:00`、`:00:30`、`:01`、`:02` 相位），保留 `run_on_start`。

每轮先做**只读**检查（`health::evidence_state`，逐应用）：

- 目录流、双栏流是否都存在且未过期；
- 当前目录代是否登记了端点事实；
- 是否存在未过期的健康证据与计量证据；
- 最早截止时间是否进入 `REFRESH_LEAD_MS = 15 分钟` 的预警窗口。

全部满足且不临近过期时记录 `evidence_chain_skipped` 并直接返回，不建外部客户端、不发任何请求。否则按序跑完四段。

稳态下四个错峰作业每轮都续期，最早截止总在 45 分钟以外，链式兜底不触发；一旦某个作业失败，最迟 10 分钟后的检查就会发现截止进入预警窗口或证据缺失，并在到期前补齐。检查只读近似的证据齐全度，不复制读侧准入判据（准入仍由规格 A 的读视图决定）。

## 5. 503 分因

`CandidateError::Unavailable` 保留对外语义（503），但候选读取路径在判定不可用后调用 `health::evidence_state` 做一次只读诊断，输出一条 `warn`：

| 原因字段 | 含义 |
| --- | --- |
| `missing=catalog` | 目录流缺失或已过期 |
| `missing=domains` | 双栏流缺失或已过期 |
| `missing=endpoint_facts` | 当前目录代没有端点事实 |
| `missing=health` | 没有未过期的健康证据 |
| `missing=metering` | 没有未过期的计量证据 |
| `missing=none` | 证据都在，读侧准入仍有别的拒因（如适配器未登记、requestdomain 不覆盖） |

诊断按应用限频（同一应用 30 秒内只打一条），避免持续 503 时刷屏；每次诊断附 `candidates` 与 `blocked` 计数。诊断不参与准入判断，也不重复门禁规则：它回答「台账里缺什么」，不回答「能不能下发」。

真正的行级准入归因需要读视图内部信息，等规格 A 合入后另派补齐；本变更只在 `candidates.rs` 与 `health.rs` 内做，不碰 `publication_gate.rs`、`publication_snapshot.rs`。

## 6. 被否决的方案

- **只调 TTL / 只缩短周期。** 90 秒空窗来自修订号变化让证据作废，与 TTL 无关；把周期缩到 10 分钟只会让作废更频繁，并把采集与测量成本翻三倍。
- **跳过「内容未变」的发布。** 不发布就不续期，双栏与目录会在 TTL 到期时整体失效，空窗变成周期性一整段。续期与内容身份必须解耦，这正是修订号去代数化要解决的问题。
- **健康证据绑定端点指纹、不绑目录修订号。** 方向正确但属读侧准入（规格 A），本变更不越界。
- **把 TTL 设成无限。** 直接违反授权边界：健康证据必须过期。
