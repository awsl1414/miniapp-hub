# Proposal

## Why

应用侧 OpenAPI 和回调需要共享可信绑定，否则各领域会重复解析应用、管理凭据和处理推送。

## What Changes

- 冻结既有登记、凭据注入和会话认证的窄接缝；提供按应用普通稳定令牌。
- 提供唯一安全模式 JSON 回调 `GET/POST /webhooks/wechat/apps/{app}`，仅负责验证和分派。
- 真实能力默认关闭；不做公开 token API、强刷、共享缓存、网页客服转发或通用事件总线。

## Capabilities

### New Capabilities

- `wechat-openapi-foundation`: 可信范围、稳定凭证和单一回调合同。

### Modified Capabilities

无。

## Impact

应用登记、会话内部查询、微信适配、Loco 启动和回调路由。登录、`/me`、撤销的对外合同不变。
