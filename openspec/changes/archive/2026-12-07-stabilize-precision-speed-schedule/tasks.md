# Tasks

## 1. 修订号内容化

- [x] 1.1 `RecordedBatch::revision()` 改为只返回内容指纹，`generation` 退出修订号；补注释说明「同一概念只在一处表达」：代次管顺序、指纹管身份。
- [x] 1.2 确认 `stage()` / `publish()` 的同代判定、回退判定仍只用 `generation`，同内容重发不被判成回退。
- [x] 1.3 新增受控用例：同内容换代次重发 → 修订号不变、有效期前进；内容变化 → 修订号变。
- [x] 1.4 `publication_facts` 增加按流读取状态（缺失 / 过期 / 新鲜）的只读入口，供诊断与兜底检查复用。

## 2. 有效期不变量

- [x] 2.1 `health.rs` 定义健康作业周期常量与续期余量，注释里写清余量推导（一轮四段最坏耗时、抖动、一次漏跑）。
- [x] 2.2 `Settings::validated()` 校验 `ttl_ms > 周期 + 余量`，不满足即报错并给出要求的下限。
- [x] 2.3 `CATALOG_TTL_MS`、`DOMAIN_TTL_MS` 提到「周期 + 余量」以上并写推导注释。
- [x] 2.4 单测读 `config/scheduler.yaml`，断言健康作业 cron 的触发间隔等于周期常量。

## 3. 名额不足拒跑

- [x] 3.1 `health::plan()` 单独统计 `overflow`，`skipped` 只保留「无当前代端点事实」。
- [x] 3.2 健康任务在 `overflow > 0` 时以错误结束，日志给出 `members` / `max_nodes` / `overflow` 与被排除节点。
- [x] 3.3 用例覆盖「名额不足拒跑」与「名额足够时全部测量」。

## 4. 证据诊断与 503 分因

- [x] 4.1 `health::evidence_state` 只读汇总：目录/双栏状态、端点事实数、未过期健康与计量证据数、最早截止。
- [x] 4.2 候选读取路径在不可用时按应用限频输出一条 `warn`，字段点名 `missing=catalog|domains|endpoint_facts|health|metering|none`。
- [x] 4.3 确认未改 `publication_gate.rs` 准入判据与 `publication_snapshot.rs`。

## 5. 周期性兜底

- [x] 5.1 `precision_speed_evidence_chain` 增加只读预检：证据齐全且不临近过期则跳过。
- [x] 5.2 `config/scheduler.yaml` 把链式作业从年度占位改为每 10 分钟的错峰排程，保留 `run_on_start`。
- [x] 5.3 用例覆盖「稳态跳过不发请求」与「缺口时按序补齐」。

## 6. 配置与文档

- [x] 6.1 更新 `config/development.yaml`、`config/production.yaml` 的健康注释与默认值口径。
- [x] 6.2 更新 `config/configuration-reference.yaml`：健康不变量、目录/双栏 TTL、四段相位与链式兜底。
- [x] 6.3 `docs/wiki/` 增加「四段作业的相位关系与 TTL 依据」，说明为什么不能只缩短周期。

## 7. 验收

- [x] 7.1 `cargo fmt --all -- --check`
- [x] 7.2 `cargo clippy --workspace --all-targets --locked -- -D warnings`
- [x] 7.3 `cargo test --workspace`
- [x] 7.4 `cargo api-docs --check`
- [x] 7.5 `openspec validate --all --strict`
- [x] 7.6 固定相位模拟两轮（≥60 分钟窗口），核对候选无 503 空窗；提供可复现脚本与观察记录。

## 8. 验证记录

- 修订号内容化：`publication_facts_tests` 的 `revision_is_content_addressed_across_generations`、`revision_changes_with_content`、`domain_revision_is_content_addressed`。
- 不变量：`health_tests` 的 `ttl_must_exceed_one_period_plus_margin`；排程漂移：`scheduler_matches_the_health_period_constant`（读真实 `config/scheduler.yaml`）。
- 名额拒跑：`plan_reports_nodes_left_out_by_max_nodes`；任务层拒跑由 `cargo test --test mod` 的健康任务用例覆盖任务注册与空计划路径。
- 双栏续期不换修订号：`domain_sync_tests` 的 `unchanged_content_renews_without_changing_revision`、`changed_content_advances_revision`。
- 稳态不空窗（固定相位模拟两轮）：`chain_tests` 的 `republishing_identical_rounds_keeps_candidates_available`。已确认在旧修订号语义下该用例失败（临时还原 `revision()` 后运行），修复后通过。
- 503 分因：`health_tests` 的 `evidence_state_names_the_first_missing_stage` 覆盖诊断口径；候选路径的分因日志在 `candidates.rs`（按应用限频）。
- 全套：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`、`cargo test --workspace --locked`（33 个测试二进制全部 ok，隔离回环 PostgreSQL 18）、`openspec validate --all --strict`（39 项全通过）。
- 调度清单：`cargo loco --environment development scheduler --config config/scheduler.yaml --list`，`run_on_start` 仍只有 `precision_speed_evidence_chain`。
- **未做**：≥60 分钟真实调度长跑观察。本工位没有可用微信凭证，`domain_sync` 无法产生真实双栏，候选在真实链路上必然 `503`；观察改成数据层固定相位两轮模拟与 `docs/wiki/precision-speed.md` 里的可复现采样脚本，需在有真实 AppID 的环境补做。
