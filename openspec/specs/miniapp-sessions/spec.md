# miniapp-sessions Specification

## Purpose

为服务端登记的自有微信小程序提供登录、当前身份查询和会话撤销。身份与会话均归属于单个小程序，即使微信在不同应用返回相同的 OpenID 文本，也不得互通。

## Requirements

### Requirement: 服务端绑定应用和微信凭据

服务端 MUST 通过配置登记应用键、稳定的内部应用 ID、微信 AppID、密钥引用和启用状态。`{app}` 是区分大小写的公开应用键，匹配 `^[a-z0-9]+(?:-[a-z0-9]+)*$` 且长度不超过 63 字节。三个操作 MUST 以服务端对路径的解析确定应用；只为匹配且启用的应用兑换登录码、查询或撤销会话。客户端提供的身份、应用标识或密钥 MUST NOT 参与绑定。

#### Scenario: 两个应用使用各自的微信凭据

- **WHEN** 两个已启用应用分别提交各自的有效码
- **THEN** 每次兑换只使用路径所属应用配置的 AppID 和秘密，不尝试其他应用

#### Scenario: 未知与停用应用不可区分

- **WHEN** 请求使用没有登记、格式不匹配或已停用的应用键，且请求未被外层请求保护拒绝
- **THEN** 三个操作均返回 `404 not_found`，不带 bearer 挑战，不兑换登录码、不查询或修改身份与会话

#### Scenario: 无效配置在提供服务前失败

- **WHEN** 登记中应用键、内部应用 ID 或微信 AppID 重复，启用应用缺少可用密钥，或现有应用键、内部应用 ID 和 AppID 的持久绑定与配置冲突
- **THEN** 服务在启动时拒绝配置，不以备用凭据或默认应用继续服务

#### Scenario: 停用不改写既有归属

- **WHEN** 同一应用停用后再用原登记重新启用
- **THEN** 停用期间三个操作返回 404；重新启用后原归属不变，未过期且未撤销的原会话恢复可用

### Requirement: 登录只接受一次性码

`POST /api/v1/apps/{app}/platform/auth/sessions` MUST 接受 `Content-Type: application/json` 的对象（允许媒体类型参数，不接受其他媒体类型），且只允许一个必填的字符串 `code`。`code` MUST 为 1 至 256 UTF-8 字节且不含空白或控制字符；不得裁剪或改写。服务端 MUST 只对通过校验及本地配额的请求调用微信 `code2Session` 一次，不使用微信应用 `access_token`。上游明确成功且结果有效后才能建立身份和会话。

#### Scenario: 登录响应

- **WHEN** 已启用应用收到有效请求、微信兑换成功且数据库提交成功
- **THEN** 返回 `201` 和 JSON `{"token":"<不透明令牌>","token_type":"Bearer","expires_at":"<UTC RFC 3339 时间>","user":{"id":"<用户 UUID>"}}`，不返回其他字段
- **AND** 新令牌在同一应用的 `/platform/auth/me` 可用；登录无须携带 `Authorization`

#### Scenario: 额外字段和错误请求体在兑换之前拒绝

- **WHEN** 向启用应用提交带 `app`、`appid`、`openid`、`user_id`、`secret` 等额外字段的 JSON，或提交重复、缺失、不合类型或超出约束的 `code`
- **THEN** 返回 `422 invalid_input`，不调用微信，也不写入身份或会话
- **AND** 使用正确媒体类型但 JSON 语法错误（含空请求体）时返回 `400 bad_request`；媒体类型不受支持或缺失时返回 `415 unsupported_media_type`；超过框架请求体限制时返回 `413 payload_too_large`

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

### Requirement: 登录配额保护微信和本服务

服务端 MUST 在现有请求体与总超时保护之外，仅对启用应用且输入有效的登录，在调用微信前实施两项进程内限制：每内部应用每个 UTC 自然分钟最多放行 60 次兑换，每进程最多 16 个并发兑换。所有放行的尝试（含失败）均计入分钟配额，不排队。限流 MUST NOT 按客户端声明的 IP 或转发头分桶；限制不承诺跨副本或重启的共享配额。

#### Scenario: 超额请求不触发下游

- **WHEN** 单进程同一应用的分钟配额用尽，或进程已有 16 个正在进行的兑换
- **THEN** 返回 `429 too_many_requests`，不调用微信、不写入身份或会话；分钟配额拒绝的 `Retry-After` 为距离下一分钟的秒数（向上取整，最少 1），仅并发上限拒绝时为 `1` 秒
- **AND** 应用 A 的分钟配额耗尽不消耗应用 B 的分钟配额；改变转发头不会恢复额度；`/platform/auth/me` 和撤销不消耗登录配额

### Requirement: 身份和会话独立归属于应用

身份 MUST 以 `(内部应用 ID, OpenID)` 唯一确定。登录成功后 MUST 在同一事务内取得或创建身份并写入当次会话，提交成功才返回令牌。会话 MUST 受数据库约束绑定同一应用的用户。系统 MUST NOT 依赖或持久化 UnionID、微信应用访问令牌或微信 `session_key`。新登录 MUST 保留此前仍有效的其他会话。

#### Scenario: 两应用三身份

- **WHEN** 应用 A 的甲、乙和应用 B 的丙登录，微信为甲、丙返回相同的 OpenID 文本
- **THEN** 数据库存在三个不同身份，三个用户 UUID 不同，每个令牌均只在所属应用查询到自己的 UUID

#### Scenario: 同应用并发去重且写入失败回滚

