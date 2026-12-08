# 微信小程序通用能力路线图

本页记录多个微信小程序可以复用的能力和下一步。Precision Speed 的测速、社区、榜单和退云由[精准测速需求与迁移路线](miniapps/precision-speed/README.md)维护。使用方式和生产启用限制见[使用指南](wiki/README.md)和[功能状态](wiki/status.md)。隔离候选、未验门与接管入口见[通用能力阶段交接](verification/platform-stage-handoff.md)。

## 阶段划分

通用能力按依赖分五段。前两段已收口，后三段按需推进；任何阶段只在该阶段全部能力通过各自外部门后才签收，不用单个切片代替整阶段。

```
A 契约与配置边界（横切）        ── 已收口
B 平台基座                      ── 已收口
C 可信执行 R4（CLEAN → READ）    ── PS 关键路径
D 业务通道（K2/W1/W2/S1/S2）     ── 后续路线图，与 PS 解耦
E 运维与部署（R8/R11）           ── R8 属 PS 关键路径，R11 后续
```

## 已收口阶段

<a id="交付与验证覆盖"></a>
以下两段是已交付并通过验收的通用能力，按阶段列出交付边界与证据。

### A · 契约与配置边界

所有阶段共用同一套配置模型、路由命名和 OpenAPI 分册，避免每个能力重复定义边界。

| 功能 | 交付边界与证据 |
| --- | --- |
| 无副作用配置预检 `config-check` | 不建数据库连接、不取应用秘密、不读作业资源、不联网、不写入；按目标进程校验公共结构与静态约束，只输出脱敏结果。组合验收 9 例，哨兵连接 0、私有根未建、无泄漏 |
| AppID 严格校验 | 首尾空白、NUL、空值直接拒绝，不静默裁剪；不猜产品绑定 |
| 生产迁移与 HTTP 副本权限分离 | 迁移角色有 DDL，HTTP 角色无 DDL；`production.yaml` 固定 `auto_migrate: false` 不被环境变量覆盖。组合验收：迁移角色 25 条记录/37 表，HTTP 角色建表被拒，双探针 200，HTTP 窗口应用侧 DDL 0 |
| 应用—产品显式绑定 | `settings.platform.apps[].product` 显式声明，不从路由键或 AppID 文本猜；未登记、停用、仅平台应用访问产品路径 404，同产品两应用错会话 401 |
| OpenAPI 标准与服务间两册 | 标准客户端 32 操作、服务间回调 2 操作，两册不相交、`operationId` 全局唯一；受控册已退役 |
| 资料副本与擦除路径 | `/platform/privacy/data`，旧 `/me/personal-data` GET/DELETE 均 404 无重定向，确认头必需，`no-store`，204 空 body |

规格：[运行主规格](../openspec/specs/platform-runtime/spec.md) · [资料主规格](../openspec/specs/miniapp-profile-privacy/spec.md) · 变更 [align-hub-api-and-config](../openspec/changes/archive/2026-12-07-align-hub-api-and-config/proposal.md)

### B · 平台基座

任何小程序接入后立刻可用的最小能力集，逐应用能力开关控制，默认关闭。

| 功能 | 已交付边界与证据 |
| --- | --- |
| 平台运行态与应用会话 | 标准启动统一装配、应用登记、微信登录、当前会话查询和撤销。[运行主规格](../openspec/specs/platform-runtime/spec.md) · [统一装配验收](../openspec/changes/archive/2026-11-29-unify-platform-runtime/verification.md) · [会话主规格](../openspec/specs/miniapp-sessions/spec.md) |
| 微信凭证、回调和程序客服收件 | 稳定凭证仅供内部消费；唯一安全回调按应用和事件分派。K1 支持文本收件，不授予回复权限。[微信主规格](../openspec/specs/wechat-openapi-foundation/spec.md) · [回调验收](../openspec/changes/archive/2026-11-30-prepare-wechat-callback-dispatch/verification.md) · [客服主规格](../openspec/specs/miniapp-customer-service/spec.md) |
| 资料与隐私 | 本人昵称、隐私声明与同意、本域副本及擦除已交付。P3 本人手机号验证和解绑，合法绑定的完整号仅出现在本人副本；P2 本人头像上传、异步审核和可靠释放。手机号与头像默认关闭。[资料主规格](../openspec/specs/miniapp-profile-privacy/spec.md) · [手机号主规格](../openspec/specs/miniapp-phone-verification/spec.md) · [头像验收](profile-avatar-verification.md) |
| 内容审核和私有文件 | T1 文本审核，F1/R3 私有暂存、净化、授权读取、精确引用和回收；M1 图片异步审核及内部按次取图，已有头像消费者，没有通用客户端送审、下载入口。[审核主规格](../openspec/specs/miniapp-content-safety/spec.md) · [文件主规格](../openspec/specs/miniapp-private-files/spec.md) · [文件生命周期验收](private-file-lifecycle-verification.md) |
| 运维基础能力 | Redis 是可选连接，尚无业务消费者。会话清理只由调度作业执行，失败只体现为任务退出码；原先的 SMTP、Telegram、Bark 三路告警已随通知子系统退役，待发告警与配置检查任务不再注册。[调度配置](../config/scheduler.yaml) |

