# Proposal

## Why

Precision Speed 已在小程序和 CloudBase 实现社区业务，并有本地契约回归。Miniapp Hub 已提供应用内会话，但没有社区 HTTP 接口；先在受控环境验证 Hub 能承接现有流程，再决定是否切换真实身份、数据和流量。

## What Changes

- 在 `/api/v1/apps/{app}/community` 提供文字帖子、回复、作者视图、举报及维护下架，复用 Hub 应用身份和会话。
- 承接有序话题、私有图片上传及异步审核、短期读图、可选测速附件，并保留公开、作者和案件三个独立可见范围。
- 为现有小程序增加可选 Hub 适配路径，默认保留 CloudBase；验证两端契约、异常恢复和版本回退。不变更既有 CloudBase RPC 或 Hub 会话契约。
- 不新增点赞、排行、测速调度；不部署、不迁移真实数据或身份、不启用生产流量，不承诺不停机切换。

## Capabilities

### New Capabilities

- `precision-speed-community`: 应用内社区发布与阅读、作者状态、话题、媒体、内容审核与举报维护，以及受控接入和兼容边界。

### Modified Capabilities

无。沿用 `miniapp-sessions`，不增加或改写其响应字段。

## Impact

后续涉及 Hub 的 Precision Speed 社区域、Loco HTTP 路由、PostgreSQL 迁移、微信审核和私有存储适配、OpenAPI 及隔离测试，以及小程序社区运行时、适配测试和客户端变更规格。与测速 Run 协调共享注册和依赖文件，分工与签收见 `dispatch-plan.md`。
