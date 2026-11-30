# Precision Speed 双仓派发与退云验收计划

**交付终点：** Orca 管理的 `precision-speed` 前端与自有服务器上的 Miniapp Hub 配套交付。目标包的自有业务只走 Hub，不运行 CloudBase SDK、云函数、数据库、云存储或旧云运行时回退；微信原生能力和获准的第三方直连测速保留。这里记录派发顺序；实际派发状态以 Orca 回执为准，不批准生产操作。[产品范围](README.md#双仓交付) · [待用户实测](verification.md#待用户实测)

## 迁移边界

- 双仓按新契约直接替换，最终源码、配置、测试装配和目标构建不保留旧接口兼容层、旧 DTO 别名、双后端开关、CloudBase SDK／业务运行时或自动回退。未切换的旧发布包保持原状；历史 Git 版本和单独授权的一次性迁移工具不进入新业务链路。在替代能力未齐前，不发布不完整候选，也不以新增兼容代码填缺口。
- 编排者和 worker 不做任何真机调试、设备联调或目标 AppID 实测。允许静态检查、离线构建、夹具、真实本地服务的回环联调和宿主替身；设备验收步骤、通过条件与停用方式留给用户，不勾选未完成项。
- 联调优先使用真实 Hub、PostgreSQL 和实际使用到的 Redis，不以进程内替身代替现成且获准的依赖。可用适用的公开目录与获准的非敏感样本；目录收录不授予访问节点的许可。开发连接可做获准的连通性和只读核对；带写 Rust／Bruno 测试继续遵循专库护栏，检查角色、权限与隔离，不把开发连接直接代入。Redis 仅在所验路径需要时接入。仅对无授权的第三方调用和必要的故障、竞态或精确边界使用替身和夹具。凭据只由本机配置注入，不写文档、夹具、日志或回执。

## 两条任务线的最终验收

- **微信小程序通用能力**：副编排按现行[通用能力计划](../../miniapp-platform-dispatch-plan.md)逐项推进至实现和适用回归验收。仅完成协议、替身或合成候选不算正式作业接线；缺可信宿主等硬依赖只阻塞依赖项，不能停止其他独立工作。
- **Precision Speed 双仓**：Hub 与 `precision-speed` 前端各自完成已确认范围，并用固定的双端版本通过 C4 贯通联调。优先使用真实 Hub、PostgreSQL 及所验路径实际依赖的 Redis；覆盖正常、拒绝、故障及恢复。新业务只走 Hub，不保留旧协议兼容或 CloudBase 回退。单仓通过不算双仓完成。
- **交付与上线分开**：阶段收尾整理两仓文档；用户择时执行的实机和目标环境验收单列，不用替身补签，也不因此堵住开发与受控联调。生产切流与关停不在本轮自动执行范围内。

## 当前基线和可复用结果

- 计划核对基线：Hub `dev@f024ee4`，前端 `dev@fc3b7d7`。双仓主工作树已有改动，派发前重新核对 `dev`，实施用各自独立的 Orca 工作树。准备候选只能择需移植，不当作已合入基线。
- 测速 Run `run_ca8131ae779b` 的定时同步和域名告警规格候选、微信合法域名调研已完成，尚未合入；匿名选站 V0 已有双端回环验收，不重做原课题。社区 Run `run_1c8cd943778b` 的文字与维护为受控交付，客户端适配候选不是目标包。Figma 原型阻塞只影响需要该原型签收的客户端工作。
- 通用 Run `run_55d3c6a5c81f` 由副编排协调。R4 已通过 K1 回归及 SQL 原型隔离验证，未经过正式可信入口；R8 静态候选通过，未做目标 Linux、网关或私有卷实跑。两者不按准备成果解锁正式依赖。

## 第一批：冻结合同与依赖，四项可并行

用表中完整工作包 ID 加 `.Propose`、`.Apply` 或 `.Verify` 指代具体验收阶段，不直接用历史工位号。保留原 Orca Task ID 与 OpenSpec 编号。前端配对验收入口是 `precision-speed` 仓的 `docs/product/openspec-stage-closeout.md`。各阶段还须通过[统一签收判据](../../openspec-stage-closeout.md#loop-怎么判断继续等待或结束)。

| 工作包（合同阶段） | 产出与写入边界 | 验收 / 阻塞 |
| --- | --- | --- |
| **`PS.CATALOG.A1` · Hub 测速合同** | 将现有定时同步、域名去重和告警候选按差异并入 `add-precision-speed-testing`，保全已交付勾选及主工作树文档整理。固定只用指定 `CN.csv`，最多三个合格节点。 | 严格校验 OpenSpec。告警用主机和有效端口归集，不合并测速节点；可选微信域名过滤需保留显式端口语义，另排，不阻塞目录主线。 |
| **`PS.SCORE.A2` · 成绩双端合同** | 在成绩上报变更及前端对应规格冻结字段、口径资格、授权、留存与删除、公开预览和受控样本。定义列表、百分位和撤回合同，不改运行时代码。 | 双端验收场景明确：拒绝仍测速，同意后自动私下上报，逐条确认才上榜。真实数据处理和上线仍待签，不阻塞合成契约。 |
| **`PS.COMMUNITY.A3` · 社区 R7 准备** | 分离文字工作流、最终会话授权、维护与清扫接缝；核准已有协议和未完成动作的处置，不占共享启动注册。 | 合成场景及写入边界可独立交付。正式可信维护仍等 R4；Figma 不阻塞后端契约。 |
| **`PS.CUTOVER.A4` · 前端旧云依赖矩阵与接线顺序** | 在前端仓盘点登录、成绩排行、社区、媒体、维护、云环境选择和构建链；为每个调用指定 Hub 对应能力、前端负责人、替身和退出判据。输出可脱敏迁移清单，不读真实库存或凭据。 | 所有旧云入口都有替换或经确认退役的归属；把缺接口、仍有旧包依赖、允许保留的微信原生能力分别列出。此工位只盘点，不和 A2 写同一规格。 |

### A1 合同阶段对账

Hub `dev@f024ee4` 的 A1 规格候选已验收（Orca `task_76e9c3f89a02`，独立工作树尚未合入）；记录固定目录、默认关闭的定时同步、端口形态对账、持久去重和运维告警。`openspec validate add-precision-speed-testing --strict --no-interactive` 与差异格式检查通过，既有 V1 门与勾选不变。

前端 `dev@fc3b7d7`：已核对 `add-network-speed-test` 的候选合同和 `wx.request` 传输、域名前置及错误行为。A1 仅改变 Hub 目录运维，不改变客户端请求、候选响应、节点准入或用户操作，前端本阶段**无文档变更**；可选微信只读监控不在本批。实现阶段再核对 Hub 使用指南、状态页和前端影响，实际启用待用户实测。

### A2 成绩合同阶段对账

Hub `dev@f024ee4` 的 `add-precision-speed-result-reporting` 契约候选与前端 `dev@fc3b7d7` 的 `add-network-speed-test`、`add-mini-program-experience` 规格候选已对账（Orca `task_cdfaaebcb2a5`、`task_6d0293d0b3fe`）。双方对同意后私有上报、拒绝仍测速、本人行权、逐条公开、168 小时窗口及 20 条比较门槛一致；两仓各自的严格校验通过。候选仍在各自工作树，未合入；可作为 B3/B4 合成实现的固定合同，不代表上线资格。运行时、使用说明与验收状态在实施阶段同步，真实资格、留存策略和隐私告知待签。

A2F 初次运行 `pnpm spec:list` 意外从本机缓存安装依赖并触发 `postinstall`（报告下载数为零；只影响该工位忽略目录，未改配置或锁文件）。后续仅规格工位直接调用已安装的 `openspec`，避免包管理器命令隐式执行安装。保留候选与证据，后续按上一项需求资源清理规则处理。

## 第二批：后端切片和前端适配准备

编号表示依赖方向，不给独立产出凭空加串行依赖。同一批取各仓的最新已验收基线；凡共享入口只在领取写窗口后接线。

| 工作包 | 开始条件 | 交付和验收 |
| --- | --- | --- |
| **`PS.CATALOG.D1` · 域名投影**（旧 B1 部分） | A1 | 规范化主机和有效端口，保留端口形态和用途；不重排候选、不泄露原始 URL。投影回归通过后交 D2。 |
| **`PS.CATALOG.D2` · 持久增量**（旧 B1 部分） | D1；迁移注册窗口 | PostgreSQL 证明静默建基线、原子发布与持久去重、回退/补导隔离、删除后重现不再报、并发每日认领独占及提交失败闭锁。交 D5 已确认认领端口；不在目录事务中发送。 |
| **`PS.CATALOG.D3` · 定时拉取**（旧 B2 部分） | A1；任务和调度注册窗口，不等 D2 | 验默认关闭无请求、明确 UTC 时刻、启动不补跑、手工与定时共享单飞。调度及任务接缝交 D5；目标环境实际时钟与受管进程另验。 |
| **`PS.CATALOG.D5` · 拉取到告警贯通**（旧 B2 部分） | 受控替身切片可用已验收 D2、D3 候选；正式合流等 `PLAT.CATALOG-D4` 平台接线验收与共享窗口 | 验无显式路由不认领、仅本轮确认的成功可认领、认领提交后每路最多一次、拒绝或未知不补发、失败保留旧有效目录。用真实隔离 PostgreSQL、受控上游与通知替身；真实外送和可选微信域名只读监控另列。 |
| **`PS.SCORE.B3` · 私有成绩接收** | A2；接线时领迁移和 HTTP 注册窗口 | 验同应用会话、授权撤回、同轮幂等、口径不符拒绝、私有留存和删除，不让私有结果进入公开样本。默认关闭；交 OpenAPI 和隔离 Rust／Bruno 证据，解锁 C1 私传。 |
| **`PS.SCORE.B4` · 榜单读与比较** | A2；只读切片先用合成样本；公开写接线等 B3 归属和版本 | 验稳定分页、同站同口径样本门槛、撤回或到期退出、本人逐条确认及公开字段裁剪，解锁 C1 榜单。 |
| **`PS.COMMUNITY.R7` · 社区文字与维护**（旧 B5 的核心） | A3；无 R4 依赖的文字、作者、案件和会话切片可先做；正式可信维护等 `PLAT.R4.Verify` | 各切片按社区变更的 R7 接缝分别验收；正式 R7 须验证最终授权、业务状态和受控清扫。作者删与案件保全通过只签对应切片，不替代正式维护。 |
| **`PS.COMMUNITY.B2`／`PS.COMMUNITY.B3`／`PS.COMMUNITY.B4` · 话题／图片／成绩附件**（旧 B5 的后续） | 按 R7 → 话题 → 图片与成绩附件排程。受控图片用平台媒体接口；附件消费已确认归属契约，可用合成登记，不等榜单上线 | 分别验话题归属与读写、图片审核和隔离、附件逐条确认与不可变裁剪；附件不进入公开榜单样本。受控通过可交 C2，生产媒体另等 `PLAT.R8.Verify` 的目标环境签收。 |
| **`PS.SESSION.B6` · 前端共用会话与配置接缝** | A4；与 A2 客户端规格协调 | 单一前端工位持有会话、HTTP 运行时和构建入口。分开验宿主替身、真实 Hub 会话回环、页面注册及业务消费者换号与回执栅栏；前两项通过不签后两项。正式接线供 C1/C2 消费，不提前切换生产默认。 |

### D2 持久增量切片对账

Hub `dev@f024ee4` 候选 `ps-d2-domain-discovery-pg`（Orca `task_c4ca3327b3d5`）已核对工作树差异、实际模型接缝与 `docs/miniapps/precision-speed/d2-verification.md`：原样纳入 D1，未纳入 D3；报告真实独享 PostgreSQL 上目录库测 23 项、旧目录集成 4 项、D2 集成 4 项通过，格式、Clippy、OpenAPI 和严格 OpenSpec 通过。认领提交失败不产生发送资格；没有复现服务端已提交但客户端断连，也未测试正式调度或外送。可作 D5 受控接线输入，迁移窗口由主编排交接，不当作已合入迁移。前端 `dev@fc3b7d7` 的候选 HTTP 合同及节点准入无变化，本切片无需前端功能文档改动。

### D5 受控接线对账

`PS.CATALOG.D5-CONTROLLED.Apply.Docs`：Hub `dev@f024ee4` 的 `ps-d5-catalog-controlled` 候选（Orca `task_35937f919015`）在同一任务槽贯通合成上游、真实独享 PostgreSQL 的发布与认领，以及通知替身。4 个 D5 用例和 37 个定向回归通过；既有健康文件锁用例初跑失败，最终串行复跑通过。正式任务仍没有通知路由，D4 的配置、消息模板、逐路诊断和正式同轮合流待验，不勾 6.5。前端 `dev@fc3b7d7` 的候选请求、准入、域名配置要求和用户行为均未改变；本切片无需前端文档改动。证据见候选的 `docs/miniapps/precision-speed/d5-controlled-verification.md`。

`PS.CATALOG.D5-PLATFORM.Apply.Docs`：同一工位的正式平台接线候选（Orca `task_bdd1c6637dbb`）通过 46 项任务、诊断、通知、SMTP 和 CLI 用例。任务在同一文件槽和设置快照内贯通真实 PostgreSQL 与实际平台路由、模板和派发，渠道用本地替身，上游使用受控注入；不声称已从正式固定上游到真实供应商验完整一轮。前端 `dev@fc3b7d7` 的候选 HTTP、准入和用户行为无变化，无需文档修改。详见候选的 `docs/miniapps/precision-speed/d5-platform-verification.md`。持久逐路审计取得独立迁移窗口后验证；日志不能代替审计，不解锁 6.5 或 `PS.CATALOG.Review`。

`PS.CATALOG.D5-AUDIT.Apply.Docs`：同一工位的逐渠道持久审计候选（Orca `task_c2ece00a8838`）通过 63 项定向用例。初始状态与认领同提交，发送后只回写脱敏分类；升级不为旧批次编造结果，中断或写回失败不产生重发资格。三轮专库已清理；未复现服务端成功提交后客户端失联。前端 `dev@fc3b7d7` 的 HTTP、准入及用户行为无变化，本切片无需前端文档改动。证据见候选 `docs/miniapps/precision-speed/d5-audit-verification.md`。

`PS.CATALOG.Review`（Orca `task_260b1bd2f30b`）已审 Hub 基线 `f024ee4`、跟踪差异 SHA-256 `94505eafa236a6b23348b8f7f7e70633aa32a4e52dbfcbd23723989ede7850bb` 及 24 个未跟踪交付文件（清单内容指纹 `16a827017d147d20be6c92e0eb8dc90d0662815828e6a635474928fa703a2c77`）。代码阻断：共享派发截止可能先于渠道闭包检查，未选路被分为 `NotSent` 而非 `Skipped`，触发整批审计回滚，已确认的接受结果也只剩初始未知。原 D5 工位已交窄修复（`task_e038972f71ba`）：同一路由快照下未选路固定为 `Skipped`，保留已选结果和数据库约束。两条新增回归修前失败、修后通过，连同部分选路原子落库共通过 41 项命中回归；前端无影响。原审查工位仅复核修复差异（`task_75455e7a3f55`），核对修前/修后证据及固定候选差异后关闭该代码阻断；未重新执行原审查。

`PS.CATALOG.D5.Verify` 收尾候选（`task_a49fabce5197`）已叠 A1 五文件及运维说明；A1 原工位已通过 Orca 移除，原任务 `task_76e9c3f89a02` 的五文件、基线和补丁有可恢复归档，分支保留。候选列出主树文档重整冲突，待主编排对账。干净隔离配置的真实 CLI 核对默认停用、缺专路和只列调度；回环验证坏 CSV 保留旧目录与联网成功证据；隔离库释放日限额后不重放旧批次；锁定版 Loco 的 UTC `next` 用不同 `TZ` 验证，不等同在真实时点派发。前端 `dev@fc3b7d7` 三种传输仍走 `wx.request`，显式端口证据不能用告警归并替代，用户行为不变。证据见候选 `docs/miniapps/precision-speed/d5-integration-verification.md`。

`PS.CATALOG.D5-OPS.Apply.Docs`：值守单批只读任务 `precision_speed_catalog_batch` 已有候选（`task_4bab4cbcffa8`），在独享 PostgreSQL 的最小权限读角色下通过真实 CLI 和 5 项目录回归。该任务在同一只读快照返回 171 个合成规范键及脱敏状态，查询前后认领、待发和审计无变化；前端接口与用法无影响，不改前端文档。候选手册已补前置、拒绝、停用和恢复，待主编排合流。`PS.CATALOG.Review` 仅复核此新增差异（`task_9d76419a4d65`）：查询与权限边界通过；共享 CLI 在任务前的启动错误可能携带连接凭据，阻断签收。原工位在共用输出边界交付修复（`task_68001d582682`），合成无连接失败与撤销只读列权限等 8 项回归通过，前端无影响。原复核者仅复审此差异（`task_9ab18439f478`）：已关闭启动凭据泄漏阻断，但共同入口抹平了应用登记冲突、目录版本冲突／不存在及同步限速／超时／坏 CSV 等既有诊断。原工位已恢复上述固定安全分类（`task_fa67a560352f`），两条真实 CLI 红绿与相邻受控回归共 8 项通过，原错误输出仍关闭。原审查链只复核此次差异（`task_e22f8177a889`），确认固定分类恢复且原始错误不透传，关闭诊断回归；未重审目录全量。

`PS.CATALOG.D5.Verify.Docs`：A1 与 D4 的活动规格增量、Hub Wiki、通知技术说明和[合流验收记录](d5-integration-verification.md)已同步到主工作树的文档候选，保留既有文档重整与已交付勾选。两仓严格 OpenSpec 校验通过（Hub 16 项、前端 7 项）；前端合同和用法无变化，不改前端文档。此步没有合入运行时代码。已审查运行时随 60 个候选文件保全在本地 `Orca handoff` stash `34b6debe2f1be7b5eebfd0f567e31b62528802e8`；原 `ps-d5-catalog-controlled` 工位已通过 Orca 移除，接续时按固定基线恢复，不依赖原路径。

物理提交失联、真实部署角色和受管执行权限未验。最小诊断聚合、本轮成功凭据、防止两处 DNS 校验漂移作为独立建议处理。6.5 保持未勾选，不代替目标环境演练或启用。

### B3a 私有成绩领域切片对账

Hub `dev@f024ee4` 的 B3a 候选（Orca `task_8be5062f35fa`，`ps-b3a-score-receipts` 工作树）已交付资格判定、接收时窗、同轮首写和本人行权的领域裁决。定向 Rust 13 项通过、0 忽略；未注册入口、未使用真实数据库，未合入。B3 正式验收仍须接平台会话及真实同意代次，用 PostgreSQL 证明最终授权、竞争唯一性、迟到删除和到期，以及私有记录与活动投影、样本的原子退出。D2 的迁移注册窗口已交接给 B3 持久化（`task_cf5345fcdf43`）。原平台接缝只有会话行号和同意事件 ID；平台 `PLAT.B3-AUTH` 候选现已提供同事务的会话签发及当前同意生效时刻，已交接给 B3 工位。正式撤权、再同意及换会话仍须在成绩消费者接入后复验，不在成绩域直接读取共享授权表。

前端 `dev@fc3b7d7` 已按 A2F 候选核对：接口合同未变，私有接收仍待正式 Hub 交付，本切片无须改前端行为或使用说明。两仓不勾选正式接线、双端运行或真实启用；不归档整个成绩变更。

### D5 与成绩隔离合流对账

`PS.CATALOG.D5-SCORE.Apply.Docs`：Hub `dev@f024ee4` 的 `ps-d5-score-composition` 候选（Orca `task_743d282bd259`，组合 `1fe32a7ea4b8…e1a6d26d6a3`）恢复已审 D5 与已签收的受控成绩候选。三份共同迁移逐字一致、各注册一次；真实独享 PostgreSQL 与标准 CLI 验证 29 条迁移登记、目录与成绩默认关闭，并确认违规移除隐私配置仍原子拒启。静态白名单只恢复原停用指引，不输出错误链；合规新版可停用。fmt、全目标 Clippy、OpenAPI 和严格 OpenSpec 通过。前端 `dev@fc3b7d7` 的已验成绩候选契约无变化，不改前端文档；详见候选 `docs/miniapps/precision-speed/d5-score-composition-verification.md`。

工作区 383 项通过、1 项失败、8 项忽略：P2 头像对账与资料擦除并发场景，擦除响应实得 `408`、预期 `204`。与旧 R11 的头像上传完成超时不是同一个请求；根因及合流影响未证实。副编排的[机制诊断](../../miniapp-platform-dispatch-plan.md)（`task_fe5e95d8feba`）证实同主体锁受控等待可触发 408 且该次擦除未提交；自然点测为 204，不能外推原失败。随后在原冻结组合做[一次自然取证](../../miniapp-platform-dispatch-plan.md)（`task_acff4db4c4a0`）：原 100 ms、并发及断言下返回 `204` 并确认擦除提交，未带原工作区其他用例负载，未复现 `408`。不做无失败信号的基线对照或重复验证。只接收组合边界和诊断证据，不签完整合流或 D5；取得同次自然失败的阶段及持久证据后再评估对照，关键回归门恢复后仅复核新增共享差异，不重做目录与成绩原审。正式调度、通知、实际成绩政策、真机与生产仍未签收。

`PS.P2-ERASE-TIMEOUT.Verify`：主线已派 `ps-p2-erase-workspace`（`task_bd9d018e6fef`／`ctx_da2df5dbfaf4`）。仅在新工位用已验可逆探针 `4366a8ce8e2f…dc4f772c608` 挂匹配 D5＋成绩原组合，按原 `cargo test --offline --workspace --locked --no-fail-fast` 与默认并行只取一次自然样本。保留 100 ms、原并发和断言；先核指纹和隔离条件，实际采样与编排内其他高负载验收错开。不先做额外点测或基线全量、不叠到 R7+B2、不改运行态。未复现或同次证据不足都不解两次红门，收证并撤探针。B3 不再加重复机制切片；待 M1 上界结果核准后，以真实受理到持久待审的组合为下一交付单位，和出站／取图及发表分别过门。

`PS.P2-ERASE-TIMEOUT.Verify.Docs`（`msg_0f96bf415ba4`）：[本轮取证](../../verification/p2-erase-workspace-observation.md)归档 12/12，恢复及撤探针指纹一致。专库 PID 的回环监听正常通过按进程检查，但全端口监听者的单 PID 断言未通过；原始监听清单未保存，不能确定是同实例继承、陌生监听或输出格式。未创建试验角色、未注入凭据或运行 `workspace`，不是原请求不复现；两次 `408` 及根因未知原样保留。自建进程、端口与目录退出已核，窗口已明确交还 S2（`msg_a40a3fee4ae6`）。本轮不补跑；下一轮先在受控自建实例证明监听归属及失败输出可取证，再单独审批原矩阵，不弱化隔离、不碰既存实例。前端无影响：未运行请求或改变行为。

`PS.P2-ERASE-TIMEOUT.Preflight`：B3 受理组合退场后，复用原 P2 工位派 `task_9a8e408b58a3`／`ctx_f73e84064ed8`，只启动一套自建短时回环 PostgreSQL 核监听归属与输出，不注入测试凭据、不接触既有 PG、不编译或运行原请求。不能证明身份仍闭锁；预检已核 [监听归属与文本误拒](../../verification/p2-erase-pg-listener-preflight.md)：真实 `lsof -Fp` 返回一个自有 PID 加正常 `f` 字段，原整行比较误拒；结构化双查证实同一 IPv4 回环 socket，离线判定 4/4。旧失败未保留输出，不能推定同路径。预检未运行原矩阵、不解两次 `408`。

`PS.P2-ERASE-TIMEOUT.Verify`（修正启动器后的一次采样）：复用原工位，已派 `task_d57223a42c83`／`ctx_0921c71f7686`。仅在新私有启动器按双路结构化规则证明自建实例归属、不放宽角色与回环护栏后，执行原工作区命令一次；预检失败即停。冻结组合、六路探针、100 ms 与默认并行不变，不动本机既有实例或前端。独占本批重负载窗，待证据回执后再排下一 B3 组合。

`PS.P2-ERASE-TIMEOUT.Verify.Docs`（`msg_1d6d6b9cc149`）：核[工作区单次自然样本](../../verification/p2-erase-workspace-sample.md) 24/24、实际原命令 23 组与 386 通过／8 忽略、退出 0（含两项探针自检）。同请求 DELETE `204`、对账成功，独立连接见两臂完成后的持久差异。`AcquireOrBegin` 约 84 ms 包含池获取、BEGIN 和事务装配，不是锁／池因果证据；原始失败无同次证据、不是 R11。两次自然 `408` 仍阻断，不用这次 `204` 放行、不加跑。探针及自建资源均已退，前端用法无变化，窗口改给 B3 后台精确领取。

### B3 持久化切片对账

`PS.SCORE.B3-PERSISTENCE.Apply.Docs`：Hub `dev@f024ee4` 的 `ps-b3-score-persistence` 候选（Orca `task_cf5345fcdf43`）叠入 D2 迁移与平台授权事实接口，在同一事务验证当前会话、同意代次、接收上下文、登记和轮次首写，提供本人行权及 B4 同事务退出接缝。独享 PostgreSQL 通过 5 项 B3、2 项平台授权用例，另通过 13 项领域及 1 项集成；旧工位已通过 Orca 移除，分支和可恢复归档保留；见该任务归档内的 `docs/miniapps/precision-speed/b3-persistence-verification.md`。前端 `dev@fc3b7d7` 的合同和用户行为无变化，无需改文档。正式用途登记、HTTP、Bruno、双端联验、B4 真正退出与恢复栅栏均未交付；测试 schema 放行用途不等于正式装配，不勾 2.1。

### B3 独立上报用途对账

`PS.SCORE.B3-PURPOSE.Apply.Docs`：组合候选（Orca `task_ff0df7086c10`，Hub `dev@f024ee4`）接入默认关闭的独立上报告知与同意。停用用新版声明关闭上报，仍允许本人撤回历史同意；重开须重新明确同意。真实回环 Hub 的 Bruno 新增 8 项、原隐私回归 60 项及 Rust 26 项通过；OpenAPI 仅改现有说明。前端 `dev@fc3b7d7` 的请求形状不变；客户端须按 A2F 消费独立用途、说明、状态及历史撤回，实际接入待 C1。不允许已启用部署向旧二进制回落；真实政策、全部承接实例升级及权限须另验。详见候选 `docs/miniapps/precision-speed/b3-purpose-verification.md`；不签正式成绩入口或 2.1。

### B3 私有成绩 HTTP 切片对账

`PS.SCORE.B3-HTTP.Apply.Docs`：Hub `dev@f024ee4` 的 `ps-b4-publication-persistence` 候选（Orca `task_5af491a78f0e`）按 A2 新增签发、提交、本人单项／分页与删除，正常启动后才注入合成资格和密钥。回环专库通过 2 项 HTTP、12 项 Bruno、18 项接收核心和 7 项 OpenAPI；停收仍可本人读删，删除同时移除公开样本。原启动用例的两处空连接回归已按原断言补证（`task_b73320146b6c`）。应用登记回归原因是旧清库夹具与成绩外键不符；`task_9a789e6c0590` 改用两个独立迁移的空 schema，保留原并发登记、反序重建和完整比较断言，不改运行行为。补证后请求目标 35／35，工作区 341 项通过、7 项原有忽略；fmt、全目标 Clippy 和 OpenAPI 同步检查通过。只签受控 Hub 切片。详见候选 `docs/miniapps/precision-speed/b3-http-verification.md`。

前端 `dev@fc3b7d7` 的 A2F 配对候选 `add-mini-program-experience/cloud-delivery.md` 已核对既有五操作合同，补记受控 Hub 证据、待接入和待验项，未改客户端行为。正式资格发行、生产期限、受管密钥、配额和恢复栅栏另签；当前不勾 2.1／2.2，不签 C1 或正式联验。

### B4a 公开读核切片对账

Hub `dev@f024ee4` 的 `ps-b4a-leaderboard-read` 候选（Orca `task_d492c6be9e91`）提供公开投影分页、已加载 ID 重验和临时比较；报告 11 项离线回归通过，包括 20 条样本的分方向百分位和减至 19 条后的空值。候选未注册或合入。跨页提交水位、一致性读、登记核验、签名鉴权、限流和真实公开／撤回仍待正式接线；适配器不能把私有成绩或帖子附件传成公开样本。前端 `dev@fc3b7d7` 的排行契约无变化，本切片不改前端，不能解锁 C1 正式排行接入。

### B4 持久化切片对账

`PS.SCORE.B4-PERSISTENCE.Apply.Docs`：Hub `dev@f024ee4` 的 `ps-b4-publication-persistence` 候选（Orca `task_f2984925c477`）沿用 B3 本人事务和 B4a 读核。独享 PostgreSQL 通过 6 项 B4 用例，另有 32 项领域及相邻回归通过。发布只接受已绑定到当前版本的显式确认证据；公开投影和样本随私有删除或到期同事务退出。覆盖先删／先公开、旧版撤回和失败回滚；尚无生产确认证据构造入口，也未实现正式列表提交水位、游标签名、比较请求资格核验或 HTTP。前端 `dev@fc3b7d7` 的合同和用户行为均不变，无需改文档。证据见候选的 `docs/miniapps/precision-speed/b4-persistence-verification.md`。本切片不勾完整 B4，不解锁 C1 正式排行接入或 `PS.SCORE.Review`。

### B4 榜单一致性读取切片对账

`PS.SCORE.B4-READ.Apply.Docs`：原 B4 工位（Orca `task_c423bfd0fd78`）新增按应用、随发布事务提交的水位，以及同一只读快照内的页与已加载 ID 核验。3 项新增 PostgreSQL 用例连续三轮通过，覆盖锁等待、回滚、同毫秒新发／重发、撤回／到期和读取失败。迁移只接受无活动投影的旧库，不猜补旧代次。前端 `dev@fc3b7d7` 的合同与用户行为不变，无需改文档；见候选 `docs/miniapps/precision-speed/b4-read-verification.md`。游标签名、正式鉴权与 HTTP、临时比较入口、预览确认及前端联验仍待交付，不签整阶段。

### B4 游标签名切片对账

`PS.SCORE.B4-CURSOR.Apply.Docs`：原 B4 工位（Orca `task_b783d9dfc2b8`）的独立密钥签名绑定应用、已认证主体或匿名、首屏时间和固定期限、提交水位与页界限；身份不进入可解码载荷。签名单元 3 项、真实隔离 PostgreSQL 分页 1 项、读核 2 项通过；非法游标在存储前拒绝。前端 `dev@fc3b7d7` 的合同和用户行为不变，无需改文档；见候选 `docs/miniapps/precision-speed/b4-cursor-verification.md`。生产密钥装配、正式认证与 HTTP、预览确认及双端运行仍待交付，不签整阶段。

### B4 本人预览与独立确认切片对账

`PS.SCORE.B4-PREVIEW.Apply.Docs`：原 B4 工位（Orca `task_92f09d1bfe79`）交付零写预览与单独确认入口，凭证绑定当前本人会话、版本、精确投影和固定截止；完整资格和确认政策不从上报同意推导。独享 PostgreSQL 新增 4 项、既有同域 10 项通过，覆盖幂等、换会话、变版及过期等待后的回滚。前端 `dev@fc3b7d7` 合同和行为未变，无需改文档；见候选 `docs/miniapps/precision-speed/b4-preview-verification.md`。正式密钥与寿命、登记资格、HTTP 和前端确认接线仍待交付，不签整阶段。

### B4 匿名临时比较切片对账

`PS.SCORE.B4-COMPARE.Apply.Docs`：原 B4 工位（Orca `task_79ee2d4eaf59`）交付精确比较资格核验及同快照只读计算；不从目录、私有接收或公开资格推知比较许可。独享 PostgreSQL 3 项及比较核心 2 项通过，覆盖 19／20、同轮排除、撤回与到期、零业务写及故障不当空样本。前端 `dev@fc3b7d7` 的契约和行为未变，不改文档；见候选 `docs/miniapps/precision-speed/b4-comparison-verification.md`。正式登记来源、退役和 HTTP 装配仍未交付。已把平台隐私声明与独立上报用途的受控登记交原工位（`task_ff0df7086c10`）；不启用生产，也不签整阶段。

### B4 榜单与临时比较 HTTP 切片对账

`PS.SCORE.B4-READ-HTTP.Apply.Docs`：Hub `dev@f024ee4` 的成绩组合候选（Orca `task_241aecc77dc7`）新增默认闭锁的榜单 `GET` 与匿名比较 `POST`。回环 HTTP 2 项、OpenAPI 检查 2 项、Bruno 5 项通过，另通过全目标 Clippy 与 OpenAPI 导出校验。榜单按当前身份与可见性重验，比较只用公开样本与独立登记；覆盖 19／20 样本、故障不返回假成功及零业务写。复用已验私有／附件排除及快照证据，未重跑整个工作区。详见候选 `docs/miniapps/precision-speed/b4-read-http-verification.md`。

前端 `dev@fc3b7d7` 的 A2F `add-mini-program-experience/cloud-delivery.md` 已登记受控证据与 C1 待验，本次不改客户端行为。只签受控读切片；正式登记、密钥、配额及恢复仍待验，不勾 3.1，不签公开写入或 C1 联验。

### B4 本人公开行权 HTTP 切片对账

`PS.SCORE.B4-PUBLICATION-HTTP.Apply.Docs`：Hub `dev@f024ee4` 的成绩组合候选（Orca `task_b46504be3c4f`）接入本人状态、预览、明确确认和按公开 ID 撤回。按 ID 查询在模型内复核归属、发布版本与会话；预览不写入，停读／停新公开仍保留已装配应用的本人行权。回环验证版本冲突、自然结束、撤回退出样本和私有删除竞争；Bruno 15／15，工作区 346 项通过、7 项原有忽略，全目标 Clippy 和 OpenAPI 再生成及同步检查通过。证据见候选 `docs/miniapps/precision-speed/b4-publication-http-verification.md`。

前端 `dev@fc3b7d7` 的 A2F `add-mini-program-experience/cloud-delivery.md` 已登记本人行权证据及 C1 待验；未改客户端行为。仅签受控 Hub 切片，不勾 3.2。正式登记、密钥寿命、恢复栅栏与双端验证另签；`PS.SCORE.Review` 等 C1 完整候选及关键回归。

### R7-D 作者删除与案件保全对账

Hub `dev@f024ee4` 的 `ps-b5a-r7-author-removal` 候选（Orca `task_101aef5155ac`）交付下架后按当前修订删除、计数和案件证据保全；独享 PostgreSQL 上维护 4 项、文字 7 项 Rust 回归，以及既有 Bruno 维护 19 项、文字 26 项通过。新竞争及失败回滚场景由 Rust 请求测试覆盖，Bruno 新序列待共享窗口；标准启动、可信清扫和真实媒体不在本切片。`PS.COMMUNITY.R7-D.Apply.Docs` 已对账：前端 `dev@fc3b7d7` 在 `adapt-community-to-miniapp-hub/contract-fixtures.md` 的 R7-D 节补记候选行为和下游验证；HTTP 形状不变，下架态删除入口、当前修订及同键确认须由 `PS.COMMUNITY.C2` 接入。两仓严格 OpenSpec 校验通过；不视为双端联验通过，不勾选整个 R7 或任务 1.3。

`PS.COMMUNITY.R7-REPLAY.Decide.Docs`：独立工位 `task_0df1923f97ad` 对照 Hub `dev@f024ee4`、前端 `dev@fc3b7d7` 和两仓活动规格，见[重放裁定](r7-replay-decision.md)。B1 旧键在独立升版后会返回当前版 `200`；目标 R7 新回执绑定实际产出版，同版且本人可见才重放，跨版及旧无出处回执分别返回有类型的 `409`，当前 GET 不确认原动作。已对齐两仓活动规格、设计、任务及前端夹具，严格校验 Hub 17/17、前端 7/7；仅签合同裁定，运行和真实库存待验。不改已归档 B1、不扩大共享写窗、不触发大审或独立重派。

`PS.COMMUNITY.C2-TEXT-OWNER.Apply.Docs`（前端替身切片）：前端 `dev@fc3b7d7` 的 `ps-c2-text-owner`（Orca `task_7c3a7b0ab299`）交付 R7 文字／作者控制器、Hub 传输和两类归因冲突处理。已复算实现及测试指纹 `321e8df4f9050106602c3b9faad095aa96e454f69f188f2450a3ad60ad24da8a`，两份 B6 源保持逐字一致。报告记录新替身 23/23、含旧版隔离回归 73/73，定向类型、lint 和禁网静态构建通过。覆盖停写零新增、再次确认原键原负载、两种 `409` 不补发及旧云零调用。前端证据见候选 `docs/product/c2-text-owner-verification.md`；本片只消费 Hub 目标合同，不改变 Hub 接口、说明或 OpenAPI／Bruno。真实联验等固定含新归因与 R7-D 的 Hub；不签页面、正式 R7、完整 C2、C3/C4 或真机，不勾 6.1。

`PS.COMMUNITY.R7-TEXT-OWNER.Apply.Docs`（Hub 隔离切片）：Hub `dev@f024ee4` 的 `ps-r7-text-owner`（Orca `task_afdaa752f15c`）按路径叠 R7-D，交严格文字输入与两种重提、T1 消费、绑定产出版的发帖回执、文字和案件裁剪。已复算跟踪差异 `c16d0baf0458…1feea05dd4` 与新文件清单 `6e2402e9d57a…f96410ae717`；实际日志核定向 Rust 9＋4＋2，Bruno 最终文字 32/32 与维护 23/23。合成旧 `pending` 与旧目标回执闭锁，不猜真实库存；`cargo api-docs --check` 确认未同步。报告见候选 `docs/miniapps/precision-speed/r7-text-owner-verification.md`。前端按同一活动合同候选，进入独立 `C2-TEXT-OWNER.Verify`（`task_4b2d2cd8be72`），先锁定源码与实际本机 HTTP；另待标准装配、正式迁移、OpenAPI 严格分支、共享 Bruno runner 与正式维护。不勾正式任务，不发布。

`PS.COMMUNITY.C2-TEXT-OWNER.Verify.Docs`：独立 Orca `task_4b2d2cd8be72` 原样冻结上述 Hub R7＋R7-D 与前端 B6＋C2，在真实 Loco TCP、独享 PostgreSQL、合成身份和审核替身上完成 79 次 HTTP（前端 58 次，含社区写 16 次）。同版重放无新写、跨版与无出处均正确拒绝；停写只查证、异主及去权拒绝、回执写失败回滚、当前版下架后作者删除且原案仍按权保全，旧云五类调用均为零。已查候选指纹、最终脱敏日志及服务退出；前端活动 `contract-fixtures.md` 已登记同一证据，见[固定双仓回环记录](c2-text-owner-loopback-verification.md)。本轮只签受控文字与作者控制器／隔离服务；当轮不含正式装配，后续以 R7 标准装配记录为准。不勾 6.1 或 7.1，不触发全社区审查。

`PS.COMMUNITY.R7-RUNTIME.Apply.Docs`：Hub `dev@f024ee4` 的 `ps-r7-runtime`（Orca `task_e08dfa807a38`、`ctx_e1de14a4af9f`）标记为已验收的隔离候选，未合入或启用。独立复算跟踪差异 `c8cb63a34a12…51f89cf50`、新文件清单 `117b4f5f8f11…9ce339fdd` 和发布 JSON `3982f973f212…c55edbb1e`；核对标准 Hooks、应用 ID 作用域和迁移与路由差集。新增 29 次 Hub 回环业务请求、12 项标准 OpenAPI 操作、Bruno 55/55（含 23 项受控维护）、Rust 工作区 290 通过／0 失败／7 项原有忽略、全目标 Clippy 与 OpenAPI 检查通过。见 [R7 验证记录](r7-runtime-verification.md)和[候选启停说明](../../wiki/precision-speed.md#受控文字社区与举报)。前端 `dev@fc3b7d7` 已在 `adapt-community-to-miniapp-hub/contract-fixtures.md` 第 7 节和 `docs/product/precision-speed.md` 区分固定 79 次联验与本轮 Hub 补验、正式文字路由与受控维护；不改变文字／作者 wire，不重跑原双仓差异。两仓严格 OpenSpec 17/17、7/7。只签标准文字／作者装配与合成迁移，不勾完整 R7、C2 或 V0；真实库存、页面、可信维护和生产保持待验。R7 共享注册写窗已交还；副编排回执 `msg_c0986e7bf5d3` 确认接管 R4-CLEAN 独占候选窗口，先审窄数据库权限边界，再由一个工位实施固定入口与迁移注册。主线 B2 未占该窗。R4 本机闭锁候选后续已核并交还共享窗；正式 Linux／出站仍未签。跨候选合入前统一复核启动、迁移顺序、OpenAPI 和公共 Bruno 入口。

`PS.COMMUNITY.B2.Apply.Docs`：在 Hub `dev@f024ee4` 的冻结 R7 上，`ps-b2-topics`（Orca `task_3925671b6757`、`ctx_3376bf592842`）交付话题专属候选。已复核 41 个候选路径、独立 14 路径接线补丁及原始日志：Unicode 1/1、话题 Rust 5/5、Bruno 10/10、临时 OpenAPI 和 R7 待审迁移定向各 1/1；专库和服务退出，14 路径恢复冻结基底。见[B2 验证记录](b2-verification.md)；补丁及关键日志 17/17 已保全。只签可恢复的隔离候选，不签正式组合或 3.1／3.2。前端 `dev@fc3b7d7` 的活动 F7 已登记证据，目标只消费 `remainingTopicCount`，未改客户端代码或旧云；C2 F7 消费和正式页面待验。B3 可消费固定 R7＋B2 暂装作为隔离基底，不等正式组合。R4 窗已交回，正式组合见下项。

`PS.COMMUNITY.R7-B2-RUNTIME.Apply.Docs`：`ps-r7-b2-runtime`（`task_82e338a33d79`／`ctx_d08b7396c485`）已交还独占共享窗。主编排核固定 `dev@f024ee4`、候选 89/89、OpenAPI 指纹 `ce477724cc9d…cd76a0b64` 及原日志。Hub 标准装配定向通过：默认关闭、同应用显式启用 14 个操作、空库全迁 25 项及 R7→B2 合成升降、Bruno 10/32/23（23 仅受控维护）、43 次新增 CLI／Hooks 业务 HTTP。**工作区门未通过**：`--lib` 210 通过、1 失败、6 忽略，P2 `avatar.rs:286` 擦除对账并发实得 `408` 而非 `204`，剩余全量目标未执行。无本次等待或持久事实，不能断定候选引入或与既往同因；不升预算、不刷全套。见[固定证据](r7-b2-runtime-verification.md)。Hub 候选用法／状态和前端 F7 证据已对账，主树发布契约待实物合流。只交定向候选作独立 F7 输入，不签工作区、合入或启用；不勾 3.x／6.x／7.x。

`PS.COMMUNITY.C2-F7.Apply`：独立前端 `ps-c2-f7-topics`（`task_f1ccf8bc54b3`／`ctx_b90342113bf6`）已开工。只基于固定 B6／C2 文字候选消费 R7+B2 的话题契约，验证归因、投影、错误、停写和旧云零调用；本轮宿主替身，不接正式页面或真机。`msg_abc24da668e6` 将作者修订助手的必要联合类型调整及定向用例纳入同一工位；被拒文字须逐项改，话题问题须显式给替代列表，等价判断仍归 Hub，不改作者删除或会话。P2 同一擦除失败已交副编排原诊断边界（`msg_943343a2ca13`），先制定下一次自然失败的可归因证据，不重复旧点测、扩大预算或重跑整套。共享窗收回待排，不授 S2。

`PS.COMMUNITY.C2-F7.Apply.Docs`：主编排在原工位核对前端 `dev@fc3b7d7` 的 14 路冻结候选、完整保全和最终原日志：Node 37/37、零跳过、2,202 次断言；类型、定向 ESLint 和禁网构建均通过。新增用例的 99 次是注入请求，不是真实 HTTP。前端主树已登记 `docs/product/c2-f7-verification.md` 和活动变更夹具第 8 节。Hub 冻结 OpenAPI 中 `Page_PostSummary` 的内联项仍允许五个话题，`TopicSearch.exactTopicId` 允许 `null`；与实际概要最多两个、无命中即省略不符。只修生成描述、不改运行行为或前端校验。待固定双仓回环；主树用法和启用状态不变，不勾正式 2.2 或完整 C2。

`PS.COMMUNITY.C2-F7.Verify`：隔离工位 `ps-c2-f7-loopback`（`task_dc8eec69e38c`／`ctx_393197bbe513`）已就绪。先证 OpenAPI 两处差异的红绿，再用固定 Hub R7+B2 的 89 路与前端 F7 的 14 路跑新增真实回环差集。只限此工位的 OpenAPI 源、对应 schema 测试与生成物，不授标准注册、迁移或回调写窗；不重复旧 79 次文字联验，不重跑工作区。P2 工作区门保持失败，未签真实页面或发布。

`PS.COMMUNITY.C2-F7.Verify.Docs`：主编排核对固定 89＋14 路、报告及最终原日志：采用标准 Hooks、独享库和实际 B6/F7 模块，话题 8 组通过、49 次真实 TCP（前端 45），独立读回核计数和原动作归因，旧依赖哨兵为零。OpenAPI 两条回归从 0/2 到 2/2、相邻 1/1；四路补丁 `1dbb66cb0423…b73b3bf` 与新 JSON `58d1a8cd9378…102cc2b1` 已保全，隔离写窗归还，主树不发布候选 JSON。外应用 404 只证明其能力关闭；双启用应用的服务端游标隔离留给后续合流，只补缺项。前端夹具第 8 节已对账，不签正式页面、完整 F7（含附件）或 C2；P2 擦除 `408` 仍阻断合入。见[固定双仓证据](c2-f7-loopback-verification.md)。

`PS.COMMUNITY.B3.Apply.Docs`（4.1 域内候选）：Hub `dev@f024ee4` 的 `ps-b3-media-lifecycle`（`task_9df84d19dc3b`／`ctx_b1bc4c7adf6f`）基于可逆装配的固定 R7＋B2，交私有预留、净化封存、取消、版次与精确引用绑定／释放。核保全 36/36、独立候选 7/7 及原日志：B3 3/3、受影响 R7/F1 各 1/1、夹具和专库已退出。暂装注册已撤，没有 HTTP 或客户端行为变化。现有 `PrivateFiles::issue_in` 自带头像托管副作用，不能用于社区；正式批量预留、原键同槽未封存恢复以及准确的未绑定截止需由平台收窄端口，再接正式接口。见[4.1 验证记录](b3-media-lifecycle-verification.md)；前端 `dev@fc3b7d7` 的 F5 已登记此边界，不签实际客户端使用、OpenAPI 或 4.1 完整任务。4.2 多图审核、向前迁移与同事务 S1 已提交事实、4.3 逐次读图及正式启用分别待验。

`PS.COMMUNITY.B3.RESERVATION.Apply`：平台 F1 内部候选已核 6/6 和[实际证据](../../verification/b3-f1-community-storage-verification.md)。主线 `ps-b3-reservation-atomic`（`task_1837d266b90c`／`ctx_c7d9adac0779`）已用固定 4.1 原型、R7/B2 和 F1 输入开工，只接原子批量预留、原键查证与取消，定位通用 F1 表单在停写后的闭锁边界。仅隔离域候选，不占标准注册窗、不改平台、不签图片 HTTP、完整 4.1 或 F5/F8；零旧云、无真机或生产。

`PS.COMMUNITY.B3.RESERVATION.Apply.Docs`：主编排已核 [4.1 原子预留报告](b3-reservation-verification.md)、固定组合树 `a920eb463c8e…`、7 路补丁 `112234eb9b77…ce6ca26d86c183beec90d309` 和最终独享库原日志 8/8；工位已撤装，仅留报告。确认整批槽与回执同事务、原键仅查原槽、精确取消阻断旧通用表单的新领取及最终权威追加；已发出的对象写不宣称被追回。未证实历史槽盘点与跨旧实例全局停写，不开图片 HTTP；永久占键和替换标记的清扫须证明不会让旧动作重新首做。前端活动夹具第 9 节登记，现行使用方式不变；4.1、F5/F8 不勾选。

B3 停写协调（`msg_f8bbd09283c1`）：副线无已验同用途栅栏，也无并行实现。先按[活动变更的停写次序及验收门](../../../openspec/changes/add-precision-speed-community/dispatch-plan.md#b3--图片审核及读图一条-hub-提交)复用精确取消，真实部署方补旧写者退场及同权威盘点证据；保持待查项、活引用和旧动作键。未批准宿主或库存验证，不探查生产、不加通用开关、不派新的 F1 实现、不勾 4.1。前端 F5/F8 合同和使用方式不变，无需重复改文档。

`PS.COMMUNITY.B3.Publish.Propose.Docs`：独立只读工位 `task_6e35ec895678`／`ctx_c58f2d69d65b` 的[裁定和 11 项待执行验证](b3-publication-boundary-decision.md)已核；报告指纹 `a6a11c2b6447…35b409af`，私有保全 3/3。采待审期间只登记精确未绑定代次；独立收敛确认当版全部通过后，才同事务完成 F1 全批绑定、M1 确认、帖子公开、B2 计数和 S1 最小事实。保留 R7 对旧字面 `pending` 的禁令，新类型必须有可核的同版出处。发布事实的业务时间不冒充物理提交时间；S1 独立读已提交事实，出站 24 小时按不可变数据库业务发生时刻保守起算，原意向较早则从其截止；提交延迟不延长窗口，可信时钟和真实出站仍另验。前端 `dev@fc3b7d7` 的 F5 已覆盖异步 `202`、原版 `200` 与停写；本轮仅确认后端边界，不改变客户端请求或用法，不重复改前端。仍需固定 F1／M1 窄端口、有效窗口及停写阻断、组合基线和独占注册窗，不派 4.2 实现、不勾任务、不启用。

`PS.COMMUNITY.B3.PENDING-SCHEMA.Apply.Docs`（`msg_d77c07153858`）：独立签收[待审出处迁移候选](b3-pending-schema-verification.md)，固定 4.1 树 `485d2e93e97b…` → 候选 `36cb835cb0d1…`，归档 114/114、原日志独享 PostgreSQL 5/5、迁移与专测 Clippy/格式通过，四次自有实例均退出，临时注册已撤。旧帖子、话题、回执和举报逐值不变，漂移／脏库存及错误指针拒绝，实证晚段 DDL 回滚和延迟外键在提交处拒错版。保留历史字面 `pending` 禁令。前端 `dev@fc3b7d7` 无影响：未注册 HTTP、未形成可消费的 `202` 或待审投影，现有 F5/F8 和用法不变。Schema 不代签真实 B3 受理、跨域锁、发审、取图、收敛、全局停写或整个 4.2；P2 门保留。副线已派 M1 不可延长业务上界（`msg_b52a695c678e`，`task_86ade8bcb64f`／`ctx_bd5eac711c14`），只验证持久边界，不碰真实送审或正式注册，待独享库证据。

`PS.COMMUNITY.B3.ADMISSION.Apply.Docs`（`msg_dd75320f8d79`）：主编排复核 [B3 受理到私有待审](b3-admission-composition-verification.md)，交付清单 11/11、冻结树 `9c13d6b303dd…` → 15 路候选 `985e1eccb081…`、受理独享库 4/4 与旧 B2 定向 1/1；格式和 Clippy 通过，临时注册撤回，两轮专库退出。单图／九图、当版已审核话题（含显式空）、未绑定代次、M1 绝对截止和原动作回执同生，部分／确定提交失败不留半组，受理不公开。已提交后只模拟丢业务返回；真实断开验证的是原权威未见提交的一侧，不能代签已提交但驱动未确认或库钟同毫秒等号。Hub `dev@f024ee4`、前端 `dev@fc3b7d7` 的 F5/F8 已对账，无 HTTP／`202` 或使用变化；不勾整个 4.2。下批只消费固定组合，别重做受理；后台原会话的真实候选授权、领取、取图、收敛与发帖公开、保留／擦除、防复活及全局停写仍待验，生产继续关闭。

`PS.COMMUNITY.B4.ADMISSION.Apply`：已派 `ps-b4-attachment-admission`（`task_9f9e50b80beb`／`ctx_becf59a733a9`），只用现行两仓合同与合成登记验证附件准入和最小不可变快照。既有准入规则足以独立准备，不等九图审核、真实节点或榜单；不得接入社区提交、归属／回执事务、OpenAPI 或前端。正式归属与公开须基于 B3 合流后验证，不占共享写窗，不启用实际登记。

`PS.COMMUNITY.B4.ADMISSION.Apply.Docs`（`msg_aa36fc3aa34d`）：核实 [B4 独立准入](b4-attachment-admission-verification.md)三路实物、保全清单和离线 8/8、fmt、Clippy。只验合成登记、严格输入及六字段裁剪，不给现网发帖、历史或排行接线。归属、规范摘要、当版公开及首次确认回滚以 B3 合流后的事务为准；无真实活动登记，5.1 与完整 F7 不签。前端 F7 夹具及产品状态已对账，使用方式不变。

本轮已用 Orca 非强制移除六个已结且无现场依赖的工位：Hub `ps-r7-replay-decision`、`ps-cutover-d1-rehearsal-prep`、`ps-c2-text-owner-loopback`、`ps-r7-text-owner`、`ps-wechat-domain-research`，以及前端 `ps-c2-hub-only-contract`。[微信域名调研](wechat-domain-monitoring-research.md)原报告已入主树，原工位进程与自有回环监听已退出。分支保留，私有归档 `user-cleanup-wave.idkq7NXr` 含逐文件散列、可恢复差异和原始证据；在独立索引核对补丁可恢复，并复查 Orca、Git、磁盘和旧工位进程均无残留。上文报告中的旧工位路径用于历史取证，后续从归档或已验的后继冻结候选恢复。刚验收的 B3 域内候选与其 R7/B2 输入仍供后续接线，待组合的成绩候选、实际页面所需的前端候选、刚回报待验的 R4 均不清理。

### B6 会话适配与回环联验对账

前端 `dev@fc3b7d7` 的 B6a 候选（Orca `task_ca0ad679d5d4`，`ps-b6-hub-session` 工作树）新增 Hub-only 会话端口及 `add-hub-session-client` 活动变更，验收记录见前端 `docs/product/hub-session-verification.md`。16 项离线替身用例通过、无跳过，定向类型与 lint、严格 OpenSpec 通过；全仓 lint 有 88 项既有 Markdown 问题。`pnpm typecheck` 曾从缓存自动装配依赖并触发 `postinstall`，工作树生成物已清理，未改锁文件。现行构建未注册新端口，不能用其构建通过证明目标运行时可用。

Hub `dev@f024ee4` 的 B6b（Orca `task_0a902189fe8f`，`ps-b6b-session-loopback` 工作树）以字节一致的前端候选连接真实 Hub 回环 HTTP 和独享 PostgreSQL 17，仅微信取码及兑换使用替身。20 次实际 HTTP、309 次计数及 5 次白名单拒绝断言通过、无跳过；复验了双应用签发、本人查询、撤销及迟到回执，另有两项独立 Hub 写入栅栏回归通过。详见 B6b 候选的 `docs/miniapps/precision-speed/b6-session-loopback-verification.md`，前端验收页已补配对记录。Hub 会话规格、OpenAPI 与上线状态不变；实际页面注册、TCP 断连、业务消费者写入及真实微信宿主未验，不代做设备调试。

### 前端 MCP 启动复验对账

前端 `dev@fc3b7d7` 在两台全新 Orca Pi 工位 `ctx_2345bb4e5b29`、`ctx_69c717208a53` 并发复验：`wait-for-setup` 后各自 setup 成功，两边实际 Pi 会话均列出 `weapp-vite` 42 项、`vue-devtools` 2 项，四个 MCP 进程在同一次采样并存、`cwd` 各属本工位。根因与复验记录原为前端候选 `docs/product/orca-pi-mcp-diagnosis.md`，已按 Orca 任务 `task_3f632e59867f` 保全报告、基线和校验清单，旧诊断工位已移除；Hub 规格、接口和使用说明无影响。此阶段只验连接和工作目录；实际工具调用和 Web 实例隔离仍待验，不代做真机调试。

### C1 私有上报宿主替身切片对账

`PS.SCORE.C1-B3.Apply.Docs`：前端 `dev@fc3b7d7` 的 `ps-c1-private-results` 候选（Orca `task_168bfd6a889c`）按 A2F 消费既有 B6 会话，接告知、明确同意、异步私传和未知回执同主体查证；唯一受控装配由宿主测试注入，默认构建无新增成绩请求。定向 97 项通过（C1 10 项），类型、定向 lint、两仓严格规格和空配置微信静态构建通过。Hub `dev@f024ee4` 的配对候选未改，接口、Wiki 与启用状态不变。前端使用说明、证据与边界见候选 `docs/product/c1-private-results-verification.md` 和 A2F 的 `c1-private-results.md`。

仅签宿主替身切片，不勾 4.1；真实回环 PostgreSQL 接收、本人管理、逐条公开与榜单仍待交付。真实资格分发、短窗及口径、安全熵、正式告知留存另签。当前未迁旧云功能不属于此切片；不把空配置静态构建作为 C3 目标包或双端证据。

### C1 私有上报双仓回环对账

`PS.SCORE.C1-B3.Verify.Docs`：固定 Hub `dev@f024ee4` 成绩候选和前端 `dev@fc3b7d7` 的 C1 候选（Orca `task_e3f509436dbe`）。真实首页与 B6 经 TCP 回环连接正常迁移的 Hub 和独享 PostgreSQL。7 次测速中游客和拒绝零 B3 请求；两个合格 PUT 各落一行，丢回执只由原会话 GET 查证；撤回和换号不发旧轮 PUT，撤权抢先后迟到 PUT 返回 403 且零写。服务已退出。Hub 契约、OpenAPI 和 Wiki 无变化；见验收工位 `docs/miniapps/precision-speed/c1-b3-loopback-verification.md`，前端 C1 验证页已补配对记录。只签私有上报回环，不勾完整 4.1、C1 或 C4，不代替真实资格、熵、告知和生产验收。

### C1 本人管理与公开确认宿主替身对账

`PS.SCORE.C1-B4-OWNER.Apply.Docs`：前端 `dev@fc3b7d7` 候选（Orca `task_769f2d2c2738`）沿用同一 B6 会话，接本人私有分页、单项、独立删除、逐条预览与确认、按公开 ID 查询及版本撤回。未知结果只读查证，停新公开保留本人行权；未装配时无新增业务请求。定向 106 项通过，其中本人管理新增 9 项；类型、定向 lint 与空配置微信静态构建通过。前端使用与证据见候选 `docs/product/c1-owner-management-verification.md`，A2F 只补证据；Hub `dev@f024ee4` 的配对候选、HTTP 与用户说明无变化。

只签受控宿主替身切片，不勾 4.2。本人管理回环、排行／比较、本机历史的可靠关联、完整 C1 审查和生产门仍待验。

### C1 本人管理双仓回环对账

`PS.SCORE.C1-B4-OWNER.Verify.Docs`：固定 Hub `dev@f024ee4` 与前端 `dev@fc3b7d7` 的本人管理候选（Orca `task_ac514c2de5da`）经真实 TCP、Loco 和独享 PostgreSQL 贯通。验证本人分页 20＋1、预览零写、明确确认只发布一次、停接收／停新公开／停榜单后仍能本人读删撤回。丢失撤回回执仅由原会话按同一 ID 查证；换号阻断旧确认；撤回及服务器删除使公开样本退出，本机历史不变。Hub 契约和启用状态不变，见验收工位 `docs/miniapps/precision-speed/c1-owner-loopback-verification.md`；前端 A2F 已补配对证据，未改在途开发工位。只签本人管理回环，不勾完整 4.2、C1 或 C4，不替代榜单与比较客户端、本机历史关联、真机或生产验收。

### C1 榜单与临时比较宿主替身对账

`PS.SCORE.C1-B4-READ.Apply.Docs`：前端 `dev@fc3b7d7` 的成绩候选（Orca `task_13f1b69d5f56`）替换目标排行页旧 RPC，沿用同一 B6 会话，榜单与知情匿名比较独立加载；本人按公开 ID 查证版本后才可撤回。定向 142 项通过（新增 9 项），类型、定向 lint、空配置小程序静态构建及双仓严格规格通过。详见前端候选 `docs/product/c1-public-read-verification.md`；Hub `dev@f024ee4` 的接口、OpenAPI 与运行候选无变化。只签宿主替身切片；本片真实回环、本机历史关联和 C1 大阶段验收另办，不勾完整 4.2，不把未迁历史与社区视为目标发布包。

### C1 榜单与临时比较双仓回环对账

`PS.SCORE.C1-B4-READ.Verify.Docs`：固定 Hub `dev@f024ee4` 和前端 `dev@fc3b7d7` 候选（Orca `task_854245e198e0`），真实前端读控制器、B6、Loco 和独享 PostgreSQL 通过 11 次榜单与 5 次比较请求，另有 1 次旧游标隔离见证。验证同毫秒的首屏提交水位、已加载项撤回／到期剔除、换号与游标到期、故障与真实空榜分离，以及知情发起、匿名、19／20、等值、同轮排除和退役。九张业务表在读请求前后无变化，专属服务已退出。证据见验收工位 `docs/miniapps/precision-speed/c1-public-read-loopback-verification.md`；前端 A2F 已补配对证据，不改在途历史工位。只签读路径，不重跑既有切片或全量回归，不勾完整 4.2、C1、C4 或生产启用。

### C1 本机历史删除宿主替身对账

`PS.SCORE.C1-HISTORY.Apply.Docs`：前端 `dev@fc3b7d7` 候选（Orca `task_c3d51a3e160f`）移除历史详情旧排行 RPC，保留本机格式、最近 100 条及淘汰不撤榜。无确证关联只做本机删除；受控宿主提供同 Hub、同应用、原主体的确证关联时，按当前公开版本确认撤回后才删本机；落盘失败只重试原本机项。定向 167 项通过（本片新增 10 项），类型、定向 lint、空配置小程序静态构建及两仓严格规格通过。详见前端候选 `docs/product/c1-history-verification.md`；Hub `dev@f024ee4` 的接口及运行状态无变更。实际关联来源、双仓回环与真机未验，默认不猜关联、不启用联动；不勾完整 4.2。

### C1 本机历史联动与组合回归对账

`PS.SCORE.C1-HISTORY.Verify.Docs`：固定 Hub `dev@f024ee4` 和前端 `dev@fc3b7d7` 的成绩组合（Orca `task_2189297d3f47`），真实历史详情消费链、共享 B6、Loco 与独享 PostgreSQL 经 TCP 回环验证。无确证关联零网络；有合成确证关联时同版撤回先于本机落盘，公开样本退出、私有成绩保留；落盘失败只重试本机，真实 412 与换号不删、不重放，独立服务器删除不改本机历史。相邻回归 29／29，禁网空配置静态构建与类型通过。证据见验收工位 `docs/miniapps/precision-speed/c1-history-loopback-verification.md`；前端 A2F 同步证据，Hub 契约和运行不变。实际关联来源、真机、正式 4.2、C1、C4 和生产仍未签收。

## 第三批：按能力同步到 Orca 前端项目

1. **`PS.SCORE.C1` · 选站与成绩／排行。** 复用已完成的直连测速接线；B3 接收通过后，前端接告知、授权和合格结果的默认私下上报；B4 通过后接榜单、比较、逐条确认、撤回及本机删除联动。记录 Hub 与前端版本、合同及端到端证据，不把本机历史迁云。
2. **`PS.COMMUNITY.C2` · 社区、媒体与维护。** [社区派发计划](../../../openspec/changes/add-precision-speed-community/dispatch-plan.md#c2--hub-only-客户端)给出首批两个独立产出：前端 `C2-TEXT-OWNER.Apply` 复用 B6、按 R7 目标夹具接文字与作者控制器；Hub `R7-TEXT-OWNER.Apply` 负责目标文字合同、标准启动／T1 与 R7-D 组合，写共享注册及生成物前领取独占窗口。两工位的专属准备可并行，不等 R4、富内容或真实原型；固定双方候选后才执行 `C2-TEXT-OWNER.Verify`。举报维护与清扫等正式 R7/R4，话题、媒体和附件等社区 B2/B3/B4；页面交互按适用原型单独验收。C1 与 C2 的共享身份、构建和宿主由 B6 所有者串行交接。目标候选只接 Hub，关闭、缺配置或故障时停受影响路径，未知动作只在原 Hub 授权查证。受控签收不代替正式 C2、C3/C4、生产、真机或迁移。
3. **`PS.CUTOVER.C3` · 收口为 Hub-only 目标包。** C1、C2 和 A4 所有需保留的功能均有替代或明确退役后，删除目标构建中旧云业务运行时、环境选择、SDK、云函数和旧媒体调用入口；核 Hub 和常驻运维作业无代理或运行时依赖。临时迁移产物与旧包过渡运维不进入目标发布包，不提前下线旧服务。
4. **`PS.INTEGRATION.C4.Verify` · 双端受控终验。** C3 交出可构建目标包后固定双端版本，并在同一约定环境验构建与依赖、回环 HTTP、替身请求记录和故障路径：正常或 Hub 不可用时均零 CloudBase 业务调用；不双写、不跨后端重放未知动作。覆盖游客测速、会话换号、私下上报／确认公开／撤回、发帖／媒体／举报维护和停写恢复。关闭或缺少 Hub 配置时明确不可用，不无声回落旧云。主编排同时核对通用线，但不要求无关平台工作停下来等 C4；两条线的约定交付和 C4 均通过才结束自动推进。

**联调模式并行批次**：主线 Hub `dev@f024ee4` 的 B3 临用与取图（`task_3ff1b3c75075`／`ctx_56301a52d145`）复用已验领取，走隔离 Hub、独享库和受控传输／对象。目标包自有业务只直连 Hub，不留旧云兼容、兜底或双写。联调不改生产或旧包，不跑真机，不映射公网；正式退云仍需 C3/C4、库存和授权各自签收。

**C3 准备阶段已收尾**（`task_655e2543427a`／`ctx_0a1272cfaab3`）：固定前端 `dev@fc3b7d7` 复核 A4 依赖和 B6/C1/F7 证据，确认 20 项旧社区 RPC 仍处于活动调用或装配链，会话、排行、媒体与维护尚未完成目标包替换。没有可独立移除的首批，不为清理拆掉在用功能。删除次序、每项替代条件、包闭包和故障验收见前端 `docs/product/hub-only-cutover-preparation.md`；使用页已对账。定向基线 120/120；扩展测试的旧信封夹具、构建依赖与 Node 版本缺项在报告单列，未验完整目标包。两仓 OpenSpec 行为与任务状态不变；Hub OpenAPI、Bruno 和运行配置不变。不签 C3/C4、D1–D3 或生产，不移除线上资源。

**成绩实际页面接线已核**（`task_c55ec4c1988c`／`ctx_44605eaddda5`）：以[修后受控组合](score-review-recovery.md)为输入，固定前端树 `293021123ccc1e35313611c76958379d35da4eb8`；协调者以独立索引正反复原并与工位逐字比对。首页、排行和历史详情共用一个实际装配入口，旧成绩调用及类型依赖已断；49 项定向替身、类型及禁网微信静态构建通过。默认保留匿名测速和本机历史、零远端成绩及旧调用；受控注入共享 B6 后有 13 次合同形状请求，含一次私传、一次另行确认公开。证据与前端使用页见 `docs/product/c1-page-wiring-verification.md`。本次不重跑 Hub 回环，两仓合同、正式勾选、Hub OpenAPI 与 Bruno 不变。真实微信凭据传输、换号、资格及历史关联仍是启用门；不动旧社区，不签完整 C1/C3/C4 或生产。

**B6 微信宿主资料核验已收尾**（`task_b920f7747856`／`ctx_18e4c348577d`）：前端 `docs/product/b6-wechat-host-evidence.md` 记录官方证据和用户择时执行的实测判定表。文档支持指定平台和基础库按次拒跟重定向及关闭 HTTP 缓存；未找到禁底层重试的逐次参数，亦未找到覆盖受支持换号路径且先于旧凭据使用的身份变化保证。常见 App 前后台、`wx.checkSession` 和 Hub `/me` 均不代证换号。真实 `HubHost` 保持不注册；两仓合同、使用能力与生产状态未变。公开榜单的无身份只读范围可另验；不把匿名比较、本人标记和成绩写入混入同一放行。

**公开榜单独立验收已核**（`task_10a358da4426`／`ctx_8b27bdc80bea`）：前端后继树 `9bcd35e3eea437c4dc8f64f93df39aa242e7e79a` 已与工位逐字核对并反向复原。18 项定向测试、类型、定向 lint 和两仓严格规格通过。21 次合成榜单 GET 覆盖读、分页和故障；会话、账号、身份存储、旧云、比较和写入均为零。默认实际装配仍不开放榜单。见前端 `docs/product/c1-anonymous-board-verification.md`；Hub 合同、OpenAPI、Bruno 和两仓正式任务勾选不变。真实微信附加 Cookie、跳转、缓存及重试待用户择时取证；不签完整 C1/C3/C4。

## 大阶段审查

由主编排按[统一收尾规则](../../openspec-stage-closeout.md#阶段收尾的触发与去重)核对。`PS.SCORE.Review` 已派独立审查（Orca `task_499a39f52c4f`、`ctx_4d3a2e2e3c94`）：Hub `f024ee4` 组合 `f75fa0f49032…992e290a9d`、前端 `fc3b7d7` 组合 `4af0317fccde…294dfdccff`，复用四段回环和最终 29 项相邻回归。[独立报告](score-review.md)已交付，两项阻断暂缓受控签收：历史详情重建丢失本机恢复状态、本人管理无法从明确拒绝或新版读回恢复。原前端工位已交窄修（`task_74ca7ceeac49`，新组合 `1ee87abf6b75…a448f203d`）：三条定向红绿与 53 项近邻回归通过，Hub 未改。定向回环 `task_f4f45bab2104` 修前 0／3、修后 3／3，验证详情重建仅本机重试、真实 422 明确拒绝、未知撤回读回新版后须重新确认；见验收工位 `docs/miniapps/precision-speed/c1-recovery-loopback-verification.md`。原审查者的[窄复核](score-review-recovery.md)（`task_f3132985c5c5`）确认两项阻断均已关闭，无新增阻断。`PS.SCORE.Review.Docs` 已与前端 A2F 对账；只签上述固定双仓候选的受控成绩组合，不重审旧差异。不勾正式 4.1／4.2／4.3，不签真实资格与关联、留存恢复、真机、C3／C4 或生产启用。

| 审查里程碑 | 固定候选及触发条件 |
| --- | --- |
| `PS.CATALOG.Review` | D1–D3、D4 的平台接缝与 D5 正式合流，已有目录到告警的受控证据；重点核对发布、持久认领、路由和外送各自的所有者，平台不反向依赖测速。 |
| `PS.SCORE.Review` | B3/B4、平台授权事实接缝和 C1 的成绩行为已形成双端候选并通过关键回归；重点核对会话和同意、私有写、公开投影、样本以及本机历史的独立边界。 |
| `PS.COMMUNITY.Review` | 正式 R7、社区 B2/B3/B4 和 C2 双端候选齐备；重点核对内容、媒体、维护、案件证据及附件的职责，不以作者删除切片或受控媒体替代完整路径。 |
| `PS.CUTOVER.C3.Review` | Hub-only 目标包可构建，退云清单与去回退验证齐备；只审组合、共享入口、旧依赖移除和上轮审查未覆盖的差异。代码审查不替代 C4 双仓贯通联验。 |

## 第四批：迁移、真机、发布与关停

- **`PS.CUTOVER.D1.Verify` · 隔离迁移演练**可在 A4 之后先用合成库存准备；完整演练取已验收的目标数据合同。逐类裁决导入、保留、封存或不迁，验证主体证明、幂等导入、媒体与案件对账、在途和未知请求在原权威结清、数据库与私有对象一致恢复。真实库存与权限待用户授权，不把模拟数据当证据。[合成库存与判定表](cutover-rehearsal-prep.md)已交接（Orca `task_05a28cc65cce`）；本次仅复算合成预期、对账双仓影响，未导入或恢复，不签完整 D1。前端运行与使用不变，不改前端文档。
- **`PS.CUTOVER.D2.Verify` · 待用户实测**：真实 AppID 域名、节点许可、双端真机、自有服务器、Linux 私有媒体和受管调度按[验收记录](verification.md#待用户实测)逐项留档，由用户择时。不依赖这些证据的工作继续；只暂停有硬依赖或继续会造成重大不利的部分。
- **`PS.CUTOVER.D3.Release` · 单写切换与收尾**：C4、真实迁移与用户实测签收及发布授权齐备后，才由有权限的负责人停旧写、保留恢复点、对账并开启 Hub 写入。切后止损用停写、只读或已验的 Hub 恢复点，不恢复旧云写入。观察签收后才撤旧入口、旧凭据和运行任务，按授权封存或清理。详见[单写切换与关停](README.md#单写切换与关停)。

## 协调与资源收尾

主编排负责双仓能力清单、派发和端到端验收；副编排负责 R4、R8 和平台告警等通用契约，按 Run 地址交接证据及共享窗口。不设自定义并发上限；按实际依赖、Orca 资源及共享启动注册、迁移、OpenAPI、专库和前端共用入口的争用排程。需要公开信息搜索用 Codex worker。

每个可独立验收的阶段按[双仓文档收尾](../../openspec-stage-closeout.md)核对两仓合同、版本、使用说明和验收证据，注明「已同步」或「无影响」及依据。阶段签收不等于整个变更归档。

每次完成一个需求，按[资源巡检规则](../../openspec-stage-closeout.md#loop-怎么判断继续等待或结束)检查上一项及更早已完成需求。若验收记录中的候选工作树已由 Orca 移除，先用 `git stash list` 按 `Orca handoff`、工位名和 Task ID 定位本地保全记录；在核对基线后通过 Orca 新建隔离工位，以 `git stash apply` 恢复，不在主工作树恢复或消费后自动丢弃。保全不等于合入。自主推进不授权提交、推送、真实服务启用、生产切流或关停。