受控证据不替代生产签收。最初的对账覆盖、问题编号和冻结基线保存在 [F1 后质量审查](archive/miniapp-platform-quality-review.md)；Precision Speed 的受控 B1 证据见[社区主规格](../openspec/specs/precision-speed-community/spec.md)及[受控社区归档](../openspec/changes/archive/2026-11-29-add-precision-speed-community-controlled/proposal.md)，不属于通用功能交付。

## Precision Speed 关键路径

以下通用能力被 Precision Speed 的社区功能直接依赖，**不属于可裁剪的后续路线图**。依据见 [Precision Speed 需求](miniapps/precision-speed/README.md)：「可信维护和清扫另等 R4，媒体实地部署另等 R8」。

| 能力 | PS 的哪个功能依赖它 | 当前状态与阻塞门 |
| --- | --- | --- |
| **R4 可信执行（CLEAN）** | 社区举报维护、B3 案件图保留与释放、图片可信清扫 | `2670302` 已合入默认关闭的固定入口 `trusted-clean` 与迁移 `m20261130_120425_miniapp_trusted_job_clean`，闭锁原因为「未验证受管身份和私有凭据交付」。缺获准非生产 Linux/systemd、两个真实非 root 执行身份、私有凭据交付、真实 `TERM`、截止等号、COMMIT 确认丢失。普通 CLI 或默认调度器不自动获得权限。 |
| **R4 可信执行（READ）** | 社区案件图受限正文读取 | 未实施。依赖 CLEAN 通过；需限时认证通道、交付前复验、撤权排序。不能证明最终排序则保持关闭。 |
| **R8 部署与私有媒体启用** | 社区配图生产启用、真实 HTTPS 拉图、盘库一致恢复 | 仅静态准备。需验证非 root 独占持久盘、网关限体、空卷和保留卷、数据库停恢复、重建、回收及 PostgreSQL 与私有盘的一致恢复；两台仅内网宿主仍缺独立可信的严格 SSH 主机校验证据。未验收不启用 M1/P2 等私有媒体消费者。**本阶段假定单机本地盘**；需要多副本时先按「待后续立项」的 S3 条目换存储，不把本地盘当作可扩展方案。 |

## 待实现

<a id="待交付与启用门"></a>
以下能力已规划但未交付。与 Precision Speed 当前功能解耦，可按实际场景优先级推进。

| 能力 | 前置与验收边界 |
| --- | --- |
| **帖子发布后推送订阅消息** | 依赖 R4 的同应用出站授权与 S1 一次性订阅发送能力。业务事实由社区 B3 发布事务的已提交公开事实提供（`ImagePostPublicationSource` 形状），只在发布提交后最多一次触发，停发送不回滚发布。需逐应用核获批模板、类目、字段、额度与回执形态；真实发送前核 R4 独立出站授权。S1 未交付前该功能保持关闭。 |
| **S1 一次性订阅发送** | 等 R4 和可靠的已提交业务事实，联验授权意向及一次发送。发生时间按发布末次业务门的数据库时刻计，向下取整至秒，24 小时与原意向取早、严格小于；不能证明回拨不复活则拒绝。未知不补发，也不等于发布事务失败。 |
| **S2 订阅回执** | 取 S1 的持久受理快照，经 R5 唯一回调按同应用可靠 ID 关联，不做猜配。[标准登记隔离候选](verification/s2-standard-registration-verification.md)未合入，**真正 COMMIT 确认未知仍是硬门**；模板、落地页、额度和真实回执资格逐应用验收。 |
| **K2 客服回复** | 等 R4 的可信操作者与独立回复权限；核验会话窗口、额度及未知结果不补发。收件成功不代表回复资格；K1 只交付文本收件。 |
| **W1 反馈同步** | 代码侧未实施：`src/platform/feedback/` 只有 `.gitkeep`。等 R4 的三向分权，交付分页同步、受控查询及留存清理，全程无公开 HTTP。 |
| **W2 反馈附件** | 依赖正式 W1 父记录和 R3 净化端口，只做按需净化输出，不新增客户端入口。 |
| **R11 合成夹具与工程清理** | 部分完成：原生等效／F1 受控 Rust 与 Bruno 证据已留，但 R11 对照的 `complete` 预期 `202`、实际 `408` 另存，未签 Linux 目标实跑或全量合流。收口先核原生／替换两套清单与真实调用方，保留真实失败，不为清理删 Loco 注入钩子或仍用的合同。 |

