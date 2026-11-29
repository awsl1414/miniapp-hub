# platform-runtime Specification

## Purpose

平台运行时提供 Loco 探针、请求关联、应用业务埋点和 API 错误处理，以便独立测试环境及部署系统检查服务可用性。

## Requirements

### Requirement: 平台健康和就绪检查

平台 MUST 提供 Loco 健康和就绪检查。就绪检查反映 PostgreSQL 连接状态。

#### Scenario: 服务和数据库可用

- **WHEN** 平台在独立的 PostgreSQL 数据库上启动
- **THEN** `GET /_health` 和 `GET /_readiness` 返回 HTTP 200 和 `{"ok":true}`

#### Scenario: 官方 demo 已移除

- **WHEN** 客户端向 demo 的 `POST /api/auth/login` 发起请求
- **THEN** 平台返回 HTTP 404 和 `not_found` 错误码

### Requirement: 记录结构化请求日志

平台 MUST 在生产环境输出 JSON 请求日志，记录请求 ID、HTTP 方法、匹配到的路由模板、响应状态和耗时。请求日志 MUST 省略查询参数和请求正文。

#### Scenario: 通过请求 ID 定位一次请求

- **WHEN** 客户端请求 `/_health` 并附带查询参数
- **THEN** 响应包含 `x-request-id`，日志包含相同 ID 以及健康检查的路由和状态
- **AND** 日志省略查询参数

### Requirement: 按小程序记录业务事件

平台 MUST 提供业务埋点入口，事件包含已知的小程序标识和稳定事件名。

#### Scenario: 记录 Precision Speed 事件

- **WHEN** 业务代码记录一个 Precision Speed 事件
- **THEN** 结构化日志包含小程序标识 `precision-speed` 和调用方给出的事件名

### Requirement: API 错误保持稳定且可追踪

平台 MUST 用 `code`、`message` 和 `details` 返回 `/api` 及其子路径的错误（HEAD 不附响应体），保留 HTTP 状态及请求 ID。平台 MUST 隐藏服务端错误的内部详情。

#### Scenario: 预期业务错误

- **WHEN** API 返回显式声明的公开业务错误
- **THEN** 客户端收到原业务错误码和允许公开的详情

#### Scenario: 服务不可用

- **WHEN** API 的框架错误被映射为 HTTP 503
- **THEN** 客户端收到 `service_unavailable` 错误码和通用提示
- **AND** 响应保留 `Retry-After` 等协议头并省略内部诊断信息
