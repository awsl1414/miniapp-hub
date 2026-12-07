# Tasks

> 本变更原先建在小程序仓，但全部编码任务指向 Hub 的 `src/miniapps/precision_speed/`，已迁入 Hub 仓。小程序侧的宿主回执四态工作已在 `src/platform/wechat/host-call.ts` 落地（原 3.x 项），本变更只保留 Hub 侧与规则落盘。

## 1. Hub：批量读取行级隔离

- [x] 1.1 `catalog/health.rs` 的 `endpoint_facts` 从 `.map()` 改为 `try_fold` 行级隔离：坏行跳过并记录 `member_key` 与解码原因，列读取失败仍上抛。落地：`0bf90eb` + `cb723e0` 合入 `5ab6bbf`。用例在 `catalog/health_tests.rs`。
- [x] 1.2 同模块其它批量读取器核对：`health.rs:605/630` 是 `.filter_map(...).ok()` 行级跳过；`publication_snapshot.rs:328` 行级消解；`web_job/store.rs:158` 与 `publication_facts.rs:520` 是单条读取，整条失败即有理由。验证：逐点核对完毕，无需改动。
- [ ] 1.3 区分「表为空」与「全行损坏」。现状：`skipped` 计数只表示「没有当前代端点事实」，与「一行都未被读到」不可区分；`log_warn` 每条坏行各一条，运维可凭 warn 数量推断，但没有单一可观测计数。验证：用例分别造空表与全坏行，断言两者可区分。

## 2. Hub：诊断路径保留原因

- [x] 2.1 `candidates.rs` 的 `Err(_)` 分支改为 `crate::log_warn!` 记录 `kind = error.kind()`、`reason = %error.reason()`（`cb723e0`）。
- [x] 2.2 `StoreError::Inconsistent` 从单元变体改为携带 `&'static str` 位置标签，新增 `kind()` / `reason()`。
- [ ] 2.3 排查其余 `Err(_)`，只改「需要人工介入才能解决」的，其余补一行注释说明为何可静默。未核实的候选：`catalog/tls_roots.rs:81`（计错误数，需要知道哪个根证书失败）、`public_egress.rs:106`（映射为 BadRequest，需确认是否丢失原因）、`catalog/domain_sync.rs:128`（判 NoToken，可静默但要注理由）。验证：该目录下每个 `Err(_)` 都有变体携带上下文或有静默理由注释。

## 3. 小程序侧的边界（不在本仓实现）

- [x] 3.1 四态包装已在 `precision-speed` 仓落地：`src/platform/wechat/host-call.ts` 的 `callHost` 区分 unsupported / failed / empty / ok，`errMsg` 逐字保留。
- [x] 3.2 失败态映射区分「设备不支持」与「读取失败」：`features/network-info/index.ts` 的 `formatLocalIpField`。
- [x] 3.3 `publication.ts` 的 `INVALID` 诊断：`features/history/publication-diagnostics.ts` 受 `VITE_PRECISION_SPEED_PUBLICATION_DIAGNOSTICS` 控制。
- 补充：错误码保留工作在 `precision-speed` 仓的 `repair-network-fields` 变更中跟进。

## 4. 规则落盘

- [ ] 4.1 在 Hub 仓写错误处理规则（诊断入口不吞原因、批量读取行级隔离、静默需注理由），附本轮实例。验证：文档存在且给出可检查的判据。
- [x] 4.2 小程序仓 `.rulesync/rules/` 的对应规则已生成（`pnpm rulesync:check` 通过）。
- [x] 4.3 小程序仓 `docs/troubleshooting.md` 与模块 README 已更新诊断开关与日志位置。

## Workflow follow-up

- [x] 四个缺陷变更均已归档：`2026-12-07-fix-round-reading-and-community-entry`、`2026-12-07-show-network-ips-always`、`2026-12-07-fix-publication-preview-eligibility`、`2026-12-07-keep-measured-nodes-through-catalog-revision`。
