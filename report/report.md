# W9 · 候选证据链的顺序约束从配置注释搬进代码

基线 `dev@712d12e`，作业分支 `awsl1414/w9-task-dependency-guards`，全部在 worktree 内完成，未触碰主工作树。

## 结论速览

| 项 | 结果 |
| --- | --- |
| 三个单环节作业的前置自查 | 桥接查「本轮可用的完整采集批次」，双栏查「当前代目录已 Fresh」，健康查「台账只缺健康/计量」；未就绪一律 `warn` + `Ok(())` |
| `config/scheduler.yaml` | 五个作业全部 `run_on_start: true`；删掉「不能四个都开」的注释，改为「每个作业自查前置」 |
| `precision_speed_evidence_chain` | 注释改为「启动时按序补齐 + 周期兜底」，不再声称自己是唯一能保证顺序的作业 |
| 判据唯一来源 | 复用 `EvidenceState::missing()`（读侧准入与 503 分因用的同一函数），只在 `health.rs` 里把字面量收成 `missing::*` 常量并加 `measurement_gap()` |
| 冷启动实测（真实调度进程，5 个子进程并发） | 三个下游作业各自跳过并成功退出；整轮只写出目录与端点事实，健康/计量 0 行（日志见第 3 节） |
| 新增测试 | 桥接无批次跳过、桥接过期批次跳过、健康目录未就绪跳过（带 `reason` 断言）、三个作业并发冷启动一条用例 |
| 验证 | `cargo fmt --check`、`clippy -D warnings`、`cargo test --workspace`（全部通过）、`cargo api-docs --check`、`make spec-check` 19/19 |

## 1. 三个作业各自的前置判据与依据

| 作业 | 前置判据 | 依据（为什么是这条） |
| --- | --- | --- |
| `precision_speed_catalog_bridge` | `precision_speed_web_job_heads` 有当前行，且该批次 `observed_at_ms + CATALOG_TTL_MS > now` | heads 只在 `classification = 'complete'` 的批次落库时前进（`web_job/store.rs::record`），所以「有 head 行」就等于「有完整批次」；截止时间用的是桥接自己写发布事实时的同一个 `CATALOG_TTL_MS`，不另立「可用」定义 |
| `precision_speed_domain_sync` | `evidence_state().catalog == StreamState::Fresh` | 双栏写入以当前目录为对账基准（`sync_app` 拿到 `current_catalog` 才写），目录没推进时先写就是孤立双栏；`StreamState` 是发布事实自己的「当前代且未过期」口径 |
| `precision_speed_health_measure` | `EvidenceState::measurement_gap()` 为 `None`，即 `missing()` 为 `None`／`health`／`metering` | 与读侧准入、候选 503 分因、证据链兜底共用一个函数；只缺健康与计量说明上游（目录 → 双栏 → 端点事实）已就绪，那正是本作业要写的东西 |

跳过事件与原因闭集（`reason` 全是常量字面量，不拼动态字符串）：

| 事件 | `reason` 取值 | 位置 |
| --- | --- | --- |
| `bridge_skipped` | `no_complete_batch`、`batch_expired` | `src/tasks/precision_speed_catalog_bridge.rs` 的 `skip_reason` |
| `domain_sync_skipped` | 原有 `no_bound_app`、`not_enabled`，新增 `catalog_not_current` | `src/tasks/precision_speed_domain_sync.rs` 的 `skip_reason` |
| `health_measure_skipped` | 原有 `no_nodes`（info），新增台账缺的那一环：`catalog`／`domains`／`endpoint_facts` | 取值来自 `health::missing::*`，与证据链兜底的 `reason` 同源 |

`health.rs` 里新增的唯一判据代码：

```rust
/// 健康测量作业的前置缺口：上游（目录、双栏、端点事实）缺的第一环。
/// 只缺健康或计量说明前置都已就绪——那正是本作业要写的东西，所以返回 `None`。
pub(crate) fn measurement_gap(&self) -> Option<&'static str> {
    self.missing().filter(|gap| !missing::OWN.contains(gap))
}
```

桥接的前置检查只读 `observed_at_ms`，不解码成员名单：

