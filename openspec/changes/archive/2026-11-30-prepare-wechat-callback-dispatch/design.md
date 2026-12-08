# Design

## Context

R1 的 settings.platform、独立秘密、验签绑定、原子发布及 K1 局部登记保持不变；路由仍以已启用应用键定位内部 AppId。

## Decisions

- 启动登记用 AppId 和精确 MsgType/Event；同一应用的键必须唯一，不同应用可登记同类事件。每个启用回调仍需要至少一个消费者。只在验签和应用归属通过后查找不可变登记。
- 每个能力只提供自己的入站转换与消费者。K1 使用原有签名时间、收件时间和正文验证映射领域值，不改事务与判重。其他客服消息即使协议可识别也不自动忽略。
- 控制器直接处理 `DispatchOutcome`。提交、等价持久判重、明确忽略返回 `200 text/plain success`；提交未确认和未登记返回空 `503`；消费者拒收返回空 `400`；应用绑定错误返回空 `403`。HTTP 保留 `Cache-Control: no-store`，不透出内部分类和敏感字段。生产只有既有 K1 文本消费者，不登记忽略。
- M1/S2 在同一启动登记点调用 `CallbackHandlers::register`，提供本应用的 `AppId`、精确事件键与 `CallbackConsumer`。各微信适配器将 `VerifiedCallback<AppId>` 转成各自领域值，仅在提交或确认持久等价后给出确认结果。键有冲突时必须先确定唯一负责人和持久交接，不加第二路由或回退。

## Verification

合成签名、回环、R0 专库、原 A2/K1 验收以及专门的多应用多事件与重复登记测试。复用 Bruno 回调集合。
