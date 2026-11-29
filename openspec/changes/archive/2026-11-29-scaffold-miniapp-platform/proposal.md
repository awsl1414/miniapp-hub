# Proposal

## Why

Miniapp Hub 需要一套面向多微信小程序的后端骨架。当前接入对象是 Precision Speed，脚手架需要为后续公共功能、小程序业务和可观测性提供明确的入口。

## What Changes

- 移除 Loco 官方 demo 的邮箱认证路由、用户迁移、邮件模板、示例任务、示例 worker 和配套测试。
- 保留 Loco 应用注册和生成器的接入点，划分平台、Precision Speed、外部集成与基础设施目录。
- 提供健康和就绪检查、结构化请求日志以及按小程序归属记录业务事件的统一入口。
- 统一 API 错误响应，并配置请求超时、请求体上限和生产安全响应头。
- 提供开发、测试、生产和调度器配置，以及本地 PostgreSQL 和容器启动说明。

## Capabilities

### New Capabilities

- `platform-runtime`：启动平台、检查服务状态、关联请求日志和按小程序记录业务事件。

### Modified Capabilities

## Impact

- 已有 demo `/api/auth` 路由退出脚手架。仓库中的 demo 用户迁移移除，已存在的数据库通过独立的数据迁移流程管理。
- Loco 应用注册、Cargo 工作区、环境配置、容器配置与项目文档将一起调整。
