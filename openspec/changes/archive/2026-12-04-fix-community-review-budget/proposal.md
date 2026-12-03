# Proposal

> **已被取代**：`openspec/changes/hub-unified-network-timeout/` 把外部网络超时统一为 `REQUEST_TIMEOUT_MS` 一个值，
> 本文所述的 `REVIEW_BUDGET`、`MAX_BUDGET`、`REFRESH_BUDGET`、`DEFAULT_EXCHANGE_TIMEOUT`、`REVIEW_WINDOW`、
> `users::phone::WINDOW` 与 2 秒 / 3.5 秒 / 5 秒分层均已删除。本目录只作为当时判断的历史记录保留。

## Why

社区发帖在微信开发者工具里恒返回 503 `review_unavailable`，标题、正文、话题三个字段全部 `unavailable`，即整条审核链失败关闭，而不是内容被拒。

取证结论：审核本身没有失败。本机回环实例的日志把每次失败都记成 `operation=wechat.msg_sec_check.post_or_topic outcome=timeout`，没有任何 errcode；同一内容、同一会话、同一应用凭证，只要进程内已经缓存稳定凭证，同样的请求在 628–1110 毫秒内正常发布。直接按顺序测同一台机器上的两条上游调用：稳定凭证 254–285 毫秒，`msg_sec_check` 326–479 毫秒（15 次采样，p50 415 毫秒），冷路径合计 721–791 毫秒。

也就是说，审核预算 700 毫秒小于「取回稳定凭证 + 一次判定」这条链本身。凭证由进程级缓存后台刷新、约两小时轮换一次，因此每个轮换（以及每次重启）之后的第一个提交必然超时，被判定为内容不可用。暖路径只占约 400 毫秒，所以只有首次提交踩到。

预算必须覆盖整条链：凭证是这次审核的组成部分，不是判定之外的开销。

## What Changes

- 社区文字审核预算从 `700ms` 提高到 `2000ms`，以社区模块的具名常量 `REVIEW_BUDGET` 表达，由启动装配引用。
- 取值依据：冷路径实测上限 791 毫秒，2 秒约为其 2.5 倍；暖路径仍只占约 400 毫秒，成功路径的等待不变；故障时仍远早于请求超时（`REQUEST_TIMEOUT_MS`，默认 5000 毫秒），客户端拿到的是可识别的 503 而不是网关超时。
- 审核语义不变：不把不可用当通过，不重试、不换凭证、不放宽判定；只有明确的 `pass` 才发布。
- 新增回归用例：一次「慢但成功」的审核（等于冷链路耗时）必须发布；同一用例在 700 毫秒预算下返回 `review_unavailable`。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- precision-speed-community：审核预算必须覆盖「取回稳定凭证 + 一次判定」整条链，链路在预算内完成时按判定结果发布或拒绝，只有超出整条链才返回 `review_unavailable`。

## Impact

影响社区文字审核的超时预算与启动装配（`src/miniapps/precision_speed/community/mod.rs`、`src/miniapps/precision_speed/startup.rs`）及其回环用例。平台审核端口、微信适配层、内容安全规格和微信凭证缓存的行为均不变；不改接口、错误码或响应结构。

已按旧预算落成 `reviewUnavailable` 的草稿不需要改内容：作者用同版本 `retryUnchanged` 重提即会重新审核。
