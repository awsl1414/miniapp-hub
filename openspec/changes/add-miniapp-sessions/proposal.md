# Proposal

## Why

Miniapp Hub 已具备运行探针、请求保护和统一 API 错误，但还不能识别来自各个自有微信小程序的用户。首期建立应用内身份和会话，供后续小程序业务复用，并在引入微信和 PostgreSQL 依赖时验证隔离和链路追踪。

## What Changes

- 通过服务端配置登记自有小程序，按请求路径解析应用，使用该应用的微信 AppID 和密钥兑换 `wx.login` 返回的一次性登录码。
- 提供 `POST /api/v1/apps/{app}/sessions`、`GET /api/v1/apps/{app}/me` 和 `DELETE /api/v1/apps/{app}/sessions/current`。同一应用内的同一 OpenID 对应稳定身份；不透明 bearer 会话有固定有效期，可单独撤销，数据库只存令牌摘要。
- 定义登录失败、配额、超时、缓存和脱敏契约，并在 OpenAPI 中记录。使用两个合成应用、三个身份、独立 PostgreSQL、微信替身及受控 OTLP 接收端进行本地验收。
- 公开入口关联请求日志和请求 span；登录调用的 PostgreSQL 与微信各有子 span。Collector 不可用时保留业务响应和本地请求日志。
- 不引入跨应用账号、UnionID 关联、微信应用 `access_token` 缓存、`session_key` 持久化、Precision Speed 业务或外部商户授权代运营。真机联调单独记录，不作为本地交付的前置条件。

## Capabilities

### New Capabilities

- `miniapp-sessions`：自有微信小程序的应用归属、登录、当前身份查询及会话撤销。

### Modified Capabilities

## Impact

- 涉及应用注册、模型和迁移、微信适配、平台会话接口、环境配置和 OpenAPI；现有运行探针和统一错误响应继续可用。
- 依赖 PostgreSQL 和微信登录凭证校验接口。OTLP 导出可选；验证首期行为不需要真实微信凭据或生产 Collector。
- `scaffold-miniapp-platform` 的运行时行为保持不变，归档该变更不阻塞本变更。
