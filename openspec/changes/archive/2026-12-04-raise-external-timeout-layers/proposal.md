# Proposal

> **已被取代**：`openspec/changes/hub-unified-network-timeout/` 把外部网络超时统一为 `REQUEST_TIMEOUT_MS` 一个值，
> 本文所述的 `REVIEW_BUDGET`、`MAX_BUDGET`、`REFRESH_BUDGET`、`DEFAULT_EXCHANGE_TIMEOUT`、`REVIEW_WINDOW`、
> `users::phone::WINDOW` 与 2 秒 / 3.5 秒 / 5 秒分层均已删除。本目录只作为当时判断的历史记录保留。

## Why

T116 查明社区发帖恒失败的真实根因：文字审核预算 700ms 小于「取回稳定凭证 + 一次 `msg_sec_check`」整条链的实测耗时（冷路径 721–791ms），每次凭证轮换或进程重启后的首次提交必然超时并失败关闭。T116 把这一处抬到 2000ms，但同类结构问题不止一处：审核/取号的预算按「单次调用」给值，而实际等待是「取回凭证 + 一次调用」两段之和。

复核全仓后确认，真正卡住的不是单次调用预算（实测 0.3–0.5 秒，2 秒有 4 倍余量），而是**链预算**：`text_safety` / `media_safety` / `phone` 的 `MAX_BUDGET` 在 check 开始时一次性算 `deadline.min(now + MAX_BUDGET)`，连同外层社区、资料、手机号的窗口都取 2 秒，等于只容得下其中一段。凭证刷新慢到接近它自己的 2 秒单次上限时，判定被挤到几百毫秒内而必然失败——与 T116 同因。

## What Changes

- 把「取回凭证 + 一次判定/调用」的**链预算**从 2 秒抬到 3.5 秒：`integrations/wechat` 的 `text_safety::MAX_BUDGET`、`media_safety::MAX_BUDGET`、`phone::MAX_BUDGET`，以及调用侧的 `community::REVIEW_BUDGET`、`users::profile::REVIEW_WINDOW`、`users::phone::WINDOW`。
- **单次外部调用**预算保持 2 秒：`access_token::REFRESH_BUDGET`、`wechat::DEFAULT_EXCHANGE_TIMEOUT`。实测 0.3–0.5 秒，2 秒有 4 倍余量。
- 明确三层：单次 2 秒 / 链 3.5 秒 / 请求天花板 `REQUEST_TIMEOUT_MS`（默认 5000ms）。最坏 2s + 2s = 4s 仍在 5s 内，故障时客户端拿到可识别的 503 而不是网关超时。
- 本地服务（Redis、Postgres、本地磁盘）与后台任务（目录采集、双栏同步、清扫）的超时保持不动：本地慢就是真故障，抬时限只会掩盖问题；后台任务不在 HTTP 请求路径上，不受 5 秒天花板约束。逐项理由见 design。
- 小程序仓把榜单（`anonymous-board.ts`）与对比（`anonymous-comparison.ts`）的客户端预算从 5000ms 抬到 8000ms：必须大于 Hub 的 5000ms 天花板，才能在服务端返回 408/503 时拿到业务错误，而不是被本地超时抢先截断。

## Capabilities

### Modified Capabilities

- precision-speed-community：审核预算按「单次 2 秒 / 链 3.5 秒 / 天花板 5 秒」分层，覆盖「取回稳定凭证 + 一次判定」整条链。

## Impact

影响 `src/integrations/wechat/{text_safety,media_safety,phone}.rs`、`src/miniapps/precision_speed/community/mod.rs`、`src/platform/users/{profile,phone}.rs` 的超时常量，以及小程序仓 `src/features/ranking/{anonymous-board,anonymous-comparison}.ts` 的客户端预算。接口结构、错误码与判定语义不变：不把不可用当通过、不重试、不放宽判定；故障仍以 `503` / `review_unavailable` 表达。

不改变 `REQUEST_TIMEOUT_MS`、`WECHAT_TIMEOUT_MS` 的配置默认值与校验，因此配置模板与环境变量不变。本变更把 T116 在 `fix-community-review-budget` 中选择的 2 秒抬到 3.5 秒，沿用同一条「预算必须覆盖整条链」的规则。
