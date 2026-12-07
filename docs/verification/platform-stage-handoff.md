# 通用能力阶段交接

本页对账 Hub `dev@64a3b97f21eaafc6e1a3ba560fc2098847bf050d` 的已合入功能、隔离候选和未通过的验收门。副编排 Run `run_55d3c6a5c81f` 停止新派发；主编排 `run_ca8131ae779b` 接管后续窗口。`worker_done` 只证明工作包已回执，不代表正式接线、合入或生产启用。证据定位以任务号、补丁、报告和原始结果为准，不依赖旧工作树或终端回放。

## 已合入基线

R0 的验证护栏、R1 平台统一装配和可选 Redis、R2 写入授权、R3 私有文件引用、R5 唯一微信回调，以及 A1 稳定凭证、T1 文本审核、K1 文本收件和 P1 本人资料已在基线。三渠道运维通知已接线（`11a5309`），默认关闭；控制面上的通知能力不等于实际送达或受管调度已验。M1 图片审核与独立取图（`a5821b4`）、P3 本人手机号（`cd0c1ec`）、P2 本人头像与可靠释放（`f024ee4`）已合入，对外仍受逐应用配置、目标环境和微信资格约束。已支持的用户路径见 [Wiki 状态](../wiki/status.md)；下面的隔离结果不提供新的生产操作步骤。通用能力的 A 段与 B 段已在 `dev@64a3b97` 收口，见下节。

## 已收口阶段：契约与配置边界 + 平台基座