逐条的状态、证据位置、阻塞门和解锁条件见[阶段交接「已规划但未完成」](verification/platform-stage-handoff.md#已规划但未完成)。

## 待后续立项

| 触发场景 | 可复用范围与前置 |
| --- | --- |
| 需要跨域账户注销、全量副本或法定保留 | 先确定哪些业务域须终止处理、逐域副本范围、重注册、证据和财务保全、备份恢复及期限。P1 只覆盖资料隐私域。 |
| 线下物料、邀请或站外渠道 | 小程序码、`scene` 解析、URL Link。先核应用主体及发布版本；落地资源仍按权限读取。[小程序码](https://developers.weixin.qq.com/miniprogram/dev/server/API/qrcode-link/qr-code/api_getunlimitedqrcode.html) · [URL Link](https://developers.weixin.qq.com/miniprogram/dev/server/API/qrcode-link/url-link/api_generateurllink.html) |
| 开始收费 | 商品定性后分别选择普通小程序支付或虚拟支付，核对商户、AppID、商品和主体资格，另立交易、履约、退款与对账验收。[普通支付](https://pay.wechatpay.cn/doc/v3/merchant/4012791911) · [虚拟支付](https://developers.weixin.qq.com/miniprogram/dev/server/API/VirtualPayment/) |
| 外部商家授权代运营或代收款 | 第三方授权及代登录，代收款另立服务商能力；各应用、权限集和商户分别隔离及撤销。[开放平台授权](https://developers.weixin.qq.com/doc/oplatform/Third-party_Platforms/2.0/getting_started/how_to_read.html) · [支付服务商指引](https://pay.wechatpay.cn/doc/v3/partner/4012069859) |
| 同一主体的小程序需要关联账号 | 核对开放平台绑定，按 `UnionID` 的平台账号作用域设计关联、冲突和解除，不改变各应用的数据访问边界。[UnionID 机制](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/union-id.html) |
| K2 落地后需要多轮会话、转人工或主动撤回 | 先有 K2 的真实回复资格与持久会话，再立独立会话模型、留存和撤回语义；不复用 K1 收件去重账本当会话。 |
| 任何要求客户端直接提交、查询或上传反馈的阶段 | **当前明确不做**：反馈全程走可信作业身份与微信侧接口，[客服与反馈设计](../openspec/changes/archive/2026-12-07-add-miniapp-support/design.md)禁止公开 HTTP；确需客户端入口时先改规格再立新变更。 |
| 任一应用第一次真实申请订阅模板、提额或按类目换模板 | 逐应用核类目、字段、模板版本、一次性／长期类型与额度，登记受理 ID、回执形态、重投和留存；一次性意向不等于长期额度，也不由设置或缓存推断接收资格。 |
| 出现必须共享状态、限频或跨实例队列的业务 | 先定一致性、失效与降级边界再接 Redis；当前只有可选连接与就绪探针，无业务消费者。 |
| **需要多副本部署或本地盘容量/可用性不足** | **接入 S3 兼容对象存储**。当前私有文件（F1/R3、M1、P2 头像）全部落在本地盘：`src/integrations/storage/local.rs` 用 Loco 内置 `Storage`，根目录由 `private_root` 指定，并在装配时校验与静态路由不相交。这套实现只支持单机；多副本或多主机部署必须先换共享存储，否则各副本看到的私有盘不一致。**协议按 S3 走，部署形态在 RustFS（自托管）与 Cloudflare R2 之间二选一**：RustFS 适合已有自有主机且要求数据不出域的场景，R2 适合没有自有存储运维、可接受第三方托管与出网计费的场景；两者都用 S3 兼容 API，所以代码侧只依赖协议、不绑定厂商。接入前须确定：桶与前缀布局、一次性写入许可的跨实例语义、封存与回收在多副本下的协调、签名 URL 或经 Hub 代理取图的二选一、以及迁移既有本地对象的一次性作业与校验。**不得保留本地盘与 S3 双写或按开关选后端**，按项目规则一次替换。 |

出现实际场景后，先核目标 AppID 的主体、类目、权限和额度，再单独立 OpenSpec 变更；不为尚无消费者的需求增加运行时接线。

## 实施与签收

实施细节见[共用派发与验收](miniapp-platform-dispatch-plan.md)、[客服与反馈变更](../openspec/changes/archive/2026-12-07-add-miniapp-support/proposal.md)及[订阅变更](../openspec/changes/archive/2026-12-07-add-miniapp-subscriptions/proposal.md)。R6 已为匿名候选和本人资料提供所需 HTTP 接缝；社区、订阅的具体合同随各自变更验证，不能用已有切片证明全仓统一。R11 的脚手架和资产清理先核对真实调用方，再安排共享改动，不删除框架生成钩子或仍用的合同。

真实 AppID 资格、费用与留存、告警收件端和 Linux/systemd 调度单独签收。共享注册点、迁移和 API 合同按项目工程规则协调；实际交付后更新 Wiki、同步主规格并归档。
