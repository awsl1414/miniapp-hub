# Proposal

## Why

微信原生反馈和客服有不同入口、授权、时效及保留义务，需分别交付，避免以现有会话或社区权限代替内部运维授权。

## What Changes

- 反馈有界幂等同步、按应用授权查询、按需图片读取和定期清理。
- 客服保持原生入口兼容，程序模式只处理文本收件和受控单次回复。
- 不引入公开运营 HTTP、客服网页转发、任意客服消息、跨渠道系统或真实用户发送。

## Capabilities

### New Capabilities

- `miniapp-feedback`: 原生反馈同步、查询、附件与清理。
- `miniapp-customer-service`: 原生入口兼容、程序文本收件和单次回复。

### Modified Capabilities

无。

## Impact

反馈列表只依赖稳定令牌；附件消费私有内容净化；客服共用唯一回调和令牌。各用独立 Loco Task、模型和开关。
