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

普通 Loco start MUST 通过 `settings.platform` 解析应用键、UUID、微信 AppID、秘密引用与公共能力；产品内部设置由该产品拥有。禁止旧键、拼错键、重复声明及无效依赖；微信 AppID 不得带首尾空白，不得静默规范化持久身份。外部网络超时 MUST 只有一个来源：`server.middlewares.timeout_request.timeout`（`REQUEST_TIMEOUT_MS`，默认 30000 毫秒），MUST 存在且大于零；不得为单次外部调用、整条外部链或某个适配器另设配置键或常量。禁用应用 MUST 不读取秘密和创建出站依赖。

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

普通 F1 回收 task MUST 使用同一公共解析器，仅从配置根装配 Local。禁用和无效根分别失败，任务不读取无关秘密，也不写入登记或声明。普通 K1 CLI MUST 不从启动配置获得可信权限。非本任务消费的模块语义错误不替代本任务检查；公共结构和身份仍严格。

#### Scenario: 回收只操作配置根的目标代次

- **WHEN** 在真实 CLI 对已配置的独占根运行回收，另有同根及兄弟根哨兵
- **THEN** 仅回收已认领目标，两个哨兵保持不变

#### Scenario: 已有 HTTP 协议保持稳定

- **WHEN** 用受控依赖和等价启用配置启动
- **THEN** 会话权限、A2 唯一 GET/POST 及持久确认、F1 wire 不变；本人资料保留行为，仅按 `miniapp-profile-privacy` 规格替换副本与擦除路径

### Requirement: 应用绑定隔离产品契约

平台 SHALL 保留唯一客户端根路径 `/api/v1/apps/{app}`。公共资源不经产品前缀；产品资源只能通过与启用应用绑定一致的产品前缀访问。应用键不替代鉴权，受保护资源的会话及数据仍按内部应用 UUID 隔离。旧产品路径 SHALL 不再挂载，不重定向或回退。

#### Scenario: 公共应用不提供测速产品路由

- **WHEN** 应用 A 绑定 Precision Speed，应用 B 仅启用公共会话，且两者均启用
- **THEN** B 可使用本应用会话，但 B 的 Precision Speed 路径返回 404；旧应用根产品路径对 A 和 B 均返回 404

#### Scenario: 同产品应用之间也隔离

- **WHEN** 两个应用都启用同一产品，客户端向 B 的受保护入口提供 A 的会话
- **THEN** 返回 401，B 不返回或改变任何业务数据

### Requirement: 可单独预检进程配置

平台 SHALL 提供不创建数据库连接、不取应用秘密、不读取作业运行资源、不联网和不写入的配置预检。预检 SHALL 按目标进程校验公共结构、应用身份和该进程消费的语义；只输出脱敏结果，不把通过描述为依赖可用或可部署。

#### Scenario: 没有运行依赖也能预检

- **WHEN** 配置可渲染且合法，但运行依赖均不可达，应用秘密引用未注入
- **THEN** 预检仍能成功，未尝试连接、读秘密、访问作业资源或写库，并标明未验运行依赖

#### Scenario: 非法配置在副作用前失败

- **WHEN** 生效配置含首尾空白的 AppID、旧键、未知键或目标进程不满足的静态约束
- **THEN** 预检和对应运行入口先以固定分类失败，不输出配置值、秘密或引用，不探测依赖或写库

### Requirement: 生产迁移与 HTTP 副本权限分离

生产 HTTP 副本 SHALL 默认不自动执行迁移；迁移 SHALL 由独立部署步骤和单独授权完成。开发入口可保留已声明的开发库行为，自动化写入验证 SHALL 继续受隔离专库护栏保护。

#### Scenario: 先迁移再启动生产 HTTP 副本

- **WHEN** 对目标库完成授权迁移后，用无迁移角色启动生产 HTTP 副本
- **THEN** HTTP 启动不执行 DDL；未完成迁移时不以探针响应证明业务就绪

### Requirement: 正式客户端文档对应标准应用装配

正式客户端 OpenAPI SHALL 只发布标准装配可提供的客户端操作，注明按应用及产品适用的条件，并使用稳定且唯一的 `operationId`。受控夹具专用操作与服务间入口 SHALL 单独归类，不作为此客户端合同。

#### Scenario: 仅受控路径不会被误发布

- **WHEN** 按标准应用装配导出并比对方法和路径，同时测试另注入一个受控夹具
- **THEN** 正式文档覆盖标准客户端入口，既不把仅注入的操作列入正式合同，也不把内部回调套成客户端调用规范
