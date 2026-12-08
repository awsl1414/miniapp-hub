# Design

## Decisions

使用唯一 A2 入口，只注册已验文本，无客服 HTTP 或回复。受控作业需调用方提供单次可信绑定，普通 CLI 不提供该绑定。

## Verification

冻结 K1 Rust 8 例覆盖 ACK、并发、异常时间和受控绑定，CLI 补证 read/clean 拒绝；A2 Bruno 是合成消费者，不是 K1 正向验收。
