# Proposal

## Why

Precision Speed 已在小程序和 CloudBase 实现社区业务，并有本地契约回归。Miniapp Hub 的 [B1 文字与维护](../../specs/precision-speed-community/spec.md) 已在受控夹具验收，但标准启动不装配社区。目标按应用的 Precision Speed 静态绑定接标准路由；真实身份、数据和切流另授权。

## What Changes

- R7 将文字、回复和作者接入 `/api/v1/apps/{app}/precision-speed/community` 与共用 T1，仅沿用产品应用总开关，并直接更新重提、真实 DTO、下架后作者删除及留存合同；不保留旧 DTO 或接口。
- 承接有序话题、私有图片上传及异步审核、短期读图、从已确认 Hub 本人私存成绩单独确认的可选附件，并保留公开、作者和案件三个独立可见范围。
- 新目标包与受控目标候选的社区只接 Hub。缺少可信配置、能力关闭或故障时停止受影响路径，结果不明的动作仅由原主体在原 Hub 授权查证。不增加旧 RPC／DTO 兼容、双后端开关、回退、双写或跨后端重放。旧发布包、旧库与另授权的过渡运维不进入目标链路；不改变旧包的既有契约或 Hub 会话契约。
- 不新增点赞、排行、测速调度；不部署、不迁移真实数据或身份、不启用生产流量，不承诺不停机切换。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `precision-speed-community`：R7 受控接线与契约切换，随后追加话题、媒体、附件及前端独立消费与 C3 完全退云。沿用 `miniapp-sessions`，不增加其字段。

## Impact

后续涉及 Hub 的 Precision Speed 社区域、Loco HTTP 路由、PostgreSQL 迁移、微信审核和私有存储适配、OpenAPI 及隔离测试，以及小程序社区运行时、适配测试和客户端变更规格。与测速 Run 协调共享注册和依赖文件，分工与签收见 `dispatch-plan.md`。

历史回环只保留证据；各仓分别最短验证，前端真机由用户手测。全部实现收口后每仓各一次全差异独立审查；不做 C4 或双仓联调。
