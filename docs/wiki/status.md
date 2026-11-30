# 功能状态与上线边界

[返回使用指南](README.md) · [通用能力路线图](../miniapp-platform-roadmap.md) · [Precision Speed 需求](../miniapps/precision-speed/README.md)

标准入口是当前服务可用或可按说明启用；内部操作不能当客户端接口。受控演练不授予生产权限。

## 微信小程序通用能力

| 能力 | 当前可用范围 |
| --- | --- |
| [服务、探针、日志](local.md) · [部署](deployment.md) | 标准启动需要 PostgreSQL；无应用、Redis 和 OTLP 也能运行。本机开发入口默认实时显示脱敏启动诊断。 |
| [应用登记和会话](applications.md) | 标准入口，默认无应用；真实登录需要本应用的微信凭据。 |
| [本人资料、声明、行权](privacy.md) | 标准入口，按应用启用；非空昵称需[文本审核](content.md#文本内容安全)。 |
| [微信凭证、回调与客服](wechat.md) | 内部稳定凭证、标准回调和文本收件；查询及清理仅供受信维护，不对外。 |
| [私有文件](content.md#私有文件) | 标准暂存，需业务签发；封存与授权读取不提供通用 HTTP。 |
| [Redis](local.md#可选-redis) | 可选启动连接，无业务读写。 |
| [三渠道告警](notifications.md) | 受管任务，默认关闭；生产真实送达与调度尚未签收。 |
| [API 与 Bruno](local.md#api-契约与-bruno) | 可用 `make docs` 独立预览 OpenAPI；Bruno 离线演练仍需隔离专库。 |

## 手机号、头像与图片审核

[本人手机号](privacy.md#验证查看和解绑本人手机号)已接通验证、解绑和获授权的本人副本，默认关闭；真实资格、费用、密钥与留存须逐应用批准。[本人头像](privacy.md#设置和清除本人头像)及[图片异步审核](content.md#图片异步审核)按应用默认关闭；已接通私有上传、本人读取、异步审核、受信收敛与释放。普通资料仅在配置该能力时新增真实头像投影。社区仍未接入；生产的微信、网关和私有盘恢复未签收。参见[本人资料规格](../../openspec/specs/miniapp-profile-privacy/spec.md)。

## 客服回复、反馈与订阅消息

程序客服可收规定的文本，不能用 Hub 回复。[R4-CLEAN 固定候选](../verification/r4-clean-fixed-runtime-verification.md)只验证本机数据库角色和入口闭锁，尚无可启用的受管清理、读取或出站权限。没有正式反馈入口、一次性订阅发送或订阅状态收件。参见[客服与反馈进展](../../openspec/changes/add-miniapp-support/proposal.md)、[订阅进展](../../openspec/changes/add-miniapp-subscriptions/proposal.md)。

## 三渠道服务端告警

接线已交付、默认关闭；按[告警页](notifications.md)配置与自检。隔离检查不代表 Linux/systemd 实机、真实服务授权或送达已验收。

## Precision Speed 小程序

- **匿名选站**：候选需显式启用和获准健康节点；V0 双端受控联调已通过。目录维护和[节点健康检查](precision-speed.md#节点健康检查)是内部任务；健康作业默认关闭，生产调度与 V1 真机尚未验收。
- **目录同步与发现告警候选**：隔离验证覆盖固定源接缝、只列调度、逐渠道持久审计和单批只读查询；未合入或启用。值守查询只需独立读权限，生产调度和出站另需授权。告警不代表节点准入、微信合法域名或 V1 已签收。见[候选用法](precision-speed.md#目录调度与发现通知候选)和[验收记录](../miniapps/precision-speed/d5-integration-verification.md)。
- **社区**：当前 `dev` 仍仅受控。R7 隔离候选已通过标准启动、同应用文字和作者 API、合成库存迁移及 OpenAPI 验证，默认关闭且尚未合入；举报和维护仍只在受控夹具。见[候选用法](precision-speed.md#受控文字社区与举报)和[验证记录](../miniapps/precision-speed/r7-runtime-verification.md)。[R7+B2 标准组合](../miniapps/precision-speed/r7-b2-runtime-verification.md)的启动、合成迁移、14 个操作和定向 Bruno 已验；工作区 P2 擦除 `408` 阻断合入，不能视为标准部署可用；[B3 图片 4.1](../miniapps/precision-speed/b3-reservation-verification.md)已验证域内原子预留和已知槽位的精确停写；[B3 送审与取图](../miniapps/precision-speed/b3-live-use-verification.md)已通过 8 项隔离联调，[独立公开事务](../miniapps/precision-speed/b3-publication-verification.md)已通过专测和两项窄回归。[隔离读图](../miniapps/precision-speed/b3-image-read-verification.md)已验公开图和已绑定本人图，案件图仍关闭。未验整批九图吞吐、完整图片生命周期或全局停写；标准启动仍无社区图片 HTTP 或客户端启用方式。[F7 话题候选](../miniapps/precision-speed/c2-f7-loopback-verification.md)已通过固定双仓本机真实 HTTP；[B4 测速附件](../miniapps/precision-speed/b4-attachment-admission-verification.md)仅验证合成登记下的输入准入与裁剪，未接发帖或公开读取。正式页面、附件事务、真实库存迁移和生产启用分别待验。
- **成绩页面接线候选**：隔离前端的首页、排行和历史详情已接同一 Hub 装配入口，默认仅匿名测速和本机历史，远端成绩未启用；真实微信会话、资格及历史关联仍待验。现网旧榜单不受影响，选站成功、单次测速和 Redis 连通都不是报送资格。见[候选证据与启用门](../miniapps/precision-speed/dispatch-plan.md#第三批按能力同步到-orca-前端项目)。
- **尚未切换微信云**：现网上仍承诺的旧包和库存需维持原有行为。切换前分别核验真机体验、原有数据权威、身份与未确认写入、旧包过渡及关停条件。不要因为[合成候选](precision-speed.md#匿名选站)或[受控社区](precision-speed.md#受控文字社区与举报)可用就关闭旧服务、双写或向另一后端重放未知结果。参见[单写切换与关停](../miniapps/precision-speed/README.md#单写切换与关停)。