路线图的 [A 契约与配置边界、B 平台基座](../miniapp-platform-roadmap.md#已收口阶段)已按各自验收门交付：A 段由 `2670302` 合入配置预检、AppID 严格校验、迁移与 HTTP 权限分离、应用—产品显式绑定、OpenAPI 两册和资料路径；B 段提供标准装配、会话、微信回调与客服收件、资料与隐私、内容审核与私有文件、可选 Redis 与三类告警。

组合单仓验收由 `plat-close-a1-verify` 工位完成，报告存于本机 `.git/plat-close-compose-verify.9cefd2a5/`（含 `SHA256SUMS` 与 `logs/`，不入库、不可直接链接）：`cargo fmt`、严格 Clippy、`api-docs --check` 通过；全工作区 308 passed / 1 failed / 8 ignored，唯一失败是并行互扰下的 408（串行 16/16 通过、基线 `1fd00c6` 可复现）；Bruno 七套件 154 请求全过；配置预检零副作用、迁移与 HTTP 分工、资料路径、应用—产品绑定、OpenAPI 两册五项专项均有实测。逐条勾选与剩余缺口见 [`align-hub-api-and-config` 任务表](../../openspec/changes/archive/2026-12-07-align-hub-api-and-config/tasks.md#候选验收记录)。

收口边界：A／B 的代码与验证不因下文未交付项重开；前端仓已由 `afef8d0` 对齐候选新路径（本轮 ff 合入，11 提交），双仓阶段仍待真实宿主与真机。外部硬门（R4 宿主、R8 SSH、K2／W1／W2／S1／S2 实现或前置）不受影响。

## 未交付阶段与恢复条件

| 阶段 | 固定证据与当前状态 | 恢复条件及验收门 |
| --- | --- | --- |
| R4 可信执行 | 授权账本、最终有界删除、最小数据库接口均有独立候选。[固定入口候选](r4-clean-fixed-runtime-verification.md) `task_35a6a4b594ea`，补丁 `32fd6e3a…52c9`，15 路径、隔离 PostgreSQL 1/1、CLI 3/3；`2670302` 已装配默认关闭的固定入口 `trusted-clean`，受管执行权限仍未获批。 | 先在获准非生产 Linux/systemd 独立验 CLEAN：两个不同非 root 执行身份、私有凭据、独立库角色、真实 TERM、截止等号和 COMMIT 确认故障。实际受管停用及核退出后再独立验 READ；出站按业务另行授权。不靠测试管理员权限或回环替身解门。 |
| K2 客服回复 | 原 K1 来信、同应用持久开送、票据取得后最终复验和至多一次回环 POST 已定向验证（`task_b39cc8393266` 12/12，`task_f28e96dae58f` 4/4，`task_1aa21b152c56` 4/4；互为切片，不累计计作整体验收）。正式 `task_446e8c1b4640` 阻塞。 | 获准 R4 的专属回复权限、停发／撤销栅栏和逐应用真实微信资格后，校验正式持久化、配置及脱敏审计。未知结果不自动补发。K1 收件不能代签回复资格。 |
| W1 反馈同步 | 窄列表适配；`task_459a5c09e28b` 独享 PostgreSQL 6/6 验证同应用租约、失败页不推进、重投去重和有界留存。正式 `task_a9f22889f7fe` 待办。 | 等 R4 同应用同步、读、清分权，正式验证分页进度、撤权和有界清理。旧任务链不代表 K2 的真实出站是 W1 技术前置；未改旧卡关系。 |
| W2 反馈附件 | `task_7504e088f4e9` 1/1，隔离 W1 原父记录、合成可信关联与回环附件经 R3 净化。错应用／关联或到期拒绝；不是正式素材能力。 | 先有正式 W1 父记录和真实可信附件关联，再验每次读取权限、输出前复验及停用。不依赖 M1 或私有持久卷。 |
| S1 一次性订阅 | 本人观察及替身回环（`task_3955cf25a441`、`task_ace0c887b97b`）、持久开送（`task_d9b5146ad427` 4/4）、精确配图公开合成事实（`task_35ba23a1b253` 1/1）和同事务撤回（`task_e184d20d03a2`）各自成立。正式 `task_048ce5134caf` 待办。 | 只消费真实已提交业务事实，验证真实意向／模板、同应用 R4 出站和最终预算栅栏。发生时间以发布末次业务门的数据库时刻计，向下取整至秒，24 小时与原意向取早、严格小于；不能证明回拨不复活则拒绝。未知不补发，不等于发布事务失败。 |
| S2 订阅回执 | [标准登记隔离候选](s2-standard-registration-verification.md) `task_1a05c2817603`：19 路补丁 `992e0cc6…4a060290`，解析 11/11、归约 1/1、标准迁移／HTTP 2/2、原保全 26/26。默认关闭；同应用三事件、K1/M1 邻接、同次受理快照、撤回与确定提交失败后重投已验。旧正式 `task_93b825b639f0` 待办。 | **真正 COMMIT 确认未知仍是硬门。** 必须同次证明服务端已持久提交、调用方未获确认、原入口空 `503`、等价重投不推进；`23514`、内层替身和 HTTP 客户端丢响应不能替代。正式接入真实 S1、迁移尾序、留存和微信资格均未签；不勾 2.1／2.2。 |
| R8 Linux 与私有媒体 | `task_3570a97844e5` 仅默认关闭和部署静态准备；`task_08c431a52b0c` 只读联调预检，两个现有 MCP 工具均可发现，但未取得独立可信的严格 SSH 主机校验证据，工位未发起远端命令，两台可达和资源均未验。 | 既有授权入口能证明拒绝未知或变化的主机密钥后，逐台恢复只读资格检查。另批准非 root 专卷、空卷与保留卷、受控网关与限体、回收和同一恢复点的 PostgreSQL／卷一致恢复。目标环境、私有媒体启用和真实拉图分别签。 |
| R11 合成夹具与工程清理 | `task_1215fc264aad`、`task_f6d75fd29d19` 保留原生等效／F1 受控 Rust 与 Bruno 证据；R11 对照中的 `complete` 预期 `202`、实际 `408` 另存，组合验收把同类 `408` 归因为并行互扰与共享库提交延迟（串行 16/16、基线 `1fd00c6` 可复现）。未以定向通过抵销同条件失败，未签 Linux 目标实跑或全量合流。 | 从固定原生／替换两套清单核等效与消费者，匹配的验证窗口补证，保留真实失败及各自耗时和持久结果。不把 P2 擦除 `408` 归为同一请求或同因；不为清理删 Loco 注入钩子。 |

## 跨线交接与合入门

- **D4 与 B3-AUTH：** 平台窄切片分别由 `task_b9ac40530329`、`task_a11008405093` 交主线。D4 平台只负责默认关闭通知路由、模板和派发，目录发现、写窗及 D5 联验由主线负责；B3-AUTH 只在最终会话／主体锁内提供同意事实，不授权 Community 业务。
- **B3 F1／M1：** [事务签发与精确未绑定截止](b3-f1-community-storage-verification.md) 6/6，[后台原会话窄机制](b3-f1-background-session-verification.md) 6/6，[通用领取闭锁及私有全组机制](b3-m1-claim-group-verification.md) 13/13（夹具改动后只复验 4 项），[1／9 图时窗裁定](b3-m1-window-feasibility.md) 与[持久绝对上界](b3-m1-absolute-bound-verification.md) 7/7 已交主线。最早绝对界且等号拒绝，未绑定截止和原会话必须按权威同事务精确复验；不可把 `cfg(test)` 构造、旧收件、任意行号或永久保留整行当真实来源或生产设计。[主线受理](../miniapps/precision-speed/b3-admission-composition-verification.md)、[送审与取图](../miniapps/precision-speed/b3-live-use-verification.md)及[公开事务](../miniapps/precision-speed/b3-publication-verification.md)各自只签所载隔离范围；正式迁移尾序、整组时序、旧写端退出后全局停写与生产仍需主线判断，不再派副线重复切片。
- **P2 合流：** 原 D5＋成绩与 R7+B2 各一次自然擦除 `408`，预期均 `204`。首轮主线采样因专库监听预检拒绝未运行；后续另有[实际工作区单次样本](p2-erase-workspace-sample.md)（386 通过、0 失败、8 忽略），该次 `204`、两边提交获确认。探针已撤、专库已回收；没有同次自然 `408`，不能判定旧失败根因或解除合入阻断。`AcquireOrBegin` 是复合阶段，不等于池排队。单次许可已用完，不追加重跑。
- **双仓与启用：** 本轮只整理 Hub 交接、状态文档与 OpenSpec 勾选，不改 Precision Speed 前端、`docs/api/openapi.json`、Bruno 集合或用户路径，不勾未验项。`64a3b97` 改动了客户端可观察的候选路径，前端 `dev@6865ea3` 仍拼旧路径，按[阶段收尾规则](../openspec-stage-closeout.md)另开工位跟随后再签双仓；不部署、不启服务。

## 证据与接管

既有证据以[通用派发与验收](../miniapp-platform-dispatch-plan.md)所列任务、报告和指纹定位；原日志、原回执和候选保全在本机私有 `~/.local/state/miniapp-hub/orca-closeout/run_55d3c6a5c81f.FpInwQuE/`。使用前核 `SHA256SUMS`（或对应原清单）、基线、前置补丁顺序及临时索引正反恢复；不在主树直接叠未验证组合。Linux 脱敏报告随 `msg_73c7221f744d` 交主线，不入库凭据或信任材料。

先前紧急清理已回报 `msg_0f846b7e4c7c`：15 个副 Run Pi 终端及相应 PID 已确认退出，另非强制移除 4 个旧工作树。阶段收尾再非强制移除 13 个已完成且无活体依赖的副 Run 工作树，未重复计算前轮终端或工作树。此次保全索引为私有根下 `final-stage-trees.NmtikXZL/`，每工位附原回执、完整二进制补丁、逐文件散列和模式、正反复演、必要本机日志和移除回执；原分支与旧证据均保留。完整现场补丁仅用于恢复该 worktree，不能替代原来签收的候选增量及其装配顺序。

Git 当前只列 Hub 主树与 `r11-f1-native-verify`。后者有不同于原已结束 Dispatch 的活跃终端，归属未经证实，本轮不关闭或移除。`s1-s2-acceptance-pg`、`f1-private-images-prep` 只有不可验证的历史终端记录，未找到对应本机工作树或活 Pi，不算本轮回收。主编排已独立复核 13 份现场归档、保留分支和移除状态；副编排终端已通过 Orca 精确关闭并复查不在终端列表，主编排和 Run 历史保留。

## 已规划但未完成

本节按[路线图「待交付与启用门」](../miniapp-platform-roadmap.md#待交付与启用门)的同一顺序，逐条记录已立项仍未完成的工作。每条给四栏：**状态**（只有 `未实施`、`隔离候选未合入`、`已合入待外部验收` 三种）、**证据**（提交、任务号、`.git/` 证据目录或仓库内文档）、**阻塞门**、**解锁条件**。没有可引用位置的写「无证据」，不把未验证写成已验证。

### 基线对齐与冲突处置

- 本页首段固定 `dev@64a3b97…`，包含 `2670302` 的 9 个组合候选与 `64a3b97` 的候选路径迁移。候选分支上的 `5421838`、`115004cc` 在 `dev` 中以 cherry-pick `131edcc`、`3de04f2` 落地，内容一致但提交号不同，引用时以 `dev` 中的提交为准。
- **冲突（1）已处置**：`openspec/changes/align-hub-api-and-config/tasks.md` 原写「以上候选尚未合入 `dev`」且 1.1、1.3、2.2、2.3 未勾选，与合入事实不符。本轮按组合验收报告逐条勾选、追加候选验收记录并完成 3.1；未验项写在各条记录里，不留待下次对账。
- **冲突（2）已核对**：未交付表原把 R4 记为「普通发布构建未装配可执行权限」，这是 `f024ee4` 时的事实。`2670302` 已装配默认关闭的固定入口 `trusted-clean`，组合验收复验它只打印固定文案、不加载运行依赖（报告 5.6 节）；入口存在不等于受管身份、私有凭据或执行权限已获批。
- 合入前的组合证据在 `.git/hub-compose-a.wpOeG9JK/report.md`，另见 `.git/product-binding.he68PnSK/`、`.git/profile-api-verify.FZatnrum/`、`.git/migration-deploy-verify.uWfrPutG/`、`.git/openapi-base.VYxp7AFt/`。该回执自述未重跑隔离 PostgreSQL／定向 Bruno／迁移 DDL 与运行角色实权／Docker／外部服务和全工作区测试，因此由组合单仓验收报告 `.git/plat-close-compose-verify.9cefd2a5/report.md`（`SHA256SUMS` 校验通过）补齐这些项。

### R4 可信执行

- **状态**：CLEAN `已合入待外部验收`；READ `未实施`。
- **证据**：`2670302` 合入迁移 `m20261130_120425_miniapp_trusted_job_clean`（`migration/src/lib.rs`）和默认关闭的固定入口 `trusted-clean`（`src/bin/main.rs`、`src/platform/trusted_jobs/mod.rs` 的 `fixed_trusted_clean`）。隔离候选与宿主草案见 [固定入口候选](r4-clean-fixed-runtime-verification.md)、[隔离宿主验收准备](r4-clean-host-acceptance-prep.md)、[数据库权威裁定](r4-clean-db-authority-decision.md)，任务 `task_35a6a4b594ea`、`task_58430ff446ce`，补丁 `32fd6e3a…52c9`。`openspec/changes/add-trusted-job-runtime/tasks.md` 1.1–3.2 全未勾。组合验收复验该入口只打印固定文案、不加载运行依赖（报告 5.6 节）。
- **阻塞门**：缺获准非生产 Linux/systemd 宿主；两个真实且不同的非 root 执行身份；私有凭据交付；真实 `TERM`；截止等号边界；提交确认丢失。READ（任务 2.1、2.2）未开始，无证据。
- **解锁条件**：先在批准宿主上独立验 CLEAN 的进程身份、凭据、独立库角色、真实 `TERM`、截止等号和 COMMIT 确认故障；实际受管停用并核进程退出后再独立验 READ；出站按业务另行授权。不靠测试管理员权限或回环替身解门。

### K2 客服回复

- **状态**：`未实施`。
- **证据**：原 K1 来信、同应用持久开送、票据取得后最终复验和至多一次回环 POST 的定向切片：`task_b39cc8393266` 12/12、`task_f28e96dae58f` 4/4、`task_1aa21b152c56` 4/4（互为切片，不累计计作整体验收）；正式 `task_446e8c1b4640` 阻塞。[客服主规格](../../openspec/specs/miniapp-customer-service/spec.md) 只到收件，明确「不提供客服回复」。
- **阻塞门**：R4 的专属回复权限与独立出站授权；逐应用真实微信资格；会话窗口与额度；未知结果不补发。
- **解锁条件**：获准 R4 回复权限和停发／撤销栅栏后，校验正式持久化、配置与脱敏审计。现有 K1 文本收件不等于回复资格，也不能代签。

### W1 反馈同步

- **状态**：`未实施`（`src/platform/feedback/` 只有 `.gitkeep`，`git ls-files src/platform/feedback/` 仅此一项）。
- **证据**：窄列表适配 `task_459a5c09e28b` 用独享 PostgreSQL 6/6 验证同应用租约、失败页不推进、重投去重和有界留存；正式 `task_a9f22889f7fe` 待办。设计见[客服与反馈变更](../../openspec/changes/archive/2026-12-07-add-miniapp-support/design.md)，其 `tasks.md` 1.1 未勾。
- **阻塞门**：等 R4 的同应用同步、读、清三向分权；真实稳定 token 与可信作业身份。
- **解锁条件**：R4 分权交付后正式验分页进度、撤权和有界清理，并验证反馈全程无公开 HTTP。

### W2 反馈附件

- **状态**：`未实施`。
- **证据**：`task_7504e088f4e9` 1/1，隔离 W1 原父记录、合成可信关联与回环附件经 R3 净化；错应用／关联或到期拒绝。`openspec/changes/add-miniapp-support/tasks.md` 2.1 未勾。
- **阻塞门**：正式 W1 父记录、真实可信附件关联、R3 净化端口。
- **解锁条件**：先有正式 W1 父记录和真实可信关联，再验每次读取权限、输出前复验及停用。不依赖 M1 或私有持久卷。

### S1 一次性订阅发送

- **状态**：`隔离候选未合入`（仓库内无订阅模块与订阅模型，`git ls-files` 无对应路径）。
- **证据**：本人观察及替身回环 `task_3955cf25a441`、`task_ace0c887b97b`；持久开送 `task_d9b5146ad427` 4/4；精确配图公开合成事实 `task_35ba23a1b253` 1/1；同事务撤回 `task_e184d20d03a2`；正式 `task_048ce5134caf` 待办。`openspec/changes/add-miniapp-subscriptions/tasks.md` 1.1–3.3 未勾。
- **阻塞门**：R4 的同应用出站授权；真实已提交业务事实；真实意向与单模板；最终预算栅栏。
- **解锁条件**：只消费真实已提交业务事实，联验真实意向／模板、同应用 R4 出站和最终预算栅栏。发生时间按发布末次业务门的数据库时刻计，向下取整至秒，24 小时与原意向取早、严格小于；不能证明回拨不复活则拒绝。未知不补发，也不等于发布事务失败。

### S2 订阅回执

- **状态**：`隔离候选未合入`（默认关闭；仓库内无 `subscription_receipts` 登记点）。
- **证据**：[标准登记隔离候选](s2-standard-registration-verification.md) `task_1a05c2817603`（19 路补丁 `992e0cc6…4a060290`，解析 11/11、归约 1/1、标准迁移／HTTP 2/2、原保全 26/26），[持久回执到 R5 ACK 的设计交接](s2-ack-contract-decision.md)；旧正式 `task_93b825b639f0` 待办。
- **阻塞门**：**真正 COMMIT 确认未知仍是硬门。** 另缺正式接入真实 S1、迁移尾序、留存和逐应用微信资格。
- **解锁条件**：同次证明服务端已持久提交、调用方未获确认、原入口空 `503`、等价重投不推进；`23514`、内层替身和 HTTP 客户端丢响应不能替代。不勾 2.1／2.2。

### R8 Linux 与私有媒体启用

- **状态**：`未实施`（只有默认关闭与静态准备）。
- **证据**：`task_3570a97844e5` 仅默认关闭和部署静态准备；`task_08c431a52b0c` 只读联调预检，两个 MCP 工具可发现但未发起远端命令；[共用派发与验收](../miniapp-platform-dispatch-plan.md)「联调 Linux 资格」段（`msg_4b4902c4fe6d`、`msg_73c7221f744d`）。
- **阻塞门**：两台仅内网宿主缺独立可信的严格 SSH 主机校验证据；可达性、架构、systemd、工具、资源和隔离权限均未核。
- **解锁条件**：既有授权入口能证明拒绝未知或变化的主机密钥后，逐台恢复只读资格检查。另批准非 root 专卷、空卷与保留卷、受控网关与限体、回收和同一恢复点的 PostgreSQL／卷一致恢复；目标环境、私有媒体启用和真实拉图分别签。

### R11 合成夹具与工程清理

- **状态**：`未实施` 收尾（夹具已部分完成，未签 Linux 目标实跑）。
- **证据**：`task_1215fc264aad`、`task_f6d75fd29d19` 保留原生等效／F1 受控 Rust 与 Bruno 证据；R11 对照中 `complete` 预期 `202`、实际 `408` 另存，原自然 `408` 见[共用派发与验收](../miniapp-platform-dispatch-plan.md)的 P2 段落。
- **阻塞门**：无 Linux 目标实跑与全量合流证据；并行下的 `408` 已归因为同机负载与共享库提交延迟，仍待空闲机器复跑。
- **解锁条件**：从固定原生／替换两套清单核等效与消费者，匹配的验证窗口补证，保留真实失败及各自耗时和持久结果；不把 P2 擦除 `408` 归为同一请求或同因，也不为清理删 Loco 注入钩子。

### `align-hub-api-and-config` 收口与本轮组合验证

- **状态**：1.1、1.2、1.3、2.1、2.2、2.3、3.1 全部 `已合入待外部验收`（代码合入 `2670302`、`64a3b97`；任务勾选与阶段收尾由本轮完成）。
- **证据**：组合单仓验收报告 `.git/plat-close-compose-verify.9cefd2a5/report.md`（`SHA256SUMS` 校验通过）：`cargo fmt`、严格 Clippy、`api-docs --check` 通过；全工作区 308 passed / 1 failed / 8 ignored，唯一失败为并行互扰的 408；Bruno 七套件 154/154；配置预检 9 例零副作用、迁移与 HTTP 分工（迁移角色 25 条迁移记录／37 表，HTTP 角色建表被拒，双探针 200，应用侧 DDL 0）、资料路径、应用—产品绑定隔离、OpenAPI 32+2 操作均有实测。逐条勾选与未验项见 `openspec/changes/align-hub-api-and-config/tasks.md` 的「候选验收记录」。
- **阻塞门**：Docker／Compose 端到端、真实微信、预发布／生产与 7 项 `#[ignore]` 用例受环境限制；前端仓 `dev@6865ea3` 仍拼旧候选路径 `/speed-test-candidates`，双仓阶段不签。
- **解锁条件**：前端按新路径接线并各自验证后签双仓；外部环境项按实际授权另验。变更本身尚未归档，等双仓对账与未验项明确后再同步主规格。

### 两个空 OpenSpec 目录的删除

- **决定**：删除 `openspec/changes/accept-wechat-candidate-redirect-marker/` 与 `openspec/changes/configure-precision-speed-dev-candidates/`，不重建占位目录。
- **原因**：两者只有空目录，没有 `proposal.md`、`design.md`、`tasks.md` 或规格增量，全仓无引用；保留会让变更列表出现没有规划内容的条目，且无法通过严格校验。
- **证据与影响**：Git 不跟踪空目录，删除不产生仓库差异，`git ls-files` 无对应条目，历史中也无同名提交，无残留引用。后续确需立项时按[阶段收尾](../openspec-stage-closeout.md)重新起草，不靠空目录占位。
- **无证据项**：删除的执行时间与执行人没有留下 `.git/` 目录或日志，不作签收依据。

## 未规划（需单独立项）

以下条目从[路线图「待后续立项」](../miniapp-platform-roadmap.md#待后续立项)出发补齐：判定为当前无消费者，但一旦出现实际场景就必须先立项、再动代码或运行时接线。没有消费者时不预置表、路由、配置键或客户端合同；出现场景后先核目标 AppID 的主体、类目、权限和额度，再单独立 OpenSpec 变更。

| 条目 | 触发场景 | 前置与可复用范围 | 当前状态与证据 |
| --- | --- | --- | --- |
| 跨域账户注销与法定保留 | 需要注销或全量导出跨越资料域以外（社区、订阅、成绩、财务）时 | 先确定哪些业务域须终止处理、逐域副本范围、重注册、证据与财务保全、备份恢复及期限；复用 P1 的同应用本人约束和擦除栅栏，不把资料域擦除当全域注销 | `未实施`。P1 只覆盖资料隐私域，[资料主规格](../../openspec/specs/miniapp-profile-privacy/spec.md)；全域范围无证据 |
| 小程序码与 URL Link | 线下物料、邀请、站外渠道或需要按 `scene` 定位落地页时 | 先核应用主体与发布版本；落地资源仍按 R2／R3 的同应用权限读取，不新增长期公开链接 | `未实施`。无代码、无路由、无 OpenAPI 条目：`git ls-files` 无对应实现，无证据；参考[小程序码](https://developers.weixin.qq.com/miniprogram/dev/server/API/qrcode-link/qr-code/api_getunlimitedqrcode.html)、[URL Link](https://developers.weixin.qq.com/miniprogram/dev/server/API/qrcode-link/url-link/api_generateurllink.html) |
| 支付与虚拟支付 | 开始收费或接入虚拟商品时 | 商品定性后分别选择普通小程序支付或虚拟支付，另立交易、履约、退款与对账验收；`src/platform/payments/` 现只有 `.gitkeep`，无支付意图、订单或回调 | `未实施`。`git ls-files src/platform/payments/` 仅占位文件，无证据；参考[普通支付](https://pay.wechatpay.cn/doc/v3/merchant/4012791911)、[虚拟支付](https://developers.weixin.qq.com/miniprogram/dev/server/API/VirtualPayment/) |
| 第三方平台代运营与代收款 | 外部商家授权代运营、代登录或代收款时 | 第三方授权、权限集、应用与商户分别隔离及撤销；代收款另立服务商能力，不并入现有单应用凭证与 R5 回调 | `未实施`。现有稳定凭证只供内部消费，无第三方授权模型，无证据；参考[开放平台授权](https://developers.weixin.qq.com/doc/oplatform/Third-party_Platforms/2.0/getting_started/how_to_read.html)、[支付服务商指引](https://pay.wechatpay.cn/doc/v3/partner/4012069859) |
| UnionID 关联 | 同一主体下多个小程序需要识别同一用户时 | 核对开放平台绑定，按 `UnionID` 的平台账号作用域设计关联、冲突和解除；不改变各应用的数据访问边界和会话作用域 | `未实施`。会话与资料均以单应用主体为界，无 `UnionID` 列或接口，无证据；参考[UnionID 机制](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/union-id.html) |
| 客服回复的多轮会话 | K2 落地后需要跨轮次上下文、转人工、超时复访或主动撤回时 | 先有 K2 的真实回复资格与持久会话；多轮状态需独立会话模型、留存与撤回语义，不复用 K1 收件去重账本当会话 | `未实施`。客服主规格只定义文本收件；多轮、转人工与网页转发均无实现，无证据 |
| 反馈的公开 HTTP 入口 | 任何要求客户端直接提交、查询或上传反馈的阶段 | **当前明确不做**：反馈全程走可信作业身份与微信侧接口，[客服与反馈设计](../../openspec/changes/archive/2026-12-07-add-miniapp-support/design.md)与规格均禁止公开 HTTP；若确需客户端入口，须先改规格并立新变更 | `未实施`（判定为不做）。`openspec/changes/add-miniapp-support/tasks.md` 1.1 要求「保持反馈全程无公开 HTTP」；[路线图](../miniapp-platform-roadmap.md#待交付与启用门)同向 |
| 订阅消息的模板与额度逐应用资格 | 任一应用第一次真实申请订阅模板、提额或需要按类目换取模板时 | 逐应用核类目、字段、模板版本、一次性／长期类型与额度，登记受理 ID、回执形态、重投与留存；不把一次性意向当长期订阅额度 | `未实施`。`openspec/changes/add-miniapp-subscriptions/specs/miniapp-subscriptions/spec.md` 3.2 只立验收条目，无逐应用资格证据 |
| Redis 的首个业务消费者 | 出现必须共享状态、限频或跨实例队列的业务时 | 先定一致性、失效与降级边界，再接线；当前 Redis 只是可选连接与就绪探针 | `未实施`。路线图「运维基础能力」行自述尚无业务消费者，无证据 |
