# 功能状态与上线边界

[返回使用指南](README.md) · [全局路线图](../miniapp-platform-roadmap.md)

标准入口是当前服务可用或可按说明启用；内部操作不能当客户端接口。受控演练不授予生产权限。

| 能力 | 当前可用范围 |
| --- | --- |
| [服务、探针、日志](local.md) · [部署](deployment.md) | 标准启动需要 PostgreSQL；无应用、Redis 和 OTLP 也能运行。 |
| [应用登记和会话](applications.md) | 标准入口，默认无应用；真实登录需要本应用的微信凭据。 |
| [本人资料、声明、行权](privacy.md) | 标准入口，按应用启用；非空昵称需[文本审核](content.md#文本内容安全)。 |
| [微信凭证、回调与客服](wechat.md) | 内部稳定凭证、标准回调和文本收件；查询及清理仅供受信维护，不对外。 |
| [私有文件](content.md#私有文件) | 标准暂存，需业务签发；封存与授权读取不提供通用 HTTP。 |
| [Redis](local.md#可选-redis) | 可选启动连接，无业务读写。 |
| [Precision Speed](precision-speed.md) | 标准候选需显式启用和获准健康节点；目录维护和[节点健康检查](precision-speed.md#节点健康检查)是内部任务；健康默认关闭，生产调度与 V1 未验；文字社区及维护仅受控。 |
| [三渠道告警](notifications.md) | 受管任务，默认关闭；生产真实送达与调度尚未签收。 |
| [API 与 Bruno](local.md#api-契约与-bruno) | 查请求契约和运行离线演练。 |

## 手机号、头像与图片审核

[本人手机号](privacy.md#验证查看和解绑本人手机号)已接通验证、解绑和获授权的本人副本，默认关闭；真实资格、费用、密钥与留存须逐应用批准。[本人头像](privacy.md#设置和清除本人头像)及[图片异步审核](content.md#图片异步审核)按应用默认关闭；已接通私有上传、本人读取、异步审核、受信收敛与释放。普通资料仅在配置该能力时新增真实头像投影。社区仍未接入；生产的微信、网关和私有盘恢复未签收。参见[本人资料规格](../../openspec/specs/miniapp-profile-privacy/spec.md)。

## 客服回复、反馈与订阅消息

程序客服可收规定的文本，不能用 Hub 回复。没有正式反馈入口、一次性订阅发送或订阅状态收件。参见[客服与反馈进展](../../openspec/changes/add-miniapp-support/proposal.md)、[订阅进展](../../openspec/changes/add-miniapp-subscriptions/proposal.md)。

## 三渠道服务端告警

接线已交付、默认关闭；按[告警页](notifications.md)配置与自检。隔离检查不代表 Linux/systemd 实机、真实服务授权或送达已验收。

## 排行榜与微信云迁移

- **排行榜未交付**：现网旧榜单与 Hub 的匿名测速相互独立；选站成功、一次测速结果和 Redis 连通都不是成绩报送资格。参见[路线图](../miniapp-platform-roadmap.md#待后续立项)。
- **尚未切换微信云**：现网上仍承诺的旧包和库存需维持原有行为。切换前分别核验真机体验、原有数据权威、身份与未确认写入、旧包过渡及关停条件。不要因为[合成候选](precision-speed.md#匿名选站)或[受控社区](precision-speed.md#受控文字社区与举报)可用就关闭旧服务、双写或向另一后端重放未知结果。参见[功能库存与切换门](../miniapps/precision-speed/feature-inventory.md#直接切换数据权威与关闭条件)。
