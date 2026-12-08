# 后端架构

Miniapp Hub 使用一个 Loco 应用承载多个微信小程序。当前有两个：Precision Speed 提供真实业务，示例小程序 `miniprogram-demo` 只提供条目 CRUD 靶子。Rust 模块名为 `precision_speed` 和 `miniprogram_demo`，接口文档和业务事件使用 `precision-speed` 和 `miniprogram-demo`。

标准启动注册 Loco 探针、微信回调、应用会话、本人资料与隐私、手机号、头像、私有暂存、精准测速候选入口、文字社区和示例小程序 `miniprogram-demo` 的条目接口。按应用开启能力或声明 `product` 后才可使用；默认应用清单为空。文字社区另有一个部署级模块开关（见[运行与配置](#运行与配置)）。图片审核另有仅供微信抓取的内部路由。接口分两册导出：小程序客户端册与服务间微信回调册。见[接口清单](api/README.md#接口范围)和[功能状态](wiki/status.md)。

## 两部分组成：通用能力与小程序业务

项目只有两块，判断一段代码该放哪里、该不该删时先分这块：

| | 微信小程序通用功能 | 各小程序的独立后端逻辑 |
| --- | --- | --- |
| **是什么** | 任何小程序接入后都可能用到的基础能力 | 某个小程序自己的业务 |
| **举例** | 应用登记与会话、微信凭证与回调、本人资料、隐私声明与同意、手机号、头像、私有文件、文本与图片审核、程序客服收件 | Precision Speed 的节点目录、匿名候选、测速证据、文字社区、成绩与榜单；示例小程序 `miniprogram-demo` 的条目表 |
| **代码位置** | `src/platform/` | `src/miniapps/<name>/` |
| **归属判断** | 换一个小程序还会用 | 只对当前小程序有意义 |

**一个小程序没用某个通用能力，不表示该能力冗余。** 通用能力按应用配置（`settings.platform.apps[].platform` 下的每个域一个 `enabled`，缺省全开，依赖不满足时跳过并告警）；下一个接入的小程序可以直接用。删除通用能力要按它自身的交付边界判断，不能因为「当前只有一个应用且它没开」就删。反过来，某个小程序的业务能力如果只有它自己用，就留在 `src/miniapps/` 下，不往上提成通用能力。

**跨两块的调用方向是单向的**：小程序业务可以调用通用能力，通用能力不依赖任何具体小程序。新增小程序时，把该应用的差异收敛在自己的模块、配置和注册点里，不改动其他小程序或通用层的行为。

## 代码归属

| 目录 | 职责 |
| --- | --- |
| `src/app.rs` | 注册 Loco 路由、中间件、任务和 worker。 |
| `src/controllers/` | 按平台、小程序、管理端和回调组织接口。控制器解析请求、调用业务方法并返回 DTO。 |
| `src/platform/` | 小程序识别及共享会话、本人资料和隐私、内容审核、程序客服收件与私有文件；目录占位不表示支付、反馈或订阅已接通。 |
| `src/miniapps/` | 各小程序特有的业务。新增小程序按 `src/miniapps/<name>/` 独立成模块。目录内部按该应用自己的业务切分，跨应用同层不是目标；HTTP 入口在 `src/controllers/miniapps/<name>.rs`。Precision Speed 提供离线 IP 归属、节点目录与健康、匿名候选、文字社区与成绩榜单；示例小程序 `miniprogram-demo` 只有条目 CRUD。客户端直连获准节点；Hub 不代理测速字节，也不托管客户端本机历史，但会持久化经用户开关上报的私有成绩并提供匿名榜单。**只有当前小程序会用的逻辑不留在这里以外的位置。** |
| `src/models/` 与 `migration/` | Loco 模型和数据库迁移。数据库实体由 SeaORM 生成到 `src/models/_entities/`。 |
| `src/integrations/` | 将微信等外部服务的协议和数据适配为项目内部类型。 |
| `src/dtos/` 与 `src/openapi.rs` | 共享 API DTO 和 OpenAPI 注册入口。分页字段与 Loco 保持一致。 |
| `src/middleware/` 与 `src/telemetry/` | 请求日志、请求关联和小程序业务埋点。 |
| `src/initializers/`、`src/workers/`、`src/tasks/` | Loco 的启动初始化、后台工作和管理任务。 |
| `tests/` | 按请求、模型、平台、小程序和隔离组织验证。 |

新增 Controller、Model、Worker 或 Task 时，从 `cargo loco generate` 开始。生成器会修改 `src/app.rs` 和模块声明。按业务归属整理生成的文件后，用 `cargo loco routes` 核对路由。数据库行为放进 Loco 模型方法，跨应用共用的业务规则放进平台模块。

## 日志与埋点

- 应用通过 Loco 的自定义 logger 扩展点输出到标准输出。开发环境使用紧凑格式，生产环境使用 JSON，可用 `LOG_LEVEL` 调节级别。
- 请求完成日志 `http_request_completed` 包含 HTTP 方法、路由模板、请求 ID、状态码、毫秒耗时及 `trace_id`、`span_id`。客户端可用响应中的 `x-request-id` 找到这条日志。查询参数、请求体和动态路径值不会进入日志。
- 在业务动作确认完成的位置调用 `telemetry::record_event`，传入 `Application` 和代码定义的稳定事件名。日志通过 `app` 和 `event` 两个字段聚合。请求内产生的业务事件共用当前请求的日志跨度。

## 链路追踪

请求入口为每次请求创建独立的 OpenTelemetry 服务端根 span。当前没有受信任的网关追踪配置；入口不采用 `traceparent` 或 `tracestate`，也不向微信发送追踪上下文。微信兑换和实际执行的 PostgreSQL 会话操作分别创建子 span，仅记录固定操作名和结果类别。例如，微信超时会记录 `wechat.code2session` 的 `timeout`，不会产生未执行的会话签发 span。

日志与导出不采集登录码、微信标识、秘密、会话令牌及其摘要、内部用户 ID、查询参数或 SQL 绑定值。请求和依赖的脱敏 span 才能导出。HTTP 客户端、SQLx、SeaORM 和可能打印原始路径或错误链的 Loco 日志目标不会因提高日志级别而启用；会话故障通过请求状态码和依赖结果类别定位。

开发和生产通过 `MINIAPP_OTLP_TRACES_ENDPOINT` 设置 Collector 的完整 OTLP/HTTP protobuf 地址（通常以 `/v1/traces` 结尾）。留空时仍生成本地追踪 ID，但不建导出队列，也不尝试连接 Collector。配置后按全量采样记录；SDK 后台线程每 500 毫秒或满足批量条件时导出，每批最多 128 个 span，队列最多 1024 个。导出尝试限时 2 秒，不重试；队列满或接收失败时可以丢弃 span，不阻塞业务请求或本地日志。停止服务时尽力刷新，等待上限为 3 秒。

生产 Collector 的网络可达性、TLS、访问授权、采集容量和留存策略由部署侧管理；端点使用受控内网或 HTTPS，不把凭据写进 URL。当前未配置生产 Collector，也未启用网关父级传播。本地验收使用回环 OTLP 接收端、专用 PostgreSQL 和微信替身，可用响应请求 ID 对照日志和导出链路；这不代表真实微信或生产网络验收。

## 错误和请求保护

- `/api` 及其子路径的失败响应使用 `code`、`message` 和 `details`。`HEAD` 响应保留无响应体的 HTTP 语义。框架错误按 HTTP 状态映射为稳定错误码，响应保留 `x-request-id`。预期的业务错误使用 `ApiError::respond`，只传入可公开的详情。服务端失败对客户端返回通用信息。
- 默认请求超时为 30 秒，JSON 等请求体提取器的大小上限为 2 MB。开发和生产分别可用 `REQUEST_TIMEOUT_MS` 和 `REQUEST_BODY_LIMIT` 配置。这个值也是全仓唯一的网络超时：外部调用（微信换码、凭证刷新、审核）都用它，不另设更短的预算；详见[请求与依赖超时](wiki/timeouts.md)。Loco 负责 panic 捕获，生产环境启用安全响应头。
- `/_health` 与 `/_readiness` 保留独立的探针响应。唯一 `GET/POST /webhooks/wechat/apps/{app}` 使用独立的文本确认和空错误体，不复用 Bearer 或 JSON 错误信封。F1 只对精确上传 POST 应用 multipart 独立限体及 60 秒预算。

## 运行与配置

配置的职责分层、诊断边界与改进建议见[配置设计分析](configuration-design.md)。

`config/development.yaml`、`config/production.yaml` 和 `config/test.yaml` 分别定义运行环境。生产环境通过 `DATABASE_URL` 连接 PostgreSQL，通过 `HOST` 设置对外地址。开发和生产用 `PORT` 设置进程监听端口，默认均为 `5150`。Compose 用 `APP_PORT` 设置宿主机的映射端口。测试从 `TEST_DATABASE_URL` 连接独立数据库。

平台只接受 [`settings.platform`](platform-configuration.md)，默认关闭。普通 `start` 先构造全部启用依赖，再在同一事务核对登记与声明，收到提交确认后才挂载运行态。`routes` 和 `task` 仅列出入口，不代表能力已启用。

### 部署级模块开关

Precision Speed 的文字社区是唯一一个可以整组关掉的模块：`settings.products.precision_speed.community.enabled`（环境变量 `PS_COMMUNITY_ENABLED`，默认 `true`）。关闭时 `src/app.rs` 不注册 `/api/v1/apps/{app}/precision-speed/community/**` 整组路由，启动也不为社区装配运行时；请求得到 `404`，因为这里没有这个资源，而不是表示临时故障的 `503`。候选与成绩路由不受影响。

这个开关回答的是「这个部署有没有社区模块」，与 D-10 不冲突。D-10 反对的是同一部署里把某项功能半开着（例如能发布却不能比较），那是产品内的残缺状态；模块级开关是把整个模块连同入口一起拿掉，小程序端必须同步去掉社区 tab、举报入口和所有跳转（小程序仓的源码常量 `communityEnabled`，在 `src/platform/wechat/community-env.ts`，改为 `false` 后重新构建发布；与 Hub 的 `PS_COMMUNITY_ENABLED` 必须同值，两边不做运行期同步）。它不做成环境变量：`app.json` 的 tabBar 是静态配置，weapp-vite 在 Node 里求值生成它的宏时读不到 `import.meta.env`。**不要**把它延伸成社区内部的功能开关；社区内部不设开关。

OpenAPI 由 `cargo api-docs` 静态生成，不随部署配置变化，因此关掉的部署里文档仍列出社区路径，以部署配置为准。

[Redis](platform-configuration.md#可选-redis) 是默认关闭的独立连接能力。显式启用时，平台在登记事务前验证身份和 `PING`；没有消费者，不接入 PostgreSQL、Loco 缓存、队列、会话或 HTTP 探针。

普通 F1 回收任务独立解析同一设置，只装配配置根上的 Local；它不读微信秘密，不写登记或声明。K1 `read`/`clean` 需要受信单次作业绑定，普通 CLI 拒绝。P1 任务清理擦除栅栏，不是跨域或物理对象擦除。

标准 HTTP 启动不加载 `config/scheduler.yaml`。该文件登记了精准测速的[网页采集与桥接作业](wiki/precision-speed.md#新版选站与采集桥接)，以及健康测量与微信双栏同步作业，默认不随启动运行。原生启动不能证明 Linux 镜像、私有持久根重建、回收、网关体限/超时、备份恢复或断电一致性。R3 的封存引用与可靠释放已接入；Linux 私有媒体启用仍需 R8。真实微信、CloudBase 和真机接入由获准的负责人分别验收。
