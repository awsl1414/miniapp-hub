# Proposal

## Why

Precision Speed 已在小程序和 CloudBase 实现社区业务，并有本地契约回归。Miniapp Hub 的 [B1 文字与维护](../../specs/precision-speed-community/spec.md) 已在受控夹具验收，但标准启动不装配社区。后续先完成正式接线及独立场景，再决定是否切换真实身份、数据和流量。

## What Changes

- R7 将 B1 接入标准初始化及共用 T1，并直接更新重提、真实 DTO、下架后作者删除及留存合同；不保留旧 DTO 或接口。
- 承接有序话题、私有图片上传及异步审核、短期读图、可选测速附件，并保留公开、作者和案件三个独立可见范围。
- 为现有小程序增加可选 Hub 适配路径，默认保留 CloudBase；验证两端契约、异常恢复和版本回退。不变更既有 CloudBase RPC 或 Hub 会话契约。
- 不新增点赞、排行、测速调度；不部署、不迁移真实数据或身份、不启用生产流量，不承诺不停机切换。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `precision-speed-community`：R7 受控接线与契约切换，随后追加话题、媒体、附件及客户端联验。沿用 `miniapp-sessions`，不增加其字段。

## Impact

后续涉及 Hub 的 Precision Speed 社区域、Loco HTTP 路由、PostgreSQL 迁移、微信审核和私有存储适配、OpenAPI 及隔离测试，以及小程序社区运行时、适配测试和客户端变更规格。与测速 Run 协调共享注册和依赖文件，分工与签收见 `dispatch-plan.md`。
