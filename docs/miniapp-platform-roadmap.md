# 微信小程序通用能力实施规划

本页以原 `dev@052ebd0296534fb7c88c7c86a1225091b0b5e48a` 为对账起点；实现及生成 OpenAPI 与冻结提交 `1c712abfa2b02945cea7a4f6c2bc86704e018f25` 一致，二者仅差审查和派发文档。代码归属见[架构](architecture.md)，方法和路径见[接口清单](api/README.md#接口范围)。[审查 Q21 与 R0–R11](miniapp-platform-quality-review.md)和[总体派发](miniapp-platform-dispatch-plan.md)仍是后续验收门；主规格仅记已经验证的边界。

## 交付与验证覆盖

**冻结实测**来自同 SHA 的隔离 PostgreSQL、回环替身和原生 CLI；全仓 Rust 152 通过、1 默认忽略（固定双栈 XDB 后另验通过）。Bruno 分组为会话 24、A2 7、P1 21、F1 6、社区文字 24、维护 19：101 次，去重 99 个请求，无跳过；另有 164 项测试、103 项断言。这是历史验收，不是本次重跑。**只读对账**将路由挂载、handler/模型、生成文档和测试夹具相互核对；未重复连库、读取客户秘密或访问真实服务。**启用阻塞**不是测试失败，不以文档生成、原生 CLI、配置示例或受控夹具替代启用签收。

| 切片 | 已交付行为及冻结证据 | 规格处置与启用边界 |
| --- | --- | --- |
| 脚手架 / 会话 | runtime 案例验探针、日志与请求 ID、埋点、demo 404；会话 Rust/Bruno 验登录、同应用身份、跨应用拒绝和撤销；OTLP 用回环接收端。 | 归档脚手架并新增[运行主规格](../openspec/specs/platform-runtime/spec.md)；[会话主规格](../openspec/specs/miniapp-sessions/spec.md)不改行为；[A1/A2 原归档](../openspec/changes/archive/2026-11-29-add-wechat-openapi-foundation/proposal.md)继续有效。真实 AppID、域名及 Collector 未签。 |
| A1 可信主体 / 普通稳定凭证 | `access_token` 测试验同应用 actor、并发合并/刷新、晚到拒票、期限及未知请求不补发；无 HTTP/Bruno 写入口。 | [现有底座主规格](../openspec/specs/wechat-openapi-foundation/spec.md)已覆盖，不重归档。进程内缓存，应用需显式启用；生产尺度、预算和秘密引用另签。 |
| A2 安全回调 | `wechat_foundation_a2` Rust 验官方向量、租户绑定、提交后确认和坏输入；Bruno 7（含 2 条探针），标准 start 合成 GET 实测不证明 POST 业务接通。 | 原归档与主规格保持；唯一 `GET/POST /webhooks/wechat/apps/{app}`，默认无绑定。生产微信入口、密钥与需要原生转发的部署另签。 |
| T1 文字 V2 | `miniapp_text_safety_t1` Rust 验同应用可信主体、上游拒绝/不可用和断链不重发；仅 pass 通过。无产品 HTTP；P1 另验消费端。 | [文本主规格](../openspec/specs/miniapp-content-safety/spec.md)，拆出归档；M1 不随之交付，社区未接 T1。需实际微信资格、近期访问和额度。 |
| P1 资料 / 声明 / 行权 | `miniapp_profile_privacy_p1` 验空态、规范昵称/审核、过版授权、撤回/重新授权、擦除和晚到；Bruno 21；头像和手机号字段是占位，不是能力。 | [P1 主规格](../openspec/specs/miniapp-profile-privacy/spec.md)，拆出归档。R2 仍需补最终会话撤销竞态；声明、留存、擦除和备份另签。P2/P3 留活动变更。 |
| K1 客服程序文本 | `miniapp_customer_service_k1` Rust 验已验文本、精确去重、冲突/失败、期限及夹具读/清理绑定；普通 CLI 未注入绑定实测拒绝。没有客服专用 HTTP，A2 的合成消费者 Bruno 不算 K1 验收。 | [客服主规格](../openspec/specs/miniapp-customer-service/spec.md)仅收件及受控读取/清理，拆出归档。R4 驱动、降级清理、重签来信、原生接收兼容及真实回复资格未签。 |
| F1 私有文件 | `miniapp_private_files_f1`、images/sealing Rust 验暂存、净化、不可变代次、显式授权读与已登记回收；Bruno 6。普通 CLI 仅补证指定根的暂存代次删除及重跑。 | [私有文件主规格](../openspec/specs/miniapp-private-files/spec.md)拆出归档；无消费者 HTTP 签发/完成/读图。R3 未绑定封存孤儿和绑定/释放、R8 单实例独占持久盘/调度/备份及真实网关另验。 |
| B1a 受控文字 / 作者 | `precision_speed_community_text` Rust 与 Bruno 24：公开帖、回复、作者私有状态、重提、删除、游标、同键重放、故障回滚。 | [受控 B1 主规格](../openspec/specs/precision-speed-community/spec.md)拆出归档。标准 Hooks 无装配；fixture 审核不是 T1。生成 202 和空富字段不证明待审、话题、图片或附件。 |
| B1b 受控举报 / 维护 | `precision_speed_community_moderation` Rust 与 Bruno 19：异主举报、去权、下架/计数、独立回复案件和竞态；保留期限标记不等于清扫。 | 同上。R7 验下架后作者删除、回执/证据清扫及状态/模式直接切换；不把已收件的真实举报 pending 当成文字帖 pending 占位。 |
| H1/H2 内部测速基础 | 固定 XDB 双栈及候选目录发布/回退/准入持久化有测试；只读对账无 H3 HTTP。 | [测速变更](../openspec/changes/add-precision-speed-testing/proposal.md)保留，未签端到端测速、真机、节点或排行榜，不把内部候选投影视为已发布合同。 |

本次新增六个归档：[脚手架](../openspec/changes/archive/2026-11-29-scaffold-miniapp-platform/proposal.md)、[T1](../openspec/changes/archive/2026-11-29-add-miniapp-text-safety/proposal.md)、[P1](../openspec/changes/archive/2026-11-29-add-miniapp-profile-privacy-core/proposal.md)、[K1](../openspec/changes/archive/2026-11-29-add-miniapp-customer-text-inbox/proposal.md)、[F1](../openspec/changes/archive/2026-11-29-add-miniapp-private-files/proposal.md)及[受控 B1](../openspec/changes/archive/2026-11-29-add-precision-speed-community-controlled/proposal.md)。归档只代表对应切片通过，不关闭下列计划。

## 仍在排队

| 活动变更 | 未接线与签收门 |
| --- | --- |
| [图片审核](../openspec/changes/archive/2026-11-30-add-miniapp-private-content/proposal.md) | M1 运行态及合成验收已完成；P2/社区仍须接业务授权、当版撤销和发布，真实微信、网关及 R8 签收前保持关闭。 |
| [资料与隐私](../openspec/changes/add-miniapp-profile-privacy/proposal.md) | R9b 随 P3，在 R2/R6 后组合去占位和合法绑定后本人副本，普通资料不回完整号，不等 F1 持久盘；P2 等 P3/R3/M1 及资料锁，真实图像启用另等 R8。 |
| [反馈与客服](../openspec/changes/add-miniapp-support/proposal.md) | K2/W1 等 R1/R4 的可信作业与出站；W2 等 W1 与 R3 净化端口，不依赖私有持久盘。K2 不因收到文本自动获得回复资格，W1/W2 不新增用户 HTTP。 |
| [一次性订阅](../openspec/changes/add-miniapp-subscriptions/proposal.md) | S1 等 R1/R4/R6 及可信已提交事实生产者；S2 复用 R5，在 S1 受理快照上凭精确同应用 ID 关联。微信资格、模板、落地页、额度及可靠 ID 另签。 |
| [社区](../openspec/changes/add-precision-speed-community/proposal.md) | R7 等 R1/R2/R4/R6，再接 B2；B3 等 R3/M1/R5，R8 是真启用门；B4 真实附件等权威口径。C0/C1、V0 及真机 V1、库存/身份 V2 分开，R10 只取授权脱敏证据，未签不切流。 |

准备分支、合成事件和试接线报告不是 HEAD 交付。1.0 前对已确认的调用方按新合同一次切换，不添加兼容层、旧 DTO/接口或双写；未知动作留原后端查证，回退用完整旧版本及获批库存策略，不重放到另一后端。

## 重写窗口与验收边界

| 卡 | 依赖及交接 |
| --- | --- |
| R0 验证护栏 | 首派，给其余批次提供专用回环 guard、脱敏 runner；与 R1 串行共享示例/CI 接缝。 |
| R1 单一装配 | [新配置与切换](platform-configuration.md)；默认关闭。正式启动共用已校验绑定、短事务和一次发布；R2、R4、R5、R6 接面及验证见 [R1 归档](../openspec/changes/archive/2026-11-29-unify-platform-runtime/verification.md)。 |
| R2 授权 | R1 后优先；P1、社区与 F1 写权限、会话撤销竞争以实际双连接入口补验。 |
| R3 封存与释放 | R2 交锁顺序后合入；M1/P2/B3 等同事务绑定与精确读权，W2 只接净化。 |
| R4 可信驱动 | 在单一装配接缝上补停收仍可清理及受控输出；若驱动未获批可让窗，不解锁 K2/W1/S1。 |
| R5 回调组合 | R1 后，复验 A2/K1 的唯一入口与持久 ACK；不与 R4 并写客服共享文件。M1/S2 等分流。 |
| R6 HTTP 基座 | R1 后准备；单独交共享窗口。更新会话、P1/F1、社区错误/头/输入/schema，A2 文本与 F1 multipart 例外保留；M1/P3/S1/R7 消费。 |
| R7 社区 | R1/R2/R4/R6 后，更新社区主规格与活动计划（模式、文字状态、下架与留存），同步实际 wire、OpenAPI、Rust/Bruno，仍不等于外部切换。 |
| R8 Linux / 启用 | 默认冻结 Linux 镜像补证可首派；F1 显式启用等 R3。验证最小权限、空卷/保留卷、DB 停恢复、重建与 PG+盘备份恢复；无此证据不启用 M1/P2/B3。 |
| R9 规格与资料 | R9a 独立对账；R9b 只在 R2/R6 后与 P3 同切 P1 资料和副本，随后 P2；届时更新主规格和受影响增量、OpenAPI 与实际 Rust/Bruno。 |
| R10 测速及外部 | 外部只读补证可并行；H3 仅暴露获准健康且同版的候选，不泄露未准入地址，不回退旧源；真机、CloudBase 及库存须外部 owner 签收。 |
| R11 清理及资产 | 可独立准备，接共享等 R6/R8；保留真实生成钩子和合同，确认调用方再删除，验 Rulesync 冷缓存与图像来源。 |

建议共享窗口：R2 → R5 → R3 → R4 → R6；R9a、R8 默认补证、R10 外部补证可并行。后续涉及调用方可见行为，先写 OpenSpec 增量，再实施并验证实际响应、生成 OpenAPI、工作区 Rust 和受影响 Bruno；完成后同步并归档。Linux 编译/链接与 CLI 帮助、原生启动、真实微信/CloudBase、跨实例与盘库恢复各有独立证据；没有授权时保持能力关闭。

## 待后续立项

| 触发场景 | 可复用的交付范围 | 接入条件与验收 |
| --- | --- | --- |
| Precision Speed 排行榜 | 评估使用[可选 Redis](platform-configuration.md#可选-redis)的有序集合；当前无业务实现或接口。 | 先确定分数规则、持久事实源、重建与授权，再验证应用和部署隔离、写入幂等及恢复，不以 `PING` 作为榜单验收。 |
| 需要跨域账户注销、全量副本或法定保留 | 应用内账户生命周期、各业务域数据处置及备份/恢复 | 产品及合规责任人确定账户与会话终止、重注册、逐域清单、案件/财务保全和处理期限，再验防并发复活。第二批的本人资料擦除只覆盖资料隐私域，不是账户注销。 |
| 线下物料、邀请或站外渠道 | 小程序码生成、`scene` 解析和按场景启用 URL Link | 核对主体和发布版本。验证跳入目标应用与页面，落地资源继续按用户权限读取。[小程序码](https://developers.weixin.qq.com/miniprogram/dev/server/API/qrcode-link/qr-code/api_getunlimitedqrcode.html) · [URL Link](https://developers.weixin.qq.com/miniprogram/dev/server/API/qrcode-link/url-link/api_generateurllink.html) |
| 开始收费 | 商品定性后选择普通小程序支付或虚拟支付，共用各自的交易、退款、核验和对账流程 | 核对商户、AppID、商品及主体资格。验证重复通知和主动查单只触发一次履约，退款和账务可复核。普通支付通知、虚拟支付事件各按对应协议实现。[普通支付](https://pay.wechatpay.cn/doc/v3/merchant/4012791911) · [虚拟支付](https://developers.weixin.qq.com/miniprogram/dev/server/API/VirtualPayment/) |
| 外部商家授权代运营或代收款 | 开放平台第三方授权及代登录；有代收款需求时独立规划微信支付服务商能力 | 按授权应用和权限集隔离微信令牌，支付按服务商及特约商户隔离。验收授权、撤销和无权限拒绝。[开放平台授权](https://developers.weixin.qq.com/doc/oplatform/Third-party_Platforms/2.0/getting_started/how_to_read.html) · [支付服务商开发指引](https://pay.wechatpay.cn/doc/v3/partner/4012069859) |
| 同一主体的小程序需要关联账号 | 按微信开放平台账号作用域关联 `UnionID` | 核对各 AppID 的开放平台绑定，定义账号关联、冲突和解除规则，验证应用数据访问仍受各自授权范围约束。[UnionID 机制](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/union-id.html) |

每项能力出现实际场景后，先核实目标 AppID 的主体、类目、权限和额度，再将契约、验收条件及路径白名单写入独立的 OpenSpec 变更。共享注册点排入串行合入批次。
