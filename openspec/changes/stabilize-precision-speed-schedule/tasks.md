# Tasks

## 1. 修订号内容化

- [ ] 1.1 `RecordedBatch::revision()` 改为只返回内容指纹，`generation` 退出修订号；补注释说明「同一概念只在一处表达」：代次管顺序、指纹管身份。
- [ ] 1.2 确认 `stage()` / `publish()` 的同代判定、回退判定仍只用 `generation`，同内容重发不被判成回退。
- [ ] 1.3 新增受控用例：同内容换代次重发 → 修订号不变、有效期前进；内容变化 → 修订号变。
- [ ] 1.4 `publication_facts` 增加按流读取状态（缺失 / 过期 / 新鲜）的只读入口，供诊断与兜底检查复用。

## 2. 有效期不变量

- [ ] 2.1 `health.rs` 定义健康作业周期常量与续期余量，注释里写清余量推导（一轮四段最坏耗时、抖动、一次漏跑）。
- [ ] 2.2 `Settings::validated()` 校验 `ttl_ms > 周期 + 余量`，不满足即报错并给出要求的下限。
- [ ] 2.3 `CATALOG_TTL_MS`、`DOMAIN_TTL_MS` 提到「周期 + 余量」以上并写推导注释。
- [ ] 2.4 单测读 `config/scheduler.yaml`，断言健康作业 cron 的触发间隔等于周期常量。

## 3. 名额不足拒跑

- [ ] 3.1 `health::plan()` 单独统计 `overflow`，`skipped` 只保留「无当前代端点事实」。
- [ ] 3.2 健康任务在 `overflow > 0` 时以错误结束，日志给出 `members` / `max_nodes` / `overflow` 与被排除节点。
- [ ] 3.3 用例覆盖「名额不足拒跑」与「名额足够时全部测量」。

## 4. 证据诊断与 503 分因

- [ ] 4.1 `health::evidence_state` 只读汇总：目录/双栏状态、端点事实数、未过期健康与计量证据数、最早截止。
- [ ] 4.2 候选读取路径在不可用时按应用限频输出一条 `warn`，字段点名 `missing=catalog|domains|endpoint_facts|health|metering|none`。
- [ ] 4.3 确认未改 `publication_gate.rs` 准入判据与 `publication_snapshot.rs`。

## 5. 周期性兜底

- [ ] 5.1 `precision_speed_evidence_chain` 增加只读预检：证据齐全且不临近过期则跳过。
- [ ] 5.2 `config/scheduler.yaml` 把链式作业从年度占位改为每 10 分钟的错峰排程，保留 `run_on_start`。
- [ ] 5.3 用例覆盖「稳态跳过不发请求」与「缺口时按序补齐」。

## 6. 配置与文档

- [ ] 6.1 更新 `config/development.yaml`、`config/production.yaml` 的健康注释与默认值口径。
- [ ] 6.2 更新 `config/configuration-reference.yaml`：健康不变量、目录/双栏 TTL、四段相位与链式兜底。
- [ ] 6.3 `docs/wiki/` 增加「四段作业的相位关系与 TTL 依据」，说明为什么不能只缩短周期。

## 7. 验收

- [ ] 7.1 `cargo fmt --all -- --check`
- [ ] 7.2 `cargo clippy --workspace --all-targets --locked -- -D warnings`
- [ ] 7.3 `cargo test --workspace`
- [ ] 7.4 `cargo api-docs --check`
- [ ] 7.5 `openspec validate --all --strict`
- [ ] 7.6 固定相位模拟两轮（≥60 分钟窗口），核对候选无 503 空窗；提供可复现脚本与观察记录。
