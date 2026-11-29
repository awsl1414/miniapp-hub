# 后端架构

Miniapp Hub 使用一个 Loco 应用承载多个微信小程序。当前唯一的小程序是 Precision Speed。Rust 模块名为 `precision_speed`，接口文档和业务事件使用 `precision-speed`。

当前应用只注册 Loco 的 `/_ping`、`/_health` 和 `/_readiness`。Precision Speed 和平台的业务接口会通过对应的 OpenSpec 变更接入。下表给出新增代码的归属。

## 代码归属

| 目录 | 职责 |
| --- | --- |
| `src/app.rs` | 注册 Loco 路由、中间件、任务和 worker。 |
| `src/controllers/` | 按平台、小程序、管理端和回调组织接口。控制器解析请求、调用业务方法并返回 DTO。 |
| `src/platform/` | 小程序识别以及各应用共用的登录、用户、支付、存储、通知和反馈能力。 |
| `src/miniapps/` | 各小程序特有的业务。Precision Speed 的测速、历史和排行放在 `precision_speed/` 下。 |
| `src/models/` 与 `migration/` | Loco 模型和数据库迁移。数据库实体由 SeaORM 生成到 `src/models/_entities/`。 |
| `src/integrations/` | 将微信等外部服务的协议和数据适配为项目内部类型。 |
| `src/dtos/` 与 `src/openapi.rs` | 共享 API DTO 和 OpenAPI 注册入口。分页字段与 Loco 保持一致。 |
| `src/middleware/` 与 `src/telemetry/` | 请求日志、请求关联和小程序业务埋点。 |
| `src/initializers/`、`src/workers/`、`src/tasks/` | Loco 的启动初始化、后台工作和管理任务。 |
| `tests/` | 按请求、模型、平台、小程序和隔离组织验证。 |

新增 Controller、Model、Worker 或 Task 时，从 `cargo loco generate` 开始。生成器会修改 `src/app.rs` 和模块声明。按业务归属整理生成的文件后，用 `cargo loco routes` 核对路由。数据库行为放进 Loco 模型方法，跨应用共用的业务规则放进平台模块。

## 日志与埋点

- Loco 的日志订阅器输出到标准输出。开发环境使用紧凑格式，生产环境使用 JSON，可用 `LOG_LEVEL` 调节级别。
- 请求完成日志 `http_request_completed` 包含 HTTP 方法、路由模板、请求 ID、状态码和毫秒耗时。路由模板可以聚合访问，查询参数、请求体和动态路径值不会进入这条日志。客户端可将响应中的 `x-request-id` 用于问题定位。
- 在业务动作确认完成的位置调用 `telemetry::record_event`，传入 `Application` 和代码定义的稳定事件名。日志通过 `app` 和 `event` 两个字段聚合。请求内产生的业务事件共用当前请求的日志跨度。

## 链路追踪规划

当前 `http_request` span 和 `x-request-id` 用于关联本进程中的日志。分布式追踪计划在首个包含 PostgreSQL 或微信调用的业务接口接入时落地，验收覆盖该接口实际调用的依赖。

- **请求入口**由现有中间件创建 OpenTelemetry 服务端 span。受信任的网关和内部服务之间按 W3C Trace Context 传递 `traceparent` 和 `tracestate`。公开入口自行创建链路，避免外部调用者决定采样或加入已有链路。请求日志保留 `request_id`，增加 `trace_id` 与 `span_id`，以便从客户端报错找到整条链路。[W3C Trace Context](https://www.w3.org/TR/trace-context/)
- **PostgreSQL 和微信 API 调用**分别记录子 span，并向支持该协议的内部依赖传递上下文。后台任务接入后，在任务元数据保存发起上下文，执行和重试分别记录 span，便于区分排队时间和执行时间。HTTP 属性使用路由模板、方法和状态码。采集字段排除请求体、查询参数、SQL 绑定值、令牌和用户标识。[OpenTelemetry HTTP 语义约定](https://opentelemetry.io/docs/specs/semconv/http/http-spans/)
- **Span 批量导出**沿用应用的 `tracing` 订阅器，通过 OTLP 发往 OpenTelemetry Collector，同时保留标准输出 JSON 日志。开发环境可全量采样，生产采样率由部署配置。Collector 不可用时业务请求仍可正常服务，本地请求日志继续输出。[OpenTelemetry Rust](https://opentelemetry.io/docs/languages/rust/) · [Collector](https://opentelemetry.io/docs/collector/)

首期以一个真实业务请求验收。用响应的 `x-request-id` 找到日志，再用其中的 `trace_id` 找到同一请求的服务端 span 和依赖子 span。验证依赖超时可定位，以及 Collector 停止时请求仍可完成。

## 错误和请求保护

- `/api` 及其子路径的失败响应使用 `code`、`message` 和 `details`。`HEAD` 响应保留无响应体的 HTTP 语义。框架错误按 HTTP 状态映射为稳定错误码，响应保留 `x-request-id`。预期的业务错误使用 `ApiError::respond`，只传入可公开的详情。服务端失败对客户端返回通用信息。
- 默认请求超时为 5 秒，JSON 等请求体提取器的大小上限为 2 MB。开发和生产分别可用 `REQUEST_TIMEOUT_MS` 和 `REQUEST_BODY_LIMIT` 配置。Loco 负责 panic 捕获，生产环境启用安全响应头。
- `/_health` 与 `/_readiness` 保留独立的探针响应。指标可从请求日志聚合，日志采集、留存和告警由部署环境配置。

## 运行与配置

`config/development.yaml`、`config/production.yaml` 和 `config/test.yaml` 分别定义运行环境。生产环境通过 `DATABASE_URL` 连接 PostgreSQL，通过 `HOST` 设置对外地址。开发和生产用 `PORT` 设置进程监听端口，默认均为 `5150`。Compose 用 `APP_PORT` 设置宿主机的映射端口。测试从 `TEST_DATABASE_URL` 连接独立数据库。

调度器配置在 `config/scheduler.yaml`。添加实际任务后，用 `cargo loco scheduler --config config/scheduler.yaml --list` 检查任务。部署定时任务时显式指定该配置。