- **WHEN** 同一应用的同一 OpenID 通过不同有效码并发首次登录
- **THEN** 只创建一个用户，每个成功的登录拥有独立的新会话
- **AND** 注入可确认的会话插入失败后，不留下该次会话或该次新建的身份，返回 `500 internal_error`；直接写入跨应用归属会被数据库拒绝

### Requirement: 按当前会话认证查询与撤销

`GET /api/v1/apps/{app}/platform/auth/me` 和 `DELETE /api/v1/apps/{app}/platform/auth/sessions/current` MUST 只接受单个 `Authorization: Bearer <token>` 头（认证方案不区分大小写），不接受正文、查询参数或 Cookie 中的令牌。任何接受的会话 MUST 归属于路径应用，并且未过期、未撤销。缺失、格式错误、重复或无法验证的凭据 MUST 统一返回 `401 unauthorized` 和 `WWW-Authenticate: Bearer`，不透露拒绝原因。

#### Scenario: 查询和撤销成功

- **WHEN** 会话在路径应用中仍有效
- **THEN** `GET /platform/auth/me` 返回 `200` 和 JSON `{"user":{"id":"<用户 UUID>"}}`，不返回令牌、应用内部 ID 或微信标识
- **AND** `DELETE /platform/auth/sessions/current` 只撤销提交的会话并返回 `204`，无正文；之后使用该令牌查询或重复撤销均返回 `401 unauthorized`

#### Scenario: 跨应用拒绝及撤销不波及其他会话

- **WHEN** 以应用 A 的令牌调用 B 的查询或撤销，或以 B 的令牌反向调用 A
- **THEN** 四个请求均返回 `401 unauthorized`，且原会话未被修改
- **AND** 甲成功撤销当前会话后，甲的其他会话、乙和丙的会话仍可用

### Requirement: 会话固定过期且可清理

每次成功登录 MUST 使用密码学安全随机源生成至少 256 位随机性的独立、不透明令牌，将其作为大小写敏感字符串仅在创建响应中返回；数据库 MUST 只保存不可逆摘要。会话自签发起固定有效 7×24 小时，不滑动、不刷新；服务端时间达到 `expires_at` 即无效。物理清理 MUST 只删除已过期或已撤销的会话，不删除活跃会话或用户身份，授权判定不依赖清理是否执行。

#### Scenario: 到期边界、重启和清理

- **WHEN** 未撤销会话在服务重启后仍未到期，或服务时钟恰好达到其 `expires_at`
- **THEN** 前者仍可用，后者的查询和撤销即使记录仍在也返回 `401 unauthorized`
- **AND** 运行有界批次清理后，过期及已撤销记录可移除；同库的活跃会话和身份仍可用，清理不会改变已经失效的令牌表现

### Requirement: HTTP 契约和诊断不泄露凭据

三个操作的响应（含框架拒绝）MUST 返回 `Cache-Control: no-store` 及 `x-request-id`。错误 MUST 使用 JSON `{"code":"<稳定错误码>","message":"<通用提示>","details":null}`，客户端以状态和 `code` 判定，不依赖提示文案。日志、span 和事件 MUST 省略登录码、秘密、bearer 原文与摘要、OpenID、UnionID、内部用户 ID、`session_key`、完整微信请求 URL、查询参数、请求体及 SQL 绑定值。

#### Scenario: 中间件拒绝仍符合公开契约

- **WHEN** 三个操作返回成功、认证失败、框架限长或总预算超时响应
- **THEN** 响应均保留请求 ID 和 `no-store`，仅认证拒绝带 bearer 挑战，协议头不因错误正文归一化而丢失；未预期服务端故障返回 `500 internal_error`

#### Scenario: OpenAPI 与路由及错误一致

- **WHEN** 导出 OpenAPI 并与实际注册路由及 HTTP 请求验收样例比较
- **THEN** 三项操作的方法、完整路径、输入约束、JSON 字段、bearer 要求、公开错误状态和错误码及协议头一致

### Requirement: 登录链路关联请求和实际依赖

公开请求 MUST 创建独立的 OpenTelemetry 服务端 span，不以调用方提供的追踪上下文作为父级。平台 MUST 关联 `x-request-id` 与本地日志的 `trace_id` 和 `span_id`；微信及 PostgreSQL 操作 MUST 各有对应请求下的子 span。OTLP 导出 MUST 在请求处理之外有界批量执行，不因 Collector 不可用阻塞业务或停止本地请求日志。

#### Scenario: 成功请求和依赖超时可定位

- **WHEN** 受控 OTLP 接收端先收到一次成功登录的链路，再收到一次微信超时的链路
- **THEN** 用响应请求 ID 查到本地日志的 trace ID，成功链路含服务端及微信、PostgreSQL 子 span；超时链路能定位微信调用失败，且包含的依赖 span 只对应实际发生的操作
- **AND** 本地日志与接收端数据均不包含凭据或被排除的标识

#### Scenario: Collector 停止后业务降级可用

- **WHEN** Collector 在本地验收过程中不可用
- **THEN** 有效登录、查询、撤销仍按同一契约完成，本地请求日志仍可通过 `x-request-id` 定位

### Requirement: 当前会话撤销与写入排序

已接入会话栅栏的客户端写入 MUST 在最终短事务内验证同应用、同主体的当前会话，并与该会话的撤销排序。

#### Scenario: 撤销与提交竞争

- **WHEN** 撤销先提交，或有效会话下的写入先提交
- **THEN** 撤销先提交则该会话不能产生新的业务写入；写入先提交则其结果保留，撤销不回滚已提交结果。
