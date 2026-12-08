# Design

## Decisions

复用可信应用会话与 A1；不新增 HTTP。P1 已消费此端口，社区夹具未接 T1。

## Verification

冻结 Rust 的 miniapp_text_safety_t1 测试通过真实 A1/app/actor 接线、失败关闭及断链不重发；P1 Bruno 独立覆盖消费端。
