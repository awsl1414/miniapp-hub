# Design

## Context

当前仓库使用 Loco 和 PostgreSQL，现成入口是邮箱认证 starter。Precision Speed 是当前唯一的小程序。项目仍处于初始化阶段，仓库中的示例迁移和夹具可以移除。

## Goals / Non-Goals

**Goals**

- 提供可启动的项目骨架，明确平台能力、各小程序、外部集成和基础设施的归属。
- 沿用 Loco 的监控路由、请求 ID、结构化日志、工作进程、任务和迁移扩展点。
- 为 Precision Speed 提供业务目录和可归因的埋点。

**Non-Goals**

- 实现微信登录、支付、测速和数据库租户隔离。
- 部署日志采集服务，或者修改现有 PostgreSQL 数据。

## Decisions

- `src/platform` 容纳共享业务，`src/miniapps/precision_speed` 容纳 Precision Speed 特有业务，控制器按入口归类。持久化模型继续使用 Loco 的 `src/models`，迁移集中在 `migration`。
- 保留 Loco 的日志订阅器和请求 ID 中间件。应用请求日志使用匹配路由模板，记录状态、耗时和请求 ID。业务埋点通过 `tracing` 单独输出事件名和小程序标识。
- `/api/` 的失败响应使用共享 DTO。HTTP 状态和协议头继续由框架和 handler 决定。应用层提供公开业务错误入口，并对 5xx 使用通用详情。请求超时、请求体限制、panic 捕获和安全响应头沿用 Loco 中间件。
- 开发环境使用本地数据库，测试环境仅从 `TEST_DATABASE_URL` 读取覆盖值。示例 Compose 启动两套独立数据库供开发和测试使用。
- 移除源码中的示例迁移后，用空迁移列表启动新数据库。保留生成器所需的注入点。

## Risks / Trade-offs

- 曾运行过 demo 的数据库可能保留旧表和迁移记录。脚手架验证使用新 PostgreSQL 数据库，已应用迁移的环境需要按自身记录处理。
- 业务事件初始存储在应用日志中。外部采集、保留期限和告警策略由部署配置决定。
