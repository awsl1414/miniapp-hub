# Spec Delta

## MODIFIED Requirements

### Requirement: 兑换失败有稳定且脱敏的结果

兑换失败 MUST NOT 创建或修改身份和会话。服务端 MUST NOT 重试同一个兑换请求，包括网络失败或结果不确定的情况；客户端重试登录 MUST 使用新的 `wx.login` 码。外部失败 MUST 映射为以下公开结果，不透传微信错误号或响应：

| 失败条件 | HTTP | `code` |
| --- | --- | --- |
| 登录码无效、过期或已被使用 | 400 | `invalid_login_code` |
| 微信拒绝高风险登录 | 403 | `login_blocked` |
| 微信限流 | 503 | `service_unavailable` |
| 微信忙或 HTTP 5xx | 503 | `service_unavailable` |
| 传输失败、畸形结果或其他未分类的上游错误 | 502 | `bad_gateway` |
| 微信调用超时 | 504 | `gateway_timeout` |

#### Scenario: 无效码及重放不签发新会话

- **WHEN** 微信拒绝无效码、过期码或已经兑换过的码
- **THEN** 返回 `400 invalid_login_code`；不会返回第一次签发的令牌或增加会话

#### Scenario: 上游短暂不可用

- **WHEN** 微信报告系统忙、限流，或请求超时后结果不确定
- **THEN** 分别按映射返回通用响应，无身份或会话写入；微信限流返回 `Retry-After: 60`，微信忙及超时不返回 `Retry-After`
- **AND** 换码与该绑定后续的稳定凭证刷新都使用平台请求总预算（`server.middlewares.timeout_request.timeout`，默认 30000 毫秒），不存在更短的兑换预算或单次调用预算；外层总预算先触发时返回 `408 request_timeout`，此时不保证数据库提交结果可知

#### Scenario: 畸形结果不是成功

- **WHEN** 微信返回无法解析的 JSON、字段类型不符、无有效 `openid` 或无有效 `session_key` 的成功响应，或无法识别的非零错误
- **THEN** 返回 `502 bad_gateway`，只发送一次上游请求且不写入身份或会话
