# 程序客服收件规格增量

## MODIFIED Requirements

### Requirement: 程序文本收件

平台 SHALL 默认关闭程序模式；仅对 settings.platform.apps 中启用 capabilities.customer_service_inbox 且绑定 A2 的应用登记文本消费者。已验证文本 SHALL 在微信适配层转换为客服领域值；持久层不解析微信消息。不迁移原生客服，不实现网页转发，不因收到消息创建 Hub 用户。

#### Scenario: 精确去重和持久确认

- **WHEN** 唯一 A2 回调收到已验证的合格文本、等价重复、冲突或未确认提交
- **THEN** 按同应用和精确 MsgId 去重；仅提交或等价持久重复成功确认；冲突返回 400 且不覆盖，未确认提交返回 503。进入会话、图片和卡片不作为文本收件或回复资格，也不被 K1 默认忽略。