- 判据不需要成员；解码失败（账本里某批内容坏了）不属于「前置未就绪」，被当作跳过会把数据损坏掩盖成正常状态。
- 采集时间非正（`observed_at_ms < 0`）仍按 `StoreError::Inconsistent` 报错，与写入口径一致。

## 2. 行为变化（读这份代码的人需要知道的）

- **跳过不等于失败**：冷启动、上一轮刚失败、手工触发任意单环节作业，都属于「还没轮到」，用 `warn` + `Ok(())`。调度视角只会看到一个退出码 0，跳过原因只能从日志里看（见第 4 节的取舍）。
- **单环节作业的 `run_on_start` 不再影响正确性**：四个作业全部随进程启动，并发时没轮到的自己退出；启动时真正把整条链一次补齐的是证据链作业（它在同一进程内按序调用四段实现，任一环节失败即停）。
- **双栏的既有跳过分支保留**：`no_bound_app`／`not_enabled` 不动，新增的目录检查排在它们之前（先用只读查询判断本轮有没有可对账的目录，再决定要不要建微信客户端）。
- **没有新增配置开关**：这是行为修正，不是可选特性；也没有「旧配置兼容分支」。

## 3. 冷启动并发实测

真实调度进程，`config/scheduler.local.yaml`（与仓库 `scheduler.yaml` 同内容，五个作业全 `run_on_start: true`），指向开发库里的独立 schema `w9_coldstart`（实测后 `DROP SCHEMA ... CASCADE`），应用是临时写入 `config/development.local.yaml` 的合成应用（实测后删除，未入 Git）。日志取自 `cargo loco -e development scheduler --config config/scheduler.local.yaml`。

启动瞬间（同一毫秒级窗口内五个子进程同时起跑）：

```text
16:51:51.308 INFO  task::precision_speed_domain_sync: task_started      domain=task::precision_speed_domain_sync
16:51:51.308 INFO  task::precision_speed_health_measure: task_started   domain=task::precision_speed_health_measure
16:51:51.308 INFO  task::precision_speed_evidence_chain: task_started   domain=task::precision_speed_evidence_chain
16:51:51.311 INFO  task::precision_speed_catalog_bridge: task_started   domain=task::precision_speed_catalog_bridge
16:51:51.312 INFO  task::precision_speed_web_job: task_started          domain=task::precision_speed_web_job
```

三个下游作业各自判定前置未就绪，记 `warn` 后成功退出（`elapsed_ms` 均 < 250ms）：

```text
16:51:51.465 WARN  health_measure_skipped app="w9-cold-start" reason="catalog"
16:51:51.465 INFO  health_measure_completed measured=0 failed=0 skipped=0
16:51:51.465 INFO  task_completed health_measure elapsed_ms=156
16:51:51.532 WARN  bridge_skipped reason="no_complete_batch"
16:51:51.532 INFO  task_completed catalog_bridge elapsed_ms=220
16:51:51.534 WARN  domain_sync_skipped app="w9-cold-start" reason="catalog_not_current"
16:51:51.534 INFO  task_completed domain_sync elapsed_ms=225
```

证据链作业看到同一个缺口（`gaps=["w9-cold-start:catalog"]`），在一个进程内按序补齐：

```text
16:51:51.482 INFO  evidence_chain_warmup gaps=["w9-cold-start:catalog"]
16:52:12.187 INFO  web_job_batch_done classification="complete" generation=1 reported=26 accepted=15 probed=15 handshake_ok=6
16:52:12.279 INFO  web_job_batch_done classification="complete" generation=2 reported=26 accepted=15 probed=15 handshake_ok=7
16:52:12.590 INFO  catalog_bridge_applied app="w9-cold-start" generation=2 members=15
16:52:12.758 WARN  integration::wechat: wechat_access_token_unavailable endpoint=...
16:52:12.758 INFO  domain_sync_unchanged outcome=no_token
16:52:12.772 WARN  health_measure_skipped app="w9-cold-start" reason="domains"
16:52:12.773 INFO  task_completed evidence_chain elapsed_ms=21464
```

两轮 `web_job_batch_done` 分别是 web_job 自己的启动进程（gen 1）和证据链的 `collect`（gen 2），两批都是 `complete`；桥接推进了 gen 2。

