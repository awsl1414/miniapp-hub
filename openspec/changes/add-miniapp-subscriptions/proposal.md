# Proposal

## Why

需要让用户主动申请一次服务提醒，且只对已提交的同一业务事实尝试一次，不把客户端观察当成微信授权。

## What Changes

- 固定一次性模板，记录本人意向，以受信业务事件驱动有界发送并精确关联回执。
- 当前用合成已提交事实验收；社区审结只是候选，不改社区业务。
- 无公开发送接口、长期或营销通知、模板管理、未知补发。

## Capabilities

### New Capabilities

- `miniapp-subscriptions`: 本人一次性意向、幂等下发和回执。

### Modified Capabilities

无。

## Impact

依赖微信底座、应用隔离动作及收件、Loco Task、一个本人 HTTP 写入口及 OpenAPI/Bruno。
