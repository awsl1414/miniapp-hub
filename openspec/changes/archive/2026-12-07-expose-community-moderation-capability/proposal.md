# Proposal

## Why

举报队列、案件详情与处置都按 `precision_speed_community_moderation_maintainers` 角色表授权，非维护者得 `403`；但 `GET /me/context` 的 `canModerate` 恒为 `false`，前端无法判断谁能进入维护流程，只能盲发请求再从 `403` 反推。真实维护者也会被误判为无权限。

## What Changes

- `GET /api/v1/apps/{app}/precision-speed/community/me/context` 的 `canModerate` 改为读当前应用的维护角色表，与队列和处置的授权同源。
- 不改变举报本身：`POST /reports` 仍对所有登录同应用成员开放，不受维护角色限制。
- 不改变队列、详情与处置的授权判定，也不改变它们的 `401`／`403`／`404` 行为。
- OpenAPI 描述补充字段语义；Bruno 维护者上下文用例改为断言 `true`。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `precision-speed-community`：新增维护能力声明要求，`canModerate` 与维护授权读同一张角色表。

## Impact

影响社区 `me/context` 读取路径、`docs/api/openapi.json`、Bruno 维护套件与 Hub 使用／状态说明。授权边界、举报入口和案件数据范围不变；前端消费该字段属于小程序仓后续工作，不在本变更内。
