# 微信小程序通用能力路线图

本页记录多个微信小程序可以复用的能力和下一步。Precision Speed 的测速、社区、榜单和退云由[精准测速需求与迁移路线](miniapps/precision-speed/README.md)维护。使用方式和生产启用限制见[使用指南](wiki/README.md)和[功能状态](wiki/status.md)。隔离候选、未验门与接管入口见[通用能力阶段交接](verification/platform-stage-handoff.md)。

## 交付与验证覆盖

| 通用能力 | 已交付边界与证据 |
| --- | --- |
| 平台运行态与应用会话 | 标准启动统一装配、应用登记、微信登录、当前会话查询和撤销。[运行主规格](../openspec/specs/platform-runtime/spec.md) · [统一装配验收](../openspec/changes/archive/2026-11-29-unify-platform-runtime/verification.md) · [会话主规格](../openspec/specs/miniapp-sessions/spec.md) |
| 微信凭证、回调和程序客服收件 | 稳定凭证仅供内部消费；唯一安全回调按应用和事件分派。K1 支持文本收件，不授予回复权限；普通 CLI 没有可信读和清理绑定。[微信主规格](../openspec/specs/wechat-openapi-foundation/spec.md) · [回调验收](../openspec/changes/archive/2026-11-30-prepare-wechat-callback-dispatch/verification.md) · [客服主规格](../openspec/specs/miniapp-customer-service/spec.md) |
| 资料与隐私 | 本人昵称、隐私声明与同意、本域副本及擦除已交付。P3 提供本人手机号验证和解绑，合法绑定的完整号仅出现在本人副本；P2 提供本人头像上传、异步审核和可靠释放。手机号与头像默认关闭。[资料主规格](../openspec/specs/miniapp-profile-privacy/spec.md) · [手机号主规格](../openspec/specs/miniapp-phone-verification/spec.md) · [头像验收](profile-avatar-verification.md) |
| 内容审核和私有文件 | T1 提供文本审核，F1/R3 提供私有暂存、净化、授权读取、精确引用和回收；M1 提供图片异步审核及内部按次取图，已有头像消费者，没有通用客户端送审、下载入口。[审核主规格](../openspec/specs/miniapp-content-safety/spec.md) · [文件主规格](../openspec/specs/miniapp-private-files/spec.md) · [文件生命周期验收](private-file-lifecycle-verification.md) |
| 运维基础能力 | Redis 是可选连接，尚无业务消费者。会话清理 SQL 失败可独立触发 SMTP、Telegram、Bark 三路告警；默认关闭，不证明实际部署的调度和送达。[运维通知规格](../openspec/specs/server-notifications/spec.md) · [告警使用指南](wiki/notifications.md) |

受控证据不替代生产签收。最初的对账覆盖、问题编号和冻结基线保存在 [F1 后质量审查](archive/miniapp-platform-quality-review.md)；Precision Speed 的受控 B1 证据见[社区主规格](../openspec/specs/precision-speed-community/spec.md)及[受控社区归档](../openspec/changes/archive/2026-11-29-add-precision-speed-community-controlled/proposal.md)，不属于通用功能交付。

## 待交付与启用门

