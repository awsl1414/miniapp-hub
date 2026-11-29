# 在研与尚未启用的能力

[返回功能索引](README.md) · [全局路线图](../miniapp-platform-roadmap.md#仍在排队)

以下条目不提供启用命令。活动规格、候选分支、合成回执和旧云行为各有验证范围，不能当当前 Hub 的正式接口。

## 手机号、头像与图片审核

| 能力 | 当前能查到的证据 | 去哪里看计划 |
| --- | --- | --- |
| 手机号（P3） | 有适配与持久化准备记录；P1 响应里的占位不支持实时验证、绑定或解绑。 | [手机号活动规格](../../openspec/changes/add-miniapp-profile-privacy/specs/miniapp-phone-verification/spec.md) · [功能库存](../miniapps/precision-speed/feature-inventory.md#跨应用平台与延后能力) |
| 头像（P2） | P1 有占位，F1 已用合成精确引用验封存和授权，但没有头像写入或读图消费者。 | [资料活动规格](../../openspec/changes/add-miniapp-profile-privacy/specs/miniapp-profile-privacy/spec.md) · [F1 领域交接](../private-file-lifecycle-verification.md#领域接口) |
| 图片审核（M1） | T1 只审核文字。F1 能净化图片；R5 只记录后续事件接缝，标准回调未登记 M1 消费者。 | [内容安全活动规格](../../openspec/changes/add-miniapp-private-content/specs/miniapp-content-safety/spec.md) · [R5 交接](../../openspec/changes/archive/2026-11-30-prepare-wechat-callback-dispatch/verification.md#integration) |

## 客服回复、反馈与订阅消息

| 能力 | 当前能查到的证据 | 去哪里看计划 |
| --- | --- | --- |
| 客服回复（K2） | 仅有适配准备；K1 收到文本不授予出站回复资格。 | [客服活动规格](../../openspec/changes/add-miniapp-support/specs/miniapp-customer-service/spec.md) · [准备记录](../miniapps/precision-speed/feature-inventory.md#跨应用平台与延后能力) |
| 反馈（W1/W2） | 有准备记录；没有正式反馈作业或面向用户的反馈 HTTP。 | [反馈活动规格](../../openspec/changes/add-miniapp-support/specs/miniapp-feedback/spec.md) |
| 一次性订阅（S1/S2） | 仅准备；R5 交接列有事件键，但标准启动未登记。没有已交付的订阅发送或状态收件。 | [订阅活动规格](../../openspec/changes/add-miniapp-subscriptions/specs/miniapp-subscriptions/spec.md) · [R5 交接](../../openspec/changes/archive/2026-11-30-prepare-wechat-callback-dispatch/verification.md#integration) |

## 三渠道服务端告警

正式接线在研，当前主干未装配。范围是服务端维护告警，经 SMTP 邮箱、Telegram Bot、Bark 投递到配置的运维收件人；HTTP 与 SMTP 适配器已有隔离候选（`cbcc9e9`、`699f9e5`，不在本基线），标准触发和投递流程仍由接线变更单独验收。它不属于用户订阅、客服回复或公共发送 API；基线的[会话清理任务](../../src/tasks/purge_miniapp_sessions.rs)只清理并记日志。见[现有观测边界](../architecture.md#日志与埋点)和[运行验收要求](../miniapp-platform-quality-review.md#去重后的问题与验收索引)。接线合入后随同一交付补可验证的运维用法与状态；未经授权不发送真实通知。

## 排行榜与微信云迁移

- **排行榜未交付。** 旧端库存有榜单、对比及发布/撤回的代码证据，当前 Hub 没有接口或可信成绩登记。可选 Redis 的 `PING` 不构成排行验收；本轮 Hub 候选也不使成绩可报送。[待后续立项](../miniapp-platform-roadmap.md#待后续立项) · [榜单与成绩库存](../miniapps/precision-speed/feature-inventory.md#身份榜单和成绩边界)
- **微信云迁移尚未切换。** Hub 已有[匿名候选](precision-speed.md#匿名选站)和[受控社区](precision-speed.md#受控文字社区与举报)，库存还区分客户端候选构建、合成联调 V0、真实双端 V1、库存及身份 V2。不要用某条回环请求成功推断真机、旧库存或旧云可以关闭；没有双写或运行时回退的操作指南。待授权方完成现网承诺、数据权威和切换签收再行动。[功能库存与切换门](../miniapps/precision-speed/feature-inventory.md#直接切换数据权威与关闭条件) · [测速活动任务](../../openspec/changes/add-precision-speed-testing/tasks.md) · [社区活动任务](../../openspec/changes/add-precision-speed-community/tasks.md)
