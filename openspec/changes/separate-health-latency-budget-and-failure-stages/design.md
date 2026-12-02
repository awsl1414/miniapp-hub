# Design

## Context

延迟测量在 `src/miniapps/precision_speed/catalog/health.rs` 的 `latency()` 里完成四段动作：TCP 连接、TLS 握手、WS 升级（`GET … Upgrade: websocket` 与 `101 + Sec-WebSocket-Accept`），以及 `PING <ts>` 文本帧回显。端点事实下发的 `budget.selection_max_ms` 是选择预算，取值由候选契约固定（默认 1200ms，上限 2000ms）；它只是通过/失败门槛，`latency_ms` 不落库，只进 `precision_speed_health_measured` 日志。健康与计量证据的写入不依赖延迟数值，只依赖四段是否全部成功。

## Goals / Non-Goals

**Goals:**

- 让「链路慢」不再被记成「节点不可用」，同时不改变任何证据写入条件。
- 让日志的 `reason` 直接指出失败阶段，运维不必再复刻探针才能归因。

**Non-Goals:**

- 不放开 `Settings::validated()` 的 `ttl_ms` 上限，也不改 `max_nodes` 与调度周期。
- 不为 TLS 增加跳过校验的开关。
- 不改动「失败即删证据」的失败关闭策略。

## Decisions

- **两段时间预算，各由一处开关表达。** 连接、TLS 握手与升级共用 `settings.timeout_ms`（默认 4000ms）；PING 回显单独受 `budget.selection_max_ms` 限制。备选方案是把两段时间拼成参数一起传进 `latency()`，但那会让同一件事由两层开关表达，且调用方仍要理解端点事实的语义；直接复用已有的两份额度更清楚。
- **升级往返与握手同属一份额度。** 升级请求是握手后紧接的第一件事，把它归入 `timeout_ms` 而不是选择预算，能保持「选择预算只测 RTT」的单一含义。备选方案是给升级单独设一个额度，但当前没有需要区分两者的真实场景。
- **失败原因用 `&'static str` 直接作为 `Attempt::Failed` 载荷。** 与既有 `budget`/`download`/`upload` 保持一致，避免为一个只有四取值的枚举引入新类型。备选方案是定义 `enum Failure`，但那要求 `Attempt` 的载荷从 `&'static str` 改成枚举，改动面扩大到所有调用方与日志格式化。

## Risks / Trade-offs

- **放宽准入会让握手慢而回显正常的节点进入候选** → 这是预期的口径修正：`latency_ms` 不参与排序，握手慢不代表测速不可用；节点质量仍由下载与上传的真实字节与时长把关。
- **握手阶段的上限从 1200ms 抬高到 `timeout_ms`（默认 4000ms）会拉长单轮作业时长** → 每轮只测 `max_nodes`（默认 3）个节点，最坏情况仍是毫秒级相加的数十秒；`timeout_ms` 的 1000–15000 区间本就是这个上限的既有约束。
- **原因字符串成为日志契约的一部分** → 取值集合只在 OpenSpec 与 wiki 记录一次，测试逐一断言，避免后续改动悄悄改名。

## Migration Plan

无数据迁移。日志的 `reason` 取值变更对读日志的人是可见变化；历史上的 `reason=latency` 记录按 T60 报告的口径解读，不回填。回退只需还原 `latency()` 与测试，证据表结构不变。