这轮跑完后库里的实际行数（`w9_coldstart` schema）：

| 表 | 行数 | 说明 |
| --- | --- | --- |
| `precision_speed_web_job_batches` | 2 | 两个完整批次 |
| `precision_speed_fact_heads` | 1 | 目录发布事实已推进 |
| `precision_speed_endpoint_facts` | 15 | 与目录成员数一致 |
| `precision_speed_node_health` | **0** | 双栏未推进，健康作业两次都跳过 |
| `precision_speed_node_metering` | **0** | 同上 |

即：启动窗口里没有任何健康证据被写出来（既没有「没写」，也没有「写完立即被作废」），弱证据链没被并发打乱。合成应用没有真实 AppID 凭证，双栏这一环如实失败并让健康测量跳过——这正是前置自查要表达的关系。

仓库内还有一条可重复的等价用例（不依赖外部接口）：`src/tasks/precision_speed_cold_start_tests.rs` 的 `concurrent_startup_skips_every_stage_that_is_not_ready`，在隔离 schema 上并发调用三个作业，断言三者都成功、三条跳过事件都带正确 `reason`、且三张证据表合计 0 行。

## 4. 为什么是「跳过」，不是「排队等待」或「返回 Err」

- **返回 Err**：前置未就绪是冷启动和上一轮失败的正常状态，不是故障。返回 Err 会让调度器把它记成失败（本项目 `logged!` 会打 `task_failed` 与 error 级日志），告警每天在重启窗口里响一次，真正的故障反而被噪声埋掉。
- **排队等待**（例如持有锁或 sleep 重试）：把顺序变成时序赌博。调度器给每个作业各起一个独立子进程，没有共享的排队器；在作业进程里 sleep 等上游，等于把「上游会不会在这段时间内成功」写进超时值，而采集一轮实测 20 秒、双栏一次约 1 秒、健康一轮约 12 秒，冷启动时上游还可能是「这一轮采集失败」。等待只会把启动窗口拉长，并且仍然无法保证顺序。
- **跳过**：正确性只依赖状态，不依赖时序。上游没就绪时不做任何写入，等下一轮错峰或证据链兜底；上游就绪时行为与之前完全一致。
- **为什么不是「作业自己串起来」**：那会把四个可独立触发、独立排程的作业绑成一个，失去错峰排程与手工单跑的能力；证据链作业已经承担「按序补齐」这个角色。

## 5. 设计里发现的歧义

1. **「本轮可用的完整采集批次」是否包含新鲜度。** 任务文字只说「完整批次」，但账本 heads 只回答「最近一次完整批次是哪一批」，不回答「它还能不能用」：head 行在采集成功后就一直指向那一代，几个小时没跑也不会变。实测取第二种解释（`observed_at_ms + CATALOG_TTL_MS > now`），并把它与写入口径绑在同一个常量上。若只按「有 head 行」判断，长时间停机后的重启会把一批已过期的目录推进成当前代，`require_fresh` 会把它回滚成 `InvalidInput`（现有表现是一条 `catalog_bridge_rejected` warn），那不如直接说清是批次过期。
2. **桥接的前置检查是全局一次还是按应用一次。** 采集账本按来源（`speedtest.cn/nodes-api`）记账，不按应用分账，所以判据天然是全局的：一次查询决定本轮要不要桥接。这与「只处理已启用且绑定 `precision-speed` 的应用」并不冲突——没有绑定应用时连检查都不做（返回成功且不记事件，避免把部署配置问题说成数据问题）。
3. **健康测量的前置检查粒度。** `evidence_state` 是按应用的，因此检查放在循环里逐应用做；多应用时一个就绪、另一个没就绪，只跳过后者。任务文字写的是「开跑前」，若按整体一次判定，会让已就绪的应用陪跑错过一轮。
4. **跳过在调度视角是不可见的。** 作业返回 `Ok(())`，调度器只记「退出码 0」，`task_completed` 也照常打印。所以「未被掩盖」只能靠 `*_skipped` 这条 warn 事件；这也是为什么 `reason` 必须是闭集常量——告警规则按字面量聚合，而文案一漂规则就失效。
5. **`measurement_gap` 与 `missing()` 的边界。** `missing()` 顺序是 目录 → 双栏 → 端点事实 → 健康 → 计量，`None` 表示齐全。健康作业的判据必须接受 `None`（证据齐全时重测是正当的：健康作业的职责就是续期），所以它不能写成「`missing() == Some(health|metering)`」。这一点在 `health_tests.rs::evidence_state_names_the_first_missing_stage` 里补了断言。
6. **永不作废的角落**：跳过只减少写入，不改变证据语义。`EvidenceState::missing()`、读侧准入、503 分因、证据链兜底仍然是同一份判据；作业侧没有第二套「就绪」定义。

