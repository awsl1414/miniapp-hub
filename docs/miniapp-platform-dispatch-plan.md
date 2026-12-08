# 微信小程序通用能力派发与验收

本页只保留未交付通用能力的实施约束。已交付边界与启用门见[通用能力路线图](miniapp-platform-roadmap.md)，早期卡片与冻结证据见 [F1 后质量审查](archive/miniapp-platform-quality-review.md#重写卡并行和合入顺序)。Precision Speed 自有需求见[应用路线](miniapps/precision-speed/README.md)。

## 工作包与阶段判定

本轮副编排停止新派发，通用能力的待办、证据与写窗由主编排接管，见[阶段交接](verification/platform-stage-handoff.md)。后续按[统一阶段判据](openspec-stage-closeout.md#loop-怎么判断继续等待或结束)复核结果、分配跨线写窗和决定全局联验。以下 R4、K2、W1、W2、S1、S2、R8 分别对应 `PLAT.<包>.Propose`（需冻结新合同或接口时）、`.Apply`（正式接线候选）、`.Verify`（表列必需证据齐备）。局部试验可作为独立切片签收，但不解锁需要正式接线的下游。R11 夹具收口用 `PLAT.R11.Apply`，以合成资产等效、用例复验和不改运行合同为通过条件，不签替代 Linux 目标实跑。

| 跨线工作包 | 开始条件 | 完成与解锁 |
| --- | --- | --- |
| `PLAT.CATALOG-D4` 域名发现通知 | 主编排确认 `PS.CATALOG.A1` 窄合同，发放平台通知模块与对应规格增量的窗口 | 平台交固定事件、默认关闭的显式运维路由和有界模板；通过不读秘密、不回落、逐路结果及原通知回归。只负责配置、模板与派发，不负责目录数据、认领和时间窗；先交接窄接口，再协调公共设置和文档。正式接线并验收后才解锁测速 D5 的正式合流；D5 受控替身切片不必等待。 |

`PLAT.R4-REDEMPTION.Verify.Docs`：Hub `dev@f024ee4` 的 `r4-durable-redemption-pg` 候选（Orca `task_cad2d6ce133d`、`ctx_717ab24d7e17`）只有四个测试文件，独享 PostgreSQL 通过 1 项；复验见候选 `tests/fixtures/r4_durable_redemption/README.md`。同一测试进程的独立连接验证持久兑换竞争只确认一次、重连不能再领、撤销／换代与兑换的锁序、锁后截止，以及真实提交失败和模拟确认丢失均不交付收据。失败回滚没有留下永久消费账本记录；未知不得自动重领，不把查不到记录当未消费。前端 `dev@fc3b7d7` 无客户端契约或操作影响，不改前端文档。正式受管宿主、可信发行与受众、逐应用撤销和最终输出／删除栅栏仍待部署与安全负责人确认；若要求回滚后也永久失效，须另有耐久拒绝依据。此证据不替代生产跨进程身份、实际出站或目标环境验收，不开放正式入口，不解锁 K2／W1／S1，也不触发 `PLAT.R4.Review`。

`PLAT.R4-CLEAN.Apply.Docs`（授权账本切片）：Hub `dev@f024ee4` 的 `r4-clean-authorization-ledger`（Orca `task_7209fb8e8bfa`）在独享 PostgreSQL 定向通过 3 项；副编排核对实际日志，主编排复核候选范围及 7 份私有保全文件。以真实锁等待和独立读回验证作用域、授权代次、撤权与锁后截止；提交等待时不交执行资格，确认后只认领一次，重连不能重领。真实回滚和提交后模拟丢确认均不交资格，但持久结果不同。候选只在测试中装配，未注册正式入口或迁移；前端 `dev@fc3b7d7` 无客户端契约、接入或使用变化，不改前端文档。副线已派 `task_07c96a00babb` 验同事务最终删除，不重跑账本证据。正式隔离 Linux/systemd 双进程、发行与运行最小角色、共享迁移／启动窗口及安全读取仍待验；不勾完整 1.2，不签 CLEAN、READ 或 `PLAT.R4.Review`，不解锁出站。

同阶段最终删除切片：Hub `dev@f024ee4` 的 `r4-clean-final-effect`（Orca `task_07c96a00babb`）保全 7/7，经实际认领再锁同一授权行，独享 PostgreSQL 定向 1/1。停收清理只删同应用到期记录、单批最多 100，清理角色查询正文列实得 `42501`；实际锁／提交屏障确认撤销与换代先行拒绝、删除先行仅确认一次，以及取消、截止、真实提交失败和模拟丢确认的持久差别。只用本轮隔离装配，未定正式角色或跨进程宿主；前端无契约、使用或运行变化，不改前端文档，也不重跑原账本。当前本机未核到可用的隔离 Linux/systemd，下一阶段仍需正式独占入口、迁移注册、运行角色及两进程证据。不勾 1.3、不签 CLEAN、READ、审查或出站。

`PLAT.R4-CLEAN.Propose.Docs`（宿主离线准备）：Orca `task_58430ff446ce` 的[宿主与最小权限验收方案](verification/r4-clean-host-acceptance-prep.md)已核对原件及私有保全 7/7。现有角色的 `42501` 只证明正文列不可读；测试夹具允许的底表写权不能直接晋升正式角色。须用实际角色证明不能越应用、期限或批次，也不能绕过授权认领；两个真实受管进程、实际终止信号和提交确认故障另验。当前无已核准可用的隔离 Linux/systemd；R7 交接后另分独占 R4 窗，不借用 R7 窗口。前端无合同及操作变化，不改前端文档。只签离线方案；不勾完整 1.1，不签正式宿主、CLEAN 或任何出站。

`PLAT.R4-CLEAN.Propose.Docs`（数据库权限裁定）：独立工位 `task_d80a0cfbb389` 的[最小数据库权限方案](verification/r4-clean-db-authority-decision.md)已核准为实施依据；主编排核归档 4/4、报告与工位同指纹。运行登录无底表权限，只能调用固定 CLEAN 接口；受保护的数据库登录映射限定范围，不能替代宿主身份。库必须证明先前事务已提交认领；同票完成标识与有界删除同事务，合法零条也消耗效果资格。持久认领不能证明进程收到确认；取消、未知结果和恢复仍按入口闭锁处理。本轮无客户端合同或操作变化，不改前端文档；不签已实现角色、受管宿主或 CLEAN 验收。

`PLAT.R4-CLEAN.Apply.Docs`（固定闭锁候选已核）：`r4-clean-fixed-runtime`（`task_35a6a4b594ea`、`ctx_99fd24663d03`）在 Hub `dev@f024ee4` 交固定入口和迁移 `m20261130_120425_miniapp_trusted_job_clean.rs`。主编排核归档 7/7、候选 15/15、原 PostgreSQL 1/1、CLI 3/3、普通构建与全目标 Clippy；见[候选证据及限制](verification/r4-clean-fixed-runtime-verification.md)。普通构建连接前闭锁，受管 Linux/systemd、真实发行与私有交付、TERM、提交确认故障和 DELETE 截止等号未验。测试管理员 CHECKPOINT 不转正式操作。A2/K1、会话、HTTP、OpenAPI、Bruno、前端均无变更。只签本机候选，不勾完整 CLEAN、不启动 READ/Review 或出站。R4 共享候选写入已停，主编排收回此窗；任何后续正式登记仍需独立排窗。

`PLAT.B3-AUTH.Apply.Docs`：Hub `dev@f024ee4` 的 `platform-b3-auth-facts` 候选（Orca `task_a11008405093`）从最终会话锁与主体锁内当前同意行读取事实，保留既有入口和锁序。隔离 PostgreSQL 定向 2 项、资料／社区／文件锁回归 3 项及手机号 9 项通过。前端 `dev@fc3b7d7` 的 HTTP、会话契约和用户行为无变化，无需文档修改。候选已交接 B3 作受控接线输入；不签消费者联验、不当作已合入，也不另派同一差异的跨线审查。

`PLAT.W1-PERSISTENCE.Apply.Docs`：Hub `dev@f024ee4` 的 `w1-feedback-persistence-current` 候选（Orca `task_459a5c09e28b`）在独享回环 PostgreSQL 通过 6 项回归，覆盖失败页事务不推进、同应用租约与旧主隔离、去重、期限与有界清理。抓取不持事务，持久层不授予可信权限；正式注册和迁移未完成，仍需 R4 撤权与安全输出。前端 `dev@fc3b7d7` 无 HTTP、接入或用户行为变化，无需改前端文档。只对账该隔离切片，不签完整 W1，也不触发 `PLAT.FEEDBACK.Review`。

`PLAT.W2-PARENT.Verify.Docs`：Hub `dev@f024ee4` 的 `w2-feedback-parent-consumption` 候选（Orca `task_7504e088f4e9`）通过 1 项独立联验，贯通隔离 PostgreSQL 上 W1 提交和当前父记录读取、合成关联、回环附件与 R3 净化。错误应用、父记录或选择符、已过期记录均未发起媒体请求；输出前复核拦住处理期间已过期的结果。合成关联不代替正式来源，仍需正式迁移、注册及 R4 撤权、安全输出和有界执行；不依赖 M1 或私有盘。前端 `dev@fc3b7d7` 无契约或使用影响，无需改文档。只对账该隔离链路，不签完整 W2 或 `PLAT.FEEDBACK.Review`。

`PLAT.S1-OBSERVATION.Verify.Docs`：Hub `dev@f024ee4` 的 `s1-observation-contract-pg` 候选（Orca `task_3955cf25a441`、`ctx_e98a67a620d8`）在标准 Loco 测试路由和独享 PostgreSQL 上通过 1 项，另有明确用户动作的宿主替身 7 项通过。本人观察覆盖同键、脱敏拒绝、并发、当前会话撤销和真实提交失败；`accept` 不消费资格、不推进发送动作或预算。路由使用 `Router::oneshot`，没有真实 HTTP TCP 监听；宿主替身未与 PUT 贯通。旧工位已由副编排通过 Orca 非强制移除，分支和可恢复归档保留；复验见该任务归档内的 `tests/fixtures/miniapp_subscriptions_observation/verification.md`。前端无客户端改动，不改文档；正式签发与归属、真实模板／入口、错误映射和公开注册仍待签，不勾完整 1.1 或触发订阅链审查。

`PLAT.S1-OBSERVATION-WIRE.Verify.Docs`：Hub `dev@f024ee4` 的 `s1-observation-wire-pg` 候选（Orca `task_ace0c887b97b`、`ctx_0f046c0425f2`）用原宿主替身经真实 IPv4 TCP、原 Loco 测试路由和独享 PostgreSQL 通过 1 项贯通回归。明确点击前零请求；首次及重复点击只申请一个预签发模板、发送一次本人观察；同值显式重投、错应用及冲突分别核对 `204/204/401/409`、`no-store` 和服务端请求 ID。独立连接确认只留一次观察，意向未消费，零发送、动作或预算写。六份新增文件指纹通过。旧工位已由副编排通过 Orca 非强制移除，保留分支及可恢复归档；复验见该任务归档内的 `tests/fixtures/miniapp_subscriptions_observation_wire/verification.md`。前端 `dev@fc3b7d7` 无客户端契约、操作或文档变化。真实签发、归属事实、模板与宿主、正式注册及 R4 授权仍待验；不勾完整 1.1 或触发订阅链审查。

`PLAT.S1-PERSISTENCE.Apply.Docs`：Hub `dev@f024ee4` 的 `s1-subscription-persistence-current` 候选（Orca `task_d9b5146ad427`）通过 4 项独享 PostgreSQL 回归，覆盖业务提交或回滚、开送提交前零动作、竞争一次及未知或写回失败不补发。仅用合成业务事实和出站哨兵，未注册生产入口；真实生产者、R4 出站授权与撤销、正式迁移及本人观察 API 仍待交付。前端 `dev@fc3b7d7` 无合同变化，不改文档。S2 隔离补证可先用合成快照，不从现行策略或回执反猜历史模板、收件范围和发送时限；不解锁正式 S2 或订阅链审查。

`PLAT.S1-IMAGE-PUBLICATION.Apply.Docs`（合成事实切片）：Hub `dev@f024ee4` 的 `s1-image-publication-fact-contract`（Orca `task_35ba23a1b253`、`ctx_750f7f33f4a5`）只消费可信同应用、作者、精确配图帖版本的异步审核后已提交公开事实，复用 S1 `admit`。主编排核保全 6/6、文件 7/7、报告与原日志；独享 PostgreSQL 1/1，零残留 schema、原 PID 和监听均已退出。发布提交未完成、失败、回滚、单图通过或错作用域均不排队；合格事实竞争或模板换版仅保留一个动作，订阅停用或写失败不倒转发布，零预算、尝试、意向消费与出站。见归档 `s1-image-publication-fact-contract` 内 `tests/fixtures/miniapp_subscriptions_publication_fact/verification.md`。没有真实 B3 生产者或意向签发，未改 S1 受理快照、撤回、S2/R5、共享注册或前端合同；Precision Speed 前端 OpenSpec 和用法无需更新。[社区 B3 接缝](../openspec/changes/archive/2026-12-07-add-precision-speed-community/dispatch-plan.md#b3--图片审核及读图一条-hub-提交)另以真实发布事务交付，不以合成事实代签 1.2／3.1、正式 S1、出站或订阅 Review。

`PLAT.S2-PERSISTENCE.Verify.Docs`：Hub `dev@f024ee4` 的 `s2-receipt-persistence-current` 候选（Orca `task_f9ec99fdc862`）通过 6 项独享 PostgreSQL 用例，覆盖早到、精确 ID、无 ID 不猜配、错应用／模板／收件范围、冲突和取消，以及提交未确认前无成功返回、提交失败不留部分记录。输入为 R5 已验解析加合成尝试快照，不是实际 R5 HTTP 回调或 ACK 证据。正式接线仍需 S1 同次尝试的不可变快照及提交后释放、R4 权限与撤回锁序、迁移和回调注册。前端 `dev@fc3b7d7` 无契约或用法变化，不改文档；不签完整 S2 或订阅链审查。

`PLAT.S2-JOIN.Verify.Docs`：Hub `dev@f024ee4` 的 `s1-s2-acceptance-pg` 候选（Orca `task_0d6baa56e112`、`ctx_e65bf90fd9a2`）在同一独享 PostgreSQL 账本通过 1 项贯通用例。S1 持有同次尝试的不可变快照，受理提交后 S2 才能按应用与精确 ID 读取；覆盖早到、空 ID、跨应用、碰撞、期限和撤回竞争。真实提交失败和模拟丢确认均未导致补发，撤回标记与观察同事务回滚。主编排复核逐文件指纹、装配补丁和专库退出。旧工位已由副编排通过 Orca 非强制移除，分支和可恢复归档保留；复验步骤见该任务归档内的 `tests/fixtures/miniapp_subscriptions_join/verification.md`。仅使用无网出站哨兵，未验证实际 HTTP ACK、微信送达或真实网络断连。前端 `dev@fc3b7d7` 及当前工作分支均无协议或操作影响，不改前端文档。正式事实生产者、模板与留存／密钥策略、R4 授权、R5 唯一回调接线、迁移注册和真实资格仍待验；不勾正式 S1/S2，不触发 `PLAT.SUBSCRIPTIONS.Review`。

`PLAT.S1-WITHDRAWAL-EFFECT.Apply.Docs`：Hub `dev@f024ee4` 的 `s1-withdrawal-effect-result` 候选（Orca `task_e184d20d03a2`、`ctx_765f8ea152e4`）只在 S1 模型新增撤回结果。持有同应用策略锁并核对精确绑定后，S1 区分本次写入或推进栅栏 `Applied`、同范围既有栅栏已覆盖 `Equivalent`、无适用绑定 `Uncovered`，并保留实际存储或完整性错误。观察等价不能证明撤回已生效；S2 只能在确认整笔事务提交后使用这些结果。主编排核对保全 9/9、归档模型与候选一致、业务补丁只改一个文件。归档 `s1-withdrawal-effect-result/verification.md` 记录独享 PostgreSQL 1/1、独立连接核对提交前不可见及失败共同回滚；未独立重跑，未找到单独留存的原始运行日志。副编排已将单文件补丁交原 S2 工位；测试装配补丁不随交接。未改外部 HTTP 或客户端路径，Precision Speed 前端 OpenSpec 和使用说明无需更新。不签 S2 2.1／2.2、正式注册、出站或 `PLAT.SUBSCRIPTIONS.Review`。

`PLAT.S2-ACK.Verify.Docs`：Hub `dev@f024ee4` 的 `s2-r5-http-ack-pg` 候选（Orca `task_97171b389293`、`ctx_2b4a34ba5022`）通过 1 项回环 HTTP 联验。合成 `sent` 单对象经唯一 R5 路由、验签和受控精确分派进入 S2：真实提交等待时无 ACK、无可见行；提交后返回 `200 text/plain success`；真实提交失败返回空 `503` 且无部分写入，同报文重投成功、等价重投不推进。主编排复核报告与日志指纹、装配补丁及服务退出。旧工位已由副编排通过 Orca 非强制移除，分支和可恢复归档保留；复验见该任务归档内的 `tests/fixtures/miniapp_subscriptions_ack/verification.md`。测试适配只确认合成已受理且已绑定的单条回执，不裁定早到未绑定、无 ID、混合批次或 `popup/change` 的正式 ACK。前端 `dev@fc3b7d7` 无合同或用法变化，不改文档；正式注册、R4、真实事实和微信资格未验，不签正式 S2 或 `PLAT.SUBSCRIPTIONS.Review`。

`PLAT.S2-ACK-CONTRACT.Propose.Docs`：Hub `dev@f024ee4` 的[回执确认设计交接](verification/s2-ack-contract-decision.md)（Orca `task_600e47fef85f`）复核归档、当前 R5 合同与候选计数丢失的事务事实。建议 S2 在同一事务保留逐项收件、关联、隔离和撤回事实，确认提交后归约成报文级判定；R5 只做现有映射。产品／回调负责人仍须决定混批的持久与 ACK 规则、无 ID 桶及陈旧／过期无写的确认依据、冲突隔离保留。前端 `dev@fc3b7d7` 无客户端契约、接入或使用变化，不改前端文档。只签独立调研文档，不批准生产策略、不注册入口、不重跑已验单条 ACK 或签完整 S2 阶段。上述待决口径已由活动 `add-miniapp-subscriptions` 定稿，本报告保留为历史依据。

`PLAT.S2-ACK-REDUCER.Apply.Docs`：Hub `dev@f024ee4` 的 `s2-committed-ack-reducer` 候选（Orca `task_2fdebe59e4a5`、`ctx_9c3aa1b2c3fa`）复用固定 S1 同账本和独立撤回补丁。现有报告记录纯归约 1/1，主编排核对专库原日志 1/1、停机前零残留 schema、退出后端口可复绑、保全 7/7 与候选八路径指纹。早到的合格精确回执可先确认收件而不绑定；无 ID 或过期不是等价；同包冲突不覆盖旧证据，仍保留有效撤回；真实提交失败或确认未知优先于业务冲突。不另查存储推断 ACK，不改共享注册或外部 HTTP。本轮无客户端可观察变化，Precision Speed 前端 OpenSpec 与使用说明无需修改。副编排已派 `task_92295365bc94` 在既有 R5 受控精确分派上补新增分支的实际 IPv4 HTTP 联验，不重跑旧单条 ACK。正式注册、迁移和真实微信资格或重投未验，不勾 2.1／2.2，不签整个订阅阶段。

`PLAT.S2-ACK-WIRE.Verify.Docs`：Hub `dev@f024ee4` 的 `s2-committed-r5-http-wire`（Orca `task_92295365bc94`、`ctx_d0418368af8c`）经既有 R5 唯一回调、Loco Hooks、受控精确注册及独享 PostgreSQL 完成真实 IPv4 HTTP 定向联验 1/1。早到的合格精确回执返回 `200 success`，随后只在同应用绑定；矛盾 `popup` 返回空 `400`，独立读取确认拒绝观察与栅栏同事务保留；无 ID 混等价项返回空 `503`，不部分确认。独立连接见真实 COMMIT 等待时无响应、无可见效果，延迟约束失败恰一次 `23514` 后空 `503`、两效果回滚；合法 `change` 提交后 `200`、等价重投不推进。错签和未知事件不进消费者，既有 K1 分派共存，零出站。核归档 6/6、夹具与日志 14/14、补丁 `528ea6b7…e6c48d44`，确认两端口无监听及专库退出。原报告及日志随 `s2-committed-r5-http-wire` 可恢复归档保留（`candidate-files.tar` 内 `tests/fixtures/miniapp_subscriptions_ack_wire/verification.md`）。副编排已用 Orca 非强制移除旧工位，主编排复核 Orca、Git 与磁盘均无工作树、三个旧端口无监听；分支保留。另归档预热及早期失败日志 2/2，不更改最终原始结果或推断旧失败根因。未验证 HTTP 层真实丢提交确认，不能用内层模拟替代。无正式注册、迁移或前端契约和用法变化，不勾完整 2.2、不签生产或订阅 Review。副编排另派 `task_35ba23a1b253`，只验证 S1 消费指定配图帖当前版本已提交公开的合成事实，不接真实 B3、R4 或共享注册。

`PLAT.S2.StandardRegistration.Apply.Docs`（`msg_578df4f1c730`）：核 [S2 标准登记隔离候选](verification/s2-standard-registration-verification.md) 26/26 保全、19 路补丁 `992e0cc6b4ad…4a060290`、解析 11/11、归约 1/1、实际标准迁移／HTTP 2/2。默认关闭，已验按应用三个精确事件启停、错签、K1/M1 邻接与真实 `23514` 确定失败；迁移回退只在空合成订阅 schema 试验，不作为停用。**真实 COMMIT 已持久而调用者未获确认仍无证据**，不以明确回滚替代；旧正式卡、2.1／2.2 和生产不签。前端无合同或用法变化，OpenAPI 无差异。独享库及三个 HTTP 已退出，窗口归还主线，副线不新增重负载。

同轮副线资源收尾（`msg_e18acec64a26`）：按实际验收、可恢复证据和分支／工作树依赖，副编排通过 Orca 释放并非强制移除 `s2-ack-contract-decision`、`r4-clean-host-acceptance-prep`、`r4-clean-db-authority-decision`、`r4-clean-authorization-ledger`、`r4-clean-final-effect` 五个旧工位。主编排复核 Orca、Git、磁盘均无工作树，五个分支与私有归档均保留；保全校验分别为 7/7、7/7、4/4、7/7、7/7。终端回放不可用，不计入证据；保留原回执、报告及日志。暂留最新 R4、仍用的 S1/S2 和 R4 交接输入及 P2/R11 失败证据，不动两主树或未知数据库。上一项 `s2-committed-r5-http-wire` 已在前一轮移除，不重复计数。

`PLAT.B3-F1.Propose`：独立只读工位 `b3-f1-reservation-port-decision`（`task_40a341c76bb5`、`ctx_9efe0583863d`）已开工。依据 [B3 4.1 报告](miniapps/precision-speed/b3-media-lifecycle-verification.md)，只裁定用途受限的原子签发、同槽同代次未绑定截止、未封存表单及丢回执恢复的最小接口与拒绝条件。不得引入头像副作用、延长租约或保存可重用明文；核对在途 I/O、封存与撤销。[决策报告](verification/b3-f1-reservation-port-decision.md)已核保全 8/8，采同事务签发和精确代次期限，不换发未封存表单。双仓活动合同划清原键查证、关闭旧槽后另行确认和停写隔离。平台实施仅限 F1 用途固定的内部端口与定向回归，不占 R4 写窗；外部图片接口与旧表单停用隔离由后续主线验收。副编排已派唯一平台实现 `b3-f1-community-storage`（`task_d4a7d46f5ea7`、`ctx_354687d1c45f`），基线同为 `dev@f024ee4`，原白名单仅限 F1 内部端口及定向夹具，不勾 4.1。

`PLAT.B3-F1.Apply.Docs`：上述平台候选已核归档 9/9、候选五文件及原始测试日志，4 项新增与既有 F1、P2 定向各一项合计 6/6，专库 schema 和对象零残留。见[验收报告](verification/b3-f1-community-storage-verification.md)。实际生产差异只在 `storage/mod.rs`、`sealing/references.rs`；端口锁原会话、借同一事务签发固定 Community 槽及读同槽同代次的实际未绑定截止。等号为真实数据库端口加确定性时钟夹具，不是实时时钟偶遇。无外部 HTTP、前端契约或头像流程差异；不签 4.1、停写隔离或 F5/F8。候选已交主线消费，R7+B2 窗不变。

`PLAT.B3-M1.Propose.Docs`：独立工位 `task_b36087feccdb`／`ctx_941fe68f6399` 的[平台接缝裁定](verification/b3-m1-platform-seam-decision.md)已核保全 7/7。不能直接用泛批送审：Community 须在真实领取写点拒绝绕行，精确入口固定场景 3、原会话与不可延长业务上界。trace 碰撞可反序取得第二尝试行；全批按 UUID 用有界 `NOWAIT`，任一忙则整笔退出，不跳过图，F1 绑定前取全批最早截止。发布及读图的锁内最后授权与物理交付分开，已获准在途 I/O 不声称可追回。核准先做平台内闭锁和成组机制，不提前接 Community 实际领取、出站、取图、调度或共享注册；九图绝对时间预算、旧副本停写和后台原会话接缝仍待证。S1 时间语义已入活动变更：独立主库可见性确认提交，业务时刻加 24 小时与原意向取早、严格不续期。无前端契约、操作或 Wiki 使用变化，不签 4.2、S1、上线，也不领 S2 窗。

`PLAT.B3-M1.Apply`：副编排唯一平台工位 `b3-m1-claim-group`（`task_b2ab09ce8172`／`ctx_8a2a39405351`）已开工。仅改 M1 模型、平台内部端口及专属夹具，在真正的通用领取点拒绝 Community、保持头像可达，验证同一事务精确全组锁、遇忙整笔退出、最早既有截止与无部分标记。旧夹具可调整合成用途或状态，不给生产写点加测试绕过。只用独享回环 PostgreSQL，不新增迁移、注册、配置、真实出站、取图或调度；不占共享窗、不勾 4.2，也不触及 S1/S2。

`PLAT.B3-M1.Apply.Docs`（`msg_961602faaa31`）：固定 `dev@f024ee4` 候选六路，补丁 `15a3725649eb…a5712b8f`；主编排核外层 9/9、原始证据 100/100、独享 PostgreSQL 13/13，夹具补强后只重验变化目标 4/4。见[禁用泛用领取与私有成组机制](verification/b3-m1-claim-group-verification.md)。真实通用领取锁和更新只接受持久 `Avatar/Profile`，Community 不写出站意图；全组 `NOWAIT`、精确标记和提交／回滚已在模型内验证，尚无 B3 可调用的生产端口。锁忙须退出原事务，已登记行数不是当版成员完整性证明，旧 M1 deadline 不是业务绝对上界。P2 定向通过不解原两次自然 `408`。无前端合同、OpenAPI、使用、真实社区送审／取图或共享注册变化，不勾 4.1／4.2，不授 S2 窗。

`PLAT.B3-M1.Window.Propose`（`msg_4f11c49d44bd`）：副编排已派唯一只读工位 `b3-m1-window-feasibility`（`task_3de5a8d92b7d`／`ctx_a3e457582b51`），基于已验 F1、M1 和 B3 原子预留与发布裁定，交 1／9 图同源时序、保守拒绝点、后台原会话的可信来源和最小持久化／注册门。区分系统能约束的时间与微信不可承诺的响应；不延长上传窗、不补发、不伪造会话。不写代码或配置、不启库或接真实微信、不占共享窗；结果经主编排验收前不派实际领取、出站或取图。前端合同、S2 和 P2 探针不变。

`PLAT.B3-M1.Window.Propose.Docs`（`msg_f5d85faa9234`）：主编排核 [九图时间窗与后台原会话](verification/b3-m1-window-feasibility.md)、外层 8/8、唯一报告及关键公式。现允许按最早绝对期限做受控的条件准入，不延窗、不保证九图成功或回调；正余量样例不是实际最小预算。保留独立 M1 持久业务上界，下一步只准备并实证同权威、同事务的原会话与 F1 精确未绑定复验。真实送审、领取、取图、发布及全局停写仍各自待验；前端契约与操作不变，不勾正式任务，不领 S2 窗。

`PLAT.B3-F1.Background.Apply.Docs`（`msg_0bd1a5542829`）：核[后台原会话与精确未绑定截止](verification/b3-f1-background-session-verification.md)，保全原清单 84/84、协调者补充 7/7、冻结 F1 上的五路增量 `62d8b1af8361…b58415`、最终独享 PostgreSQL 6/6。合成归因绑定原 app／主体／会话、同一事务与精确槽代次；替代会话、撤销、真实等待跨截止均拒绝，普通 F1 和头像定向保护不变。生产无归因构造或消费者；不能复用为裸会话授权，也不能把 B3 业务来源移入 auth／F1。主线仍须验证真实 B3 当版、全组、M1 及组合锁。不改运行态、OpenAPI、Wiki 用法或前端，不签 4.1／4.2，不领 S2 或正式窗。

`PLAT.B3-M1.AbsoluteBound.Apply`（`msg_b52a695c678e`）：副编排已派 `b3-m1-absolute-bound`（`task_86ade8bcb64f`／`ctx_bd5eac711c14`）。仅验证 Community／场景 3 精确尝试与不可延长业务绝对期限同事务持久、锁后严格截止，以及历史无上界行不获得新资格；保留旧行和头像、原 35／40 分钟及 48 小时收件语义。新迁移只作可逆隔离装配，不注册正式运行，不接 B3 受理、出站或取图。独享 PostgreSQL 结果待核，不触及 P2 探针、S2 或前端。

`PLAT.B3-M1.AbsoluteBound.Apply.Docs`（`msg_ec4e5e2fc9e8`）：主编排核 [M1 绝对上界数据候选](verification/b3-m1-absolute-bound-verification.md)，外层 11/11、原证据 100/100、四路增量 `e43b9f7c9580…11dd48f`、最终独享库 7/7。精确 Community／场景 3 尝试与绝对截止同事务持久，锁后等号拒绝，历史空值不回填或取得新资格；头像、旧 35／40 分钟及 R5 收件邻接通过。候选禁止删除有界行以防重开，实际保留、擦除与防复活须在合流验证，不用永久保存整行代替。无生产出生构造或资格入口，无正式迁移注册、真实领取、送审或取图；独享实例已退出。前端无可观察影响，不签 4.2，不提前释放 S2 验证窗。

`PLAT.P2-ERASE-TIMEOUT.Verify.Docs`：Hub `dev@f024ee4` 的 `p2-erase-reconcile-timeout-diag`（Orca `task_fe5e95d8feba`）在独享 PostgreSQL 定向通过 1 项；14 份文件校验通过，复验见私有归档内 `report.md`。干净 HEAD 自然并发样本为 `204` 且擦除已提交；人为延迟对账提交时，独立连接见擦除已取得连接并等待同主体身份行，获得真实 `408` 后确认对账提交而擦除未提交。这只证明受控等待机制，不能解释原合流自然失败、判断其持久副作用、判定合流特有或推定旧 R11 同因。前端 `dev@fc3b7d7` 无契约或操作变化，不改文档；原工作区失败保留，不放宽预算、不重跑整套验证。

同阶段自然取证（Orca `task_acff4db4c4a0`）：从固定合流 `1fe32a7ea4b8…e1a6d26d6a3` 恢复，保留原 100 ms、并发、断言和合成手机号绑定，只执行一次原用例，未带其他工作区用例的并行负载。DELETE 返回 `204`，两次提交均获确认；独立快照见资料、同意和手机号绑定均已删除，擦除栅栏已登记，会话仍有效。未捕获自然 `408`，也无实际锁阻塞或池排队证据；作业的 `BEGIN` 计时不能单独归因于连接池。取证补丁已撤，独享服务已退出；私有归档 `p2-erase-natural-timeout-observation` 校验 15/15，报告指纹 `d0e16b1a9149680642ed8048924e00dabd4c762c4fe9c21dc693d141e6742120`。两仓契约和使用方式均未改变，不签正式 P2，也不解除原合流或 R11 阻断。只在取得同次自然 `408` 的可区分阶段与独立持久快照后再评估对照；归因于锁或池还须有同次真实等待证据。

同阶段新增自然失败证据（`msg_43de7d77f479`）：R7+B2 `task_82e338a33d79` 的 `workspace.log`（`de8ad6299f5a…a49c53b8`）和 D5＋成绩 `05-workspace.log`（`79670acfac53…7f370561`）均在 `avatar.rs:286` 发生同一擦除 `408`／预期 `204`；库测试分别 210／1／6 和 276／1／6。两次均缺同次持久结果和可归因等待，不证明根因相同，也不是 R11 上传完成错误。主编排通过 `msg_33f901067c27` 只批准原诊断包准备一个可逆 `cfg(test)` 探针：原请求与对账 pair、原 100 ms 和并发不变，记录有界阶段与独立读回；无直接证据不判锁、连接池或调度，缺提交确认不猜回滚。不启库、不跑原请求或全量，等下一次本就获批的候选自然验证再另批挂载。不占共享窗、不改客户端或生产。副编排已按原包派 `p2-erase-natural-probe-prep`（`task_f617550f47c1`／`ctx_2e514d701255`）；只准备和离线编译探针，不复现原请求。

探针准备回执（`msg_53fe2000d969`）：副编排核原始日志，主编排复核外层保全 9/9 和报告。六路测试补丁 `4366a8ce8e2f…dc4f772c608` 只匹配冻结 D5＋成绩；编译、非测试检查和无服务自检 2/2 通过，工位已撤。探针可以区分外层截止／内层 `408`，以及提交调用、返回确认和独立读回；不能分离连接池成功获取与 BEGIN，不能证明已发 COMMIT、实际行锁等待或本地丢弃后的回滚。未出原请求，未取得新自然样本；不叠 R7+B2 或 F7，不重跑单目标换绿。下一次仅在本就获批且相匹配的自然候选中另审挂载。前端 OpenSpec 和用法不变，两次工作区失败继续阻断合入。

`PLAT.K2-TRANSPORT.Apply.Docs`：Hub `dev@f024ee4` 的窄传输候选（Orca `task_b39cc8393266`）通过 12 项离线回环用例，覆盖同应用票据、等待后合成撤权或过期时零 POST、获准后一次请求、拒绝跳转及未知不补发。此证据不授予回复权，不覆盖持久额度或正式 R4 撤权；持久开送验证见下列独立切片。前端 `dev@fc3b7d7` 无合同或使用变化，不改文档；不签完整 K2 或 `PLAT.K2.Review`。

`PLAT.K2-PERSISTENCE.Apply.Docs`：Hub `dev@f024ee4` 的未注册持久候选（Orca `task_f28e96dae58f`）通过 4 项独享 PostgreSQL 用例。K1 合成已验来信实际入库，验证以原 `CreateTime` 计算的 48 小时、临发 60 秒门、停发／撤销／并发额度，以及提交前零开送、错误或未知不补发。前端 `dev@fc3b7d7` 的合同和用法不变，无需改文档。与 A1 票据和回环 POST 的贯通证据见下列对账。

`PLAT.K2-WIRE.Verify.Docs`：Hub `dev@f024ee4` 的 `k2-reply-persistence-to-wire` 候选（Orca `task_1aa21b152c56`）通过 4 项隔离贯通用例，真实 K1 入库与持久提交先于 A1 取票，票据等待后最终复验，仅允许固定一次回环 POST。提交等待或失败零出站，等待中失权／停发／过期等零 POST，受理或未知不补发。前端 `dev@fc3b7d7` 无契约影响，不改文档。正式 R4 同应用授权、撤销与停发、安全审计、迁移注册及真实微信资格仍待验；不签完整 K2 或大阶段审查。

## 待交付任务

| 工作 | 开工条件与验收 |
| --- | --- |
| **R4 可信作业** | [正式 R4 规划](../openspec/changes/archive/2026-12-07-add-trusted-job-runtime/proposal.md)与[批次任务](../openspec/changes/archive/2026-12-07-add-trusted-job-runtime/tasks.md)为后续唯一实施入口。先 `R4-CLEAN`：隔离 Linux/systemd、两个独立受管进程、真实 PostgreSQL，验单次兑换、撤权与停收后同应用有界清理；再 `R4-READ`：验最终正文交付、失权及无安全输出时拒绝。完成固定候选回归和独立审查才签受控 R4。维护、读取、业务出站分别授权；不从 CLI 参数构造可信身份，不改微信回调协议。现有候选只作证据，未实现或启用此规划。 |
| **K2 客服回复** | 等 R4 的可信操作者、独立回复权限和停发能力。消费 K1 已验收件；验错应用、撤权、48 小时临界、并发额度、未知不补发与回环只开送一次。无用户 HTTP；真实回复另验微信资格和人工回复冲突。 |
| **W1 反馈同步** | 等 R4 的可信执行、持久留存与安全输出。只用同应用稳定凭证，验证失败页不当空页、重叠分页去重、应用隔离、撤权和停同步后有界清理，不新增用户 HTTP。 |
| **W2 反馈附件** | 等 W1 的父记录与 R3 净化端口。验独立授权、过期、错父记录、坏字节、安全输出和撤权。不依赖私有持久盘或 M1，不新增用户 HTTP。 |
| **S1 订阅发送** | 等 R4 的可信执行及实际已提交业务事实。用并发 PostgreSQL、宿主替身及回环联验：业务回滚不发、已提交事件最多开送一次、租约失效和结果未知不补发；验证本人观察接口，随交 OpenAPI 和 Bruno。 |
| **S2 订阅回执** | 等 S1 持久受理，在 R5 的唯一回调按应用和可靠的精确 ID 关联。验早到、无 ID、冲突、取消及提交后 ACK；无可靠关联时不猜配。 |
| **R8 Linux 部署** | 可独立验证默认关闭的镜像。私有媒体另验受管账号、网关、持久卷、备份恢复和回收，按[部署操作](wiki/deployment.md)和[文件升级与签收](private-file-lifecycle-verification.md#升级与签收)保留证据。 |

Orca 队列中的 K2 → W1 → S1 是历史共享写窗顺序，不是业务依赖。正式 R4 和各自前置齐备后，按实际依赖重排原任务，仅串行协调共享注册点。W2 消费 W1 的父记录及可信附件关联，另依赖 R3 净化；S2 消费 S1 同次已提交的受理快照及同事务撤回端口，另依赖 R5 唯一回调登记，不以 S1 真机启用作为 S2 受控接线的前置。准备分支和合成结果只供实施参考；按现行接缝逐项移植、验证，不把旧基线整支合入。未经授权不调用真实微信服务或使用用户数据。

**当前调度调整**（`msg_c384fb761e52`）：M1 绝对上界原工位继续。授副编排一处 S2 **隔离候选**注册窗，去掉 K2／W1／S1 正式链的非业务等待，复用 S1 同次快照、撤回成交事实、S2 归约和唯一 R5；保持关闭，只补标准注册与真实提交确认未知等缺证，不新增端点、不重跑完整旧回环。旧正式卡 `task_93b825b639f0` 保持待办，Orca 不支持改其依赖；唯一隔离子任务 `task_1a05c2817603`／`ctx_a5500168687e` 已启动静态准备（`msg_ba4deda25be3`），仅依赖已验快照、撤回、归约、R5 四项。主线 P2 已预热，须等 M1 释放编译／数据库负载并明确交接才采样；S2 在 P2 让出后才能启动编译、数据库或 HTTP，静态准备可并行。不打断事务、不干预归属不明的数据库。R4／R8 只读核对未找到获批宿主：共同需要独占非生产 Linux/systemd，R4 另需专库、独立运行身份和私有凭据交付，R8 另需受控网关、私有持久卷和一致恢复权限。停止重复静态准备；K2／W1／S1 正式权限门不降级。前端合同、生产和真机均不变。

**联调 Linux 资格**（`msg_4b4902c4fe6d`、`msg_73c7221f744d`）：主编排已复核副线只读预检报告及摘要。两台仅内网宿主均在 SSH 主机身份核验前停止：工具可发现，但没有证据证明当前入口按独立可信的信任锚校验主机密钥。预检工位未发起远端调用；可达性、架构、systemd、工具、资源和隔离权限均未核，不能签 R4／R8。任一台的既有授权入口能独立证明严格拒绝未知或变更的主机密钥后，即可单独恢复原范围的只读核验；替代私有入口须另获授权。凭据及主机信任材料留在本机私有配置；不改宿主、不打开公网。若后续有必须使用公网的验收，再单列范围和缺证申请。此门不阻塞本机 B3 与前端退云准备。

## 大阶段审查

副编排在各里程碑的代码与对应回归齐备时安排独立审查：`PLAT.R4.Review`（正式可信执行核心）、`PLAT.K2.Review`（客服回复）、`PLAT.FEEDBACK.Review`（W1/W2 反馈链）、`PLAT.SUBSCRIPTIONS.Review`（S1/S2 订阅链）、`PLAT.R8.Review`（部署与媒体边界）。只审该阶段的固定差异，不把前置候选、真实启用或他线成果当作已签收。跨线的 D4→D5 和 B3-AUTH→B3 接缝由主编排按测速计划统一做集成审查；平台仍单独验收自身接口和回归，不重复派同范围的审查。每阶段按[统一收尾规则](openspec-stage-closeout.md#阶段收尾的触发与去重)登记双仓文档影响、审查证据与未闭环事项。

## 每张卡继承的边界、工具与验收

- 任务只改明确授权的领域路径。共享注册点作为串行窗口协调：`src/app.rs`、平台设置与运行态、微信集成和配置模板；模型注册和迁移编号；HTTP、DTO、OpenAPI；任务、worker、调度和测试注册；`Cargo.toml`、`Cargo.lock`。领取窗口后再核对基线、迁移编号和生成结果，提交并验收后交接。
- 依项目工程规则使用 Loco、迁移、OpenSpec 和 Bruno。公开合同先写规格增量；无公开 HTTP 的内部任务不单独造 Bruno 请求，复用回调的消费者仍要验证持久 ACK。涉及 `/api` 的改动执行 `cargo api-docs`，随代码交付对应 Bruno。
- 使用[隔离验证环境](../tests/README.md)和[Bruno 运行器](../tests/bruno/README.md)。应用隔离用两应用及合成主体，故障、租约或并发用专库真实连接与回环替身；不打印凭据、正文、上游响应或完整通知目标。没有隔离条件则报缺项，不以跳过代替通过。
- 副编排按 `阶段 ID｜判定｜证据或缺项｜下一步` 主动向主编排报告，附基线、验收级别、双仓文档对账、共享写窗归属与恢复条件；原始回执留在平台 Run。按工程规则运行工作区检查和 `openspec validate --all --strict --no-interactive`；整个变更完成才同步主规格与归档。每次完成一个需求，确认上一项资源已释放，或说明保全和后续释放条件。
- 本轮不代做实机与生产验收，由用户择时执行。每项在对应验收页记录待验基线、前置权限和环境、操作步骤、预期结果、脱敏取证与失败或停用方式。真实微信资格、调度、权限和上线启用保留待签收，不以回环、替身或静态检查代替。遇实机卡点，延期受影响的步骤或任务，记录影响范围与恢复条件，继续推进不依赖它的工作。只有缺失的能力或实测结论是硬依赖，或继续会造成重大返工、数据与权限风险或误启用时，才暂停受影响的工作；还有独立任务就不暂停整条线。
