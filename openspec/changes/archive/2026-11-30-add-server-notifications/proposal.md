# 服务端维护通知提案

## Why

会话批量清理失败时，值班人员需要与清理结果独立的辅助信号。

## What Changes

- 增加默认关闭的 SMTP、Telegram 和 Bark 通知，收件人仅来自受管配置。
- 在会话清理结果未确认时派发，另提供无参检查及独立样例任务。
- 不新增 HTTP 接口、业务订阅、通知队列或重放。

## Capabilities

### New Capabilities

- `server-notifications`：平台维护告警及运维自检。

## Impact

仅影响选择启用通知的任务部署；原清理退出语义不变。
