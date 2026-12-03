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

### Requirement: 平台只消费一份严格配置

普通 Loco start MUST 通过 settings.platform 解析应用键、UUID、微信 AppID、秘密引用和能力；禁止旧键、拼错键、重复声明及无效依赖。外部网络超时 MUST 只有一个来源：`server.middlewares.timeout_request.timeout`（`REQUEST_TIMEOUT_MS`，默认 30000 毫秒），MUST 存在且大于零；不得为单次外部调用、整条外部链或某个适配器另设配置键或常量。禁用应用 MUST 不读取秘密和创建出站依赖。

#### Scenario: 空态关闭

- **WHEN** 普通 start 使用空配置或完全停用的合法应用
- **THEN** 服务可启动，平台业务保持关闭

#### Scenario: 严格拒绝

- **WHEN** 普通 start 发现旧键、未知键、重复键或无效依赖
- **THEN** 进程失败，不暴露半装配状态，不在错误中输出配置值或秘密引用

#### Scenario: 缺失或为零的网络超时

- **WHEN** 配置缺少 `server.middlewares.timeout_request` 块，或其中的 `timeout` 为 `0`
- **THEN** 进程失败并说明请求总预算必须大于零；不发布任何运行态，也不退回任何内置默认值

### Requirement: 平台仅在确认提交后发布运行态

启动 MUST 先构造全部启用依赖，再在同一短事务核对应用登记和发布声明。重启使用相同登记和声明 MUST 保留 UUID、会话和声明。只有明确提交成功才能挂载运行态；结果未知只能对账，不回退或重发。

#### Scenario: 双应用其中一项冲突

- **WHEN** 真实 start 的两条登记或发布中，第二条与已保存内容冲突
- **THEN** 整批回滚，已有记录保持不变，进程不对外提供运行态

#### Scenario: 原地重启

- **WHEN** 以相同三元组和当前声明重启，秘密已在新进程更换
- **THEN** 原有 URL 和会话保持有效；新请求仅使用新进程凭据，旧票据租约不能跨绑定使用

### Requirement: 回收任务独立消费配置

普通 F1 回收 task MUST 使用同一解析器，仅从配置根装配 Local。禁用和无效根分别失败，任务不读取无关秘密，也不写入登记或声明。普通 K1 CLI MUST 不从启动配置获得可信权限。

#### Scenario: 回收只操作配置根的目标代次

- **WHEN** 在真实 CLI 对已配置的独占根运行回收，另有同根及兄弟根哨兵
- **THEN** 仅回收已认领目标，两个哨兵保持不变

#### Scenario: 已有 HTTP 协议保持稳定

- **WHEN** 用受控依赖和等价启用配置启动
- **THEN** 会话权限、A2 唯一 GET/POST 及持久确认、F1 wire 和本人资料已交付合同保持既有行为，参见[资料与隐私](../miniapp-profile-privacy/spec.md)
