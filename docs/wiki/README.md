# Miniapp Hub 功能使用 Wiki

- **开发接入**：先[启动本地服务](local.md#本地启动)，再跑 [Bruno 合成用例](local.md#api-契约与-bruno)，按需阅读[会话](applications.md#登录与会话)、[隐私](privacy.md#本人资料与隐私)或 [Precision Speed](precision-speed.md)。
- **日常运行**：看[探针和日志](local.md#探针和日志)、[应用登记与停用](applications.md#应用登记)、[微信回调与客服](wechat.md)、[私有文件回收](content.md#私有文件回收)、[三渠道告警与自检](notifications.md)和[目录更新与回退](precision-speed.md#目录更新与回退)。
- **问题排查**：从[故障速查](local.md#故障速查)确认是没启动、没启用还是请求失败，再到相应功能页核对前置和恢复方式。

## 功能状态

首版按 `9c3040c8b6c9f38144689880ef754f99d609fe1f` 核对。**标准入口**指普通 Loco 启动可用或可显式启用；**内部**指组件或任务，无独立客户端接口；**受控**指只在夹具或受控装配中可复现；**在研**指还不能按现有主干接入。前三种状态均不代表生产已启用。

| 功能 | 状态与使用入口 |
| --- | --- |
| 本地服务、PostgreSQL、探针、日志和追踪 | [标准入口；OTLP 默认关闭](local.md) |
| API 文档、隔离验证和 Bruno | [开发工具](local.md#api-契约与-bruno)；写用例必须用 [R0 专库](local.md#postgresql-与隔离验证) |
| 应用登记、兑换登录、本人查询、当前会话撤销和清理 | [标准入口；默认无应用](applications.md) |
| 微信稳定凭证、唯一安全回调 | [内部凭证；回调是标准入口，均需显式启用](wechat.md) |
| 程序客服文本收件、查询与清理 | [标准收件；查询和清理仅受控](wechat.md#客服收件与维护) |
| 本人昵称、声明、同意、本人副本与擦除 | [标准入口；默认关闭](privacy.md#本人资料与隐私) |
| 私有上传、净化、封存和回收 | [标准上传；内部文件生命周期，默认关闭](content.md#私有文件) |
| 文本内容安全 | [内部同步审核，默认关闭](content.md#文本内容安全) |
| Redis | [内部连接能力，默认关闭，无业务消费者](local.md#可选-redis) |
| Precision Speed 选站、目录和离线归属 | [标准候选入口默认关闭；内部目录任务和可选归属](precision-speed.md#匿名选站) |
| Precision Speed 文字社区、举报和维护 | [仅受控；标准启动无路由](precision-speed.md#受控文字社区与举报) |
| 手机号、头像、图片审核 | [在研；占位或内部准备](status.md#手机号头像与图片审核) |
| 客服回复、反馈、订阅消息 | [在研；未正式接线](status.md#客服回复反馈与订阅消息) |
| 三渠道告警 | [内部 Loco 任务；已接线、默认关闭，生产启用未签](notifications.md) |
| 排行榜、微信云迁移 | [排行榜未交付、迁移未切换](status.md#排行榜与微信云迁移) |

## 查证入口

方法、路径和数据格式查 [OpenAPI](../api/openapi.json)，挂载范围查[接口清单](../api/README.md#接口范围)，行为和验收场景查[主规格](../../openspec/specs/)。默认值以[环境模板](../../config/)和[平台配置](../platform-configuration.md)为准。各页的验证命令使用合成数据，历史实跑范围见[平台路线图](../miniapp-platform-roadmap.md#交付与验证覆盖)及对应归档；较旧文档中的状态以其标明的提交为准。全局计划仍看[平台路线图](../miniapp-platform-roadmap.md)，本 Wiki 只说明怎么使用和排查现有能力。
