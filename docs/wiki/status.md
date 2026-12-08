# 功能状态与上线边界

[返回使用指南](README.md) · [通用能力路线图](../miniapp-platform-roadmap.md) · [Precision Speed 需求](../miniapps/precision-speed/README.md)

- **标准启动**：仓库内的正式接线；默认不登记应用，按能力配置后才可用。内部作业和微信专用入口不属于小程序客户端 API。
- **仅受控**：运行证据只覆盖指定夹具或隔离候选，不能用标准配置启用。
- **未交付**：活动 OpenSpec 与路线图记录后续实施范围，不是部署说明。
- **生产启用**：即使已有标准接线，也要核对目标环境、权限、秘密与外部依赖，按[部署验收](deployment.md#迁移启动与验收)和各能力限制逐项确认。

## 微信小程序通用能力

| 能力 | 当前可用范围 |
| --- | --- |
| [服务、探针、日志](local.md) · [部署](deployment.md) | 标准启动需要 PostgreSQL；无应用、Redis 和 OTLP 也能运行。本机开发入口默认实时显示脱敏启动诊断。 |
| [应用登记和会话](applications.md) | 标准入口，默认无应用；真实登录需要本应用的微信凭据。 |
| [本人资料、声明、行权](privacy.md) | 标准入口，按应用启用；非空昵称需[文本审核](content.md#文本内容安全)。 |
| [微信凭证、回调与客服](wechat.md) | 内部稳定凭证、标准回调和文本收件；普通 CLI 无查询或清理权限，可用的正式受管入口尚未交付。 |
| [私有文件](content.md#私有文件) | 标准暂存默认关闭，启用需独占私有 Local 根和业务签发；封存与授权读取不提供通用 HTTP。 |
| [Redis](local.md#可选-redis) | 可选启动连接，无业务读写。 |
| [API 与 Bruno](local.md#api-契约与-bruno) | 可用 `make docs` 独立预览客户端册 `docs/api/openapi.json` 与服务间册 `docs/api/openapi-service.json`；Bruno 离线演练仍需隔离专库。 |
| [示例小程序](miniprogram-demo.md) | 标准入口，按 `product: miniprogram-demo` 登记后提供条目 CRUD；只用于 Bruno 与联调，不发布给小程序客户端，不进生产。 |

## 手机号、头像与图片审核

[本人手机号](privacy.md#验证查看和解绑本人手机号)已接通验证、解绑和获授权的本人副本；域缺省开，但要写出稳定凭证、独立密钥与隐私声明才装配，真实资格、费用与留存须逐应用批准。[本人头像](privacy.md#设置和清除本人头像)及[图片异步审核](content.md#图片异步审核)同样靠依赖齐备后装配（图片审核、私有盘与隐私声明）；已接通私有上传、本人读取、异步审核、受信收敛与释放。普通资料仅在配置该能力时新增真实头像投影。社区仍未接入；生产的微信、网关和私有盘恢复未签收。参见[本人资料规格](../../openspec/specs/miniapp-profile-privacy/spec.md)。

## 客服回复、反馈与订阅消息

程序客服可收规定的文本，不能用 Hub 回复。[R4-CLEAN 固定候选](../verification/r4-clean-fixed-runtime-verification.md)只验证本机数据库角色和入口闭锁，尚无可启用的受管清理、读取或出站权限。没有正式反馈入口、一次性订阅发送或订阅状态收件。参见[客服与反馈进展](../../openspec/changes/archive/2026-12-07-add-miniapp-support/proposal.md)、[订阅进展](../../openspec/changes/archive/2026-12-07-add-miniapp-subscriptions/proposal.md)。

## Precision Speed 小程序

- **匿名选站**：候选需显式启用和当前合格节点；V0 双端受控联调已通过。目录采集、桥接、健康测量与微信双栏同步都是内部调度任务；健康／计量的真实测量写入口与微信双栏读取写入口均已交付、默认关闭且只经回环替身验证，未启用或未产生有效证据时生产候选保持 `503`，真实 AppID、生产调度与 V1 真机也尚未验收。见[新版选站与采集桥接](precision-speed.md#新版选站与采集桥接)。
- **匿名选站路径**：候选现为 `GET /api/v1/apps/{app}/precision-speed/candidates`（该组路径自 `64a3b97`／`7bf820f` 迁入产品命名空间，`5fc690f` 定名为此）。更早的 `/api/v1/apps/{app}/speed-test-candidates` 与改名前的 `/precision-speed/speed-tests/candidates` 均返回 `404`，不读目录也不计配额。前端 `dev@afef8d0` 已对齐。
- **下行来源**：由部署配置 `settings.products.precision_speed.candidates.download_source`（`PS_DOWNLOAD_SOURCE`）决定，取值只有 `direct` 与 `node`，按下载方式命名而不按供应商命名：`direct` 用部署方配置的固定直链（`download_url` / `PS_DOWNLOAD_URL`），地址在响应级 `download.url`，候选不带 `downloadUrl`；`node` 用每条候选所属节点自己的 `/download`，地址在候选的 `downloadUrl`，响应级只有 `{"source": "node"}`。两种方式各只有一条路径，没有回退或混合。该键没有缺省值，启用候选或成绩却没选会拒启，仓库模板的默认值为 `node`；模板的 `PS_DOWNLOAD_URL` 默认空，`direct` 时由启动预检拒绝，逼部署方填自己的地址。换 CDN 只改 `PS_DOWNLOAD_URL`，不改代码也不改取值。两种模式都最多 6 条候选：`node` 从「只发 1 条」改为 6 条，是因为候选级 `downloadUrl` 让下行与上行仍绑定同一节点，客户端已有的并发探测选优才有候选可用。`methodId` 保持 `speedtest-cn-v3`，每条成绩行另记当时的下载方式（`precision_speed_private_rounds.download_source`，取值 `direct` 或 `node`）。端点指纹不含下载部分，既有的健康证据会整体失效一次，等下一轮采集与健康测量重建。见[下行来源（直链或节点）](precision-speed.md#下行来源直链或节点)。
- **候选排序与健康三档**：候选按读侧打分排序（同运营商 > 跨网，其后同市、同省、到用户省份省会的距离、证据新鲜度、健康档位），同分按候选 ID 字典序，同一地域提示下顺序可复现；最终选站仍由客户端按实测延迟定稿。健康结论由二元改为三档：`healthy` 正常入选，`degraded`（TLS 通但业务段没通过）保留并降权，`dead`（DNS/TCP/TLS 不通、写前自检不过，或连续 3 轮只到降档）删证据并留退场标记、永不进候选。健康作业每轮 4 路并行，`health.max_nodes` 默认 16、`health.ttl_ms` 默认 60 分钟（须 ≥ 2 × 覆盖周期）。
- **[公网自查](precision-speed.md#自查本次连接的公网出口)**：Hub 端已随 `f96e8a2` 合入并在真实回环和合成反代验证标准 HTTP、独立限额及日志脱敏；只按可信来源提供，没有独立启用开关，来源无法确认时仍 `503`。小程序候选 `b99e3c9` 已替换旧供应商，默认没有获准传输。真实入口、防旁路、运维脱敏和微信宿主仍待验。
- **目录**：现行版本由网页采集作业按调度写入目录，`precision_speed_catalog_bridge` 推进发布事实与端点技术事实；旧的补导、联网同步、回退、准入与健康任务已退役，`CN.csv` 不再是下发来源。目录定时同步、发现告警和单批审计只有未合入的 D5 隔离候选，不能在现行版本靠加配置启用；生产调度、出站、节点准入、微信合法域名和 V1 另验。见[隔离验收记录](../miniapps/precision-speed/d5-integration-verification.md)。
- **社区**：文字社区 19 条路径 24 个操作已在 `/api/v1/apps/{app}/precision-speed/community` 标准注册，按 `product: precision-speed` 显式绑定；整组可由部署开关 `settings.products.precision_speed.community.enabled`（`PS_COMMUNITY_ENABLED`，默认开启）关闭，关闭时路径不注册、返回 `404`，小程序仓须把源码常量 `communityEnabled` 改为 `false` 并重新构建发布，以去掉社区 tab（见[关闭社区模块](precision-speed.md#关闭社区模块)）。未绑定、停用或仅平台应用在凭据解析前返回 `404`，旧社区根 `/community` 也返回 `404`。举报、队列、详情与处置随 `feat: 举报与维护接口转为正式产品路由` 从 `/test-community-cases/**` 合成夹具迁到 `/reports**` 标准路由，旧夹具前缀返回 `404`；读与处置只对维护角色表内的用户开放，非维护者得 `403`。`/me/context` 的 `can_moderate` 改读同一张表，维护者为 `true`、其他同应用成员为 `false`，撤销后回到 `false`；举报 `POST /reports` 仍对全部登录成员开放。小程序说明页的举报处理入口按该字段显示。话题搜索与聚合已随 `77bd97b` 合入标准册（两条读路径计入上述 19/24），前端 `432b84b` 已通过话题与共享会话的合成组合，真实微信宿主和页面仍未接线。配图、附件、真实库存迁移和生产启用各自待验。
- **新版测速、成绩与榜单**：小程序 `ba2a083` 已在固定首页用合成端口验证新版匿名取站和同站双向完成；默认微信构建没有获准传输，不发 Hub 或节点请求。小程序 `d69a64d` 已接匿名排行页和显式比较消费者，固定发行装配无传输、不会把不可用当空榜。Hub 本工位已把成绩私存读取、删除、公开预览与撤回、匿名榜单与比较接成标准路由（[成绩与榜单接口](precision-speed.md#成绩与榜单接口)），`PUT /me/results/{resultId}` 已按新合同实现，上报默认开启并受部署配置 `settings.products.precision_speed.results.reporting_enabled` 控制（用户无权关闭），上榜与匿名比较不设开关、无条件可用；旧的四张用途登记表与 `consentRevision` 已删除。游客认领（`claim-preview`、`claim`）已在 Hub 侧实现；小程序的游客令牌落盘与认领接线仍未交付，见[暂存设计](../pending-guest-claim-design.md)。前端合流 `5212126` 已验证完整双向轮次自动保留本机，排行与首页共享本机历史和单位；固定微信发行仍不出站，旧云仍为尚未迁移的历史与社区消费者保留。选站成功或单次测量不是报送资格。见[新版选站与采集桥接](precision-speed.md#新版选站与采集桥接)。
- **尚未移除微信云**：当前开发基线仍使用旧云。新版按未发版范围直接替换，不保留旧包兼容、双写或故障回退；真实库存不在本次合成验证处理范围。两个仓库各自验证、独立审查全差异后再合入各自 `dev`，不把合成结果当真机或生产证据。参见[迁移边界](../miniapps/precision-speed/dispatch-plan.md#迁移边界)。