逐条的状态、证据位置、阻塞门和解锁条件见[阶段交接「已规划但未完成」](verification/platform-stage-handoff.md#已规划但未完成)；下表只保留前置和验收边界。

| 工作 | 前置和验收边界 |
| --- | --- |
| **R4 可信作业** | 固定隔离候选验证了停收后的同应用有界清理与普通 CLI 闭锁。`2670302` 已合入默认关闭的固定入口 `trusted-clean` 与迁移 `m20261130_120425_miniapp_trusted_job_clean`，闭锁原因为「未验证受管身份和私有凭据交付」，仍属待外部验收。后续按[活动 OpenSpec](../openspec/changes/add-trusted-job-runtime/tasks.md)先验 Linux/systemd 下的 CLEAN（两个非 root 执行身份、私有凭据、真实 `TERM`、截止等号、COMMIT 确认丢失），再验 READ；维护、读取与业务出站分别授权。普通 CLI 或默认调度器不自动获得权限。 |
| **K2 客服回复** | 等 R4 的可信操作者与独立回复权限；核验会话窗口、额度及未知结果不补发。收件成功不代表回复资格；K1 只交付文本收件。 |
| **W1 反馈同步 / W2 反馈附件** | 代码侧未实施：`src/platform/feedback/` 只有 `.gitkeep`。W1 等 R4，交付分页同步、受控查询及留存清理。W2 再用正式 W1 父记录和 R3 净化端口，只做按需净化输出，不等 M1 或私有持久盘。均不新增小程序客户端 HTTP。 |
| **S1 一次性订阅发送 / S2 回执** | S1 等 R4 和可靠的已提交业务事实，联验授权意向及一次发送。S2 取 S1 的持久受理快照，经 R5 唯一回调按同应用可靠 ID 关联，不做猜配。[S2 标准登记隔离候选](verification/s2-standard-registration-verification.md)未合入，真实 COMMIT 已持久但调用方未获确认仍待验证；模板、落地页、额度和真实回执资格逐应用验收。 |
| **R8 部署与私有媒体启用** | 可与 R4 并行在隔离 Linux 演练。验证非 root 独占持久盘、网关限体、空卷和保留卷、数据库停恢复、重建、回收及 PostgreSQL 与私有盘的一致恢复；通过后还要逐应用确认微信权限、真实 HTTPS 拉图和容量。未验收不启用 M1/P2 等私有媒体消费者。两台仅内网宿主仍缺独立可信的严格 SSH 主机校验证据，现有只是静态准备与只读预检。 |
| **R11 合成夹具与工程清理** | 部分完成：原生等效／F1 受控 Rust 与 Bruno 证据已留，但 R11 对照的 `complete` 预期 `202`、实际 `408` 另存，未签 Linux 目标实跑或全量合流。收口先核原生／替换两套清单与真实调用方，保留真实失败，不为清理删 Loco 注入钩子或仍用的合同。 |
| **`align-hub-api-and-config` 收尾** | 1.1、1.2、1.3、2.1、2.2、2.3 的代码已随 `2670302` 合入，任务列表的勾选与「尚未合入 `dev`」的旧表述尚未对账。剩 3.1 单仓验收与交接：合同、使用、状态和证据按[阶段收尾](openspec-stage-closeout.md)对账，Hub 与前端各走最短适用验证；本轮组合验证尚无报告，合入前回执 `.git/hub-compose-a.wpOeG9JK/report.md` 只覆盖无库合成预检。 |

实施细节见[共用派发与验收](miniapp-platform-dispatch-plan.md)、[客服与反馈变更](../openspec/changes/add-miniapp-support/proposal.md)及[订阅变更](../openspec/changes/add-miniapp-subscriptions/proposal.md)。R6 已为匿名候选和本人资料提供所需 HTTP 接缝；社区、订阅的具体合同随各自变更验证，不能用已有切片证明全仓统一。R11 的脚手架和资产清理先核对真实调用方，再安排共享改动，不删除框架生成钩子或仍用的合同。

真实 AppID 资格、费用与留存、告警收件端和 Linux/systemd 调度单独签收。共享注册点、迁移和 API 合同按项目工程规则协调；实际交付后更新 Wiki、同步主规格并归档。

## 待后续立项

| 触发场景 | 可复用范围与前置 |
| --- | --- |
| 需要跨域账户注销、全量副本或法定保留 | 先确定哪些业务域须终止处理、逐域副本范围、重注册、证据和财务保全、备份恢复及期限。P1 只覆盖资料隐私域。 |
| 线下物料、邀请或站外渠道 | 小程序码、`scene` 解析、URL Link。先核应用主体及发布版本；落地资源仍按权限读取。[小程序码](https://developers.weixin.qq.com/miniprogram/dev/server/API/qrcode-link/qr-code/api_getunlimitedqrcode.html) · [URL Link](https://developers.weixin.qq.com/miniprogram/dev/server/API/qrcode-link/url-link/api_generateurllink.html) |
| 开始收费 | 商品定性后分别选择普通小程序支付或虚拟支付，核对商户、AppID、商品和主体资格，另立交易、履约、退款与对账验收。[普通支付](https://pay.wechatpay.cn/doc/v3/merchant/4012791911) · [虚拟支付](https://developers.weixin.qq.com/miniprogram/dev/server/API/VirtualPayment/) |
| 外部商家授权代运营或代收款 | 第三方授权及代登录，代收款另立服务商能力；各应用、权限集和商户分别隔离及撤销。[开放平台授权](https://developers.weixin.qq.com/doc/oplatform/Third-party_Platforms/2.0/getting_started/how_to_read.html) · [支付服务商指引](https://pay.wechatpay.cn/doc/v3/partner/4012069859) |
| 同一主体的小程序需要关联账号 | 核对开放平台绑定，按 `UnionID` 的平台账号作用域设计关联、冲突和解除，不改变各应用的数据访问边界。[UnionID 机制](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/union-id.html) |
| K2 落地后需要多轮会话、转人工或主动撤回 | 先有 K2 的真实回复资格与持久会话，再立独立会话模型、留存和撤回语义；不复用 K1 收件去重账本当会话。 |
| 任何要求客户端直接提交、查询或上传反馈的阶段 | **当前明确不做**：反馈全程走可信作业身份与微信侧接口，[客服与反馈设计](../openspec/changes/add-miniapp-support/design.md)禁止公开 HTTP；确需客户端入口时先改规格再立新变更。 |
| 任一应用第一次真实申请订阅模板、提额或按类目换模板 | 逐应用核类目、字段、模板版本、一次性／长期类型与额度，登记受理 ID、回执形态、重投和留存；一次性意向不等于长期额度，也不由设置或缓存推断接收资格。 |
| 出现必须共享状态、限频或跨实例队列的业务 | 先定一致性、失效与降级边界再接 Redis；当前只有可选连接与就绪探针，无业务消费者。 |

出现实际场景后，先核目标 AppID 的主体、类目、权限和额度，再单独立 OpenSpec 变更；不为尚无消费者的需求增加运行时接线。
