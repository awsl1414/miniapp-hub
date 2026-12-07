# Spec Delta

## ADDED Requirements

### Requirement: 匿名签发按应用限流

`POST /api/v1/apps/{app}/precision-speed/results/guest-credentials` MUST 按应用限流：同一应用在每个 60 秒配额窗内最多签发 60 次。配额 MUST 在写库前取用，且 MUST 位于请求校验与应用解析之后——被 `422` 或 `404` 拒绝的请求不占用名额，也不会因为配额已满而改变状态码。限流 MUST 只作用于签发：已持有游客凭证的保存、读取与回执路径 MUST 保持原语义。命中配额时 MUST 返回 `429`，响应体为公共错误信封且 `code` 为 `too_many_requests`，并带 `Retry-After` 头，其值为正整数秒，与 [`docs/api/openapi.json`](../../../docs/api/openapi.json) 已声明的 `429` 一致。本限流是资源耗尽防护，不承载业务上的频率判断。

#### Scenario: 同一应用超过配额

- **WHEN** 同一应用在 60 秒内第 61 次请求签发
- **THEN** 返回 `429`，`code` 为 `too_many_requests`、`details` 为 `null`，`Retry-After` 为 1–60 的正整数秒；本次不写库、不返回 `guestToken`，前 60 次仍全部 `201`

#### Scenario: 已持有凭证的读写不受影响

- **WHEN** 某应用的签发配额已用尽，客户端用此前签发的游客凭证保存一轮成绩、读取本人列表或查询回执
- **THEN** 这些路径按原语义返回 `200`，不因签发限流得到 `429`

#### Scenario: 配额按应用隔离

- **WHEN** 一个已绑定 Precision Speed 的应用配额用尽，另一个已绑定本产品的应用请求签发
- **THEN** 后者仍返回 `201`，两个应用各自计数，互不占用

#### Scenario: 校验先于配额

- **WHEN** 请求携带 `Idempotency-Key` 动作头，或路径指向未绑定本产品的应用
- **THEN** 仍按 `422 invalid_input` / `404 not_found` 拒绝，且不占用该应用的签发名额

#### Scenario: 客户端按秒退避

- **WHEN** 小程序收到 `429` 且 `Retry-After` 是正整数秒
- **THEN** 按该秒数退避后重试签发，不在本轮重复请求；`Retry-After` 不是 HTTP 日期形式，客户端不接受日期形式