## 6. 验证记录

```sh
timeout 120  cargo fmt --all -- --check                     # 通过
timeout 900  cargo clippy --workspace --all-targets --locked -- -D warnings   # 通过
timeout 2400 cargo test --workspace --locked --no-fail-fast -- \
  --skip fail_closed_without_current_qualified_evidence \
  --skip enabled_bad_settings_fail_closed \
  --skip rejects_bad_wire_before_dispatch                   # 全部通过，无 FAILED
timeout 300  cargo api-docs --check                         # 两份生成物已同步
timeout 300  make spec-check                                # 19 passed / 0 failed
```

新增/改动的用例：

| 用例 | 覆盖 |
| --- | --- |
| `tests/tasks/precision_speed_catalog_bridge.rs::skips_without_a_complete_batch_and_publishes_nothing` | 无完整批次：`bridge_skipped` + `reason=no_complete_batch`，返回成功，`precision_speed_fact_heads` 0 行 |
| `tests/tasks/precision_speed_catalog_bridge.rs::skips_an_expired_batch_instead_of_publishing_it` | 过期批次：`reason=batch_expired`，不推进成当前代 |
| `tests/tasks/precision_speed_health_measure.rs::registered_task_is_idle_by_default_and_rejects_arguments` | 目录未就绪：`health_measure_skipped` + `reason=catalog`，健康与计量 0 行 |
| `src/tasks/precision_speed_cold_start_tests.rs::concurrent_startup_skips_every_stage_that_is_not_ready` | 三作业并发冷启动：全部成功、三条跳过事件、证据表合计 0 行 |
| `src/tasks/precision_speed_catalog_bridge.rs::tests::batch_freshness_follows_the_catalog_ttl` | 批次新鲜度的边界（含时钟偏快） |
| `src/miniapps/precision_speed/catalog/health_tests.rs::evidence_state_names_the_first_missing_stage`（扩充） | `measurement_gap()` 在「缺目录」时为 `Some(catalog)`、在「只缺健康」时为 `None` |
| `tests/requests/precision_speed_candidates_cli.rs`（改断言） | `--list` 里五个作业都 `run_on_start: true`（原断言要求四个为 `false`） |

`cargo test` 里被 `--skip` 的三条是任务声明的既存失败，未修。

## 7. 剩余不一致（超出本次可写路径，未改）

以下文件仍在描述旧行为，本次未改（不在任务的「可写路径」白名单里），建议后续单独收口：

| 文件 | 行 | 现状 |
| --- | --- | --- |
| `docs/wiki/configuration.md` | 113 | 「只有证据链带 `run_on_start`，四个单环节作业按错峰排程各自执行」 |
| `docs/miniapps/precision-speed/catalog.md` | 14、18 | 「启动预热集中在一个带 `run_on_start` 的作业上」「`run_on_start: true`（cron 为年度占位）」——其中 cron 早已不是年度占位 |
| `docs/miniapps/precision-speed/integration-status.md` | 48 | 「四个单环节作业都不带 `run_on_start`，启动预热由 `precision_speed_evidence_chain` 负责」 |

## 8. 本机残留（都已清理）

- `config/scheduler.local.yaml`：按任务要求与 `config/scheduler.yaml` 同步（`.gitignore` 已忽略 `**/config/*.local.yaml`，不入库）。
- `config/development.local.yaml`：实测用的合成应用，已删除。
- 开发库 schema `w9_coldstart`：已 `DROP SCHEMA ... CASCADE`。
- 仓库内的指标库 `report/report.md` 由本文件覆盖（上一份 W8b 报告保留在 `af6a457`）。
