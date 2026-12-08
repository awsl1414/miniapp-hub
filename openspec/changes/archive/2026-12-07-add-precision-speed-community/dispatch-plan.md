# Precision Speed 社区实施派发计划

历史 B1 见[主规格](../../specs/precision-speed-community/spec.md)；R7 领域交接与标准接线缺项见[设计](design.md#r7-领域交接已验与未验)。以下既有报告保留原结论。

## 顺序、并行和共享锁

B1a/B1b 的受控结果、以下候选记录及历史编号保留，不重新派发。优先最窄标准 R7：文字、回复和作者 12 操作，静态产品绑定、新路由、Bearer/T1、版本回执及 R7-D。共享启动、认证/错误、迁移登记、OpenAPI 与 Bruno 由集成方串行；R7 专属域可独立，不等 R4、节点、成绩或前端。旧起点及候选标识只供复核，不把补丁中的测试装配并入标准。

## 所有代码批次的执行合同

各仓按受影响行为选择最短独立验证：Hub 定向单测、写/并发用项目护栏内隔离库，真实标准差集与受影响 OpenAPI/Bruno；前端实际装配使用本仓合成传输/宿主并构建。禁止真实外呼或未经另授的部署、数据、旧权威操作。真实权限与用户手测另记；无 C4 或新双仓联调。

以下 B1a/B1b 与 B2/B3 原派发及候选归档按历史保留；其中 S、错峰或旧组合等描述不是当前工位授权或任务门。现行边界以本节及 Tasks 为准。

## B1a — 文字与作者、一条 Hub 提交

- 允许 `src/miniapps/precision_speed/community/{mod.rs,posts/**,workflow.rs,policy.rs,receipts.rs}`（定义核验、事务及文本审核接缝；可在 `moderation/text.rs` 及该模块 `mod.rs` 建首个审核端口）；`src/controllers/miniapps/precision_speed_community{.rs,/**}`,`src/dtos/precision_speed_community{.rs,/**}`,`src/models/{precision_speed_community_text_*.rs,_entities/precision_speed_community_text_*.rs}`,`migration/src/*_precision_speed_community_text*.rs`；`src/platform/auth/mod.rs`,`src/controllers/platform/miniapp_sessions.rs` 只移动/复用 Bearer 解析、取内部应用/会话作用域（不改会话 HTTP），`src/middleware/api_errors.rs` 只增加显式社区审核安全结构；`tests/precision_speed_community_text.rs`,`tests/fixtures/precision_speed/community/text/**`,`examples/bruno_precision_speed_community.rs`,`tests/bruno/miniapps/precision-speed/community/text/**`；S 去掉 `src/tasks/mod.rs`,`src/integrations/mod.rs`,`config/scheduler.yaml`。不改平台应用表、用户 schema、登录配置语义或上游 CloudBase。
- 只提供公开/作者文字生命周期和社区上下文；合成码换会话、审核 pass/拒绝/超时，串起同草稿恢复、纯文本重提、并发/回滚、父帖可见、游标、昵称和跨应用。保持帖子/计数归 posts，审核为可替换窄口；分层权限只实现一份。`context` 未有昵称、无角色；未接入的富字段明确报不支持，不能吞掉后发布。执行 `text` 套件/Bruno，并跑 `cargo test --locked miniapp_sessions` 及平台会话 Bruno 基线（按 `tests/bruno/README.md` 单独入口），核对旧登录及查询/撤销响应无变化。交付应用默认关闭和仅合成测试入口可开启的证据；此批可立即派独立部分。

## B1b — 举报与维护、一条 Hub 提交

- 允许 `src/miniapps/precision_speed/community/{mod.rs,moderation/**,workflow.rs,posts/removal.rs}`；`src/controllers/miniapps/precision_speed_community{.rs,/moderation.rs}`,`src/dtos/precision_speed_community{.rs,/moderation.rs}`,`src/models/{precision_speed_community_moderation_*.rs,_entities/precision_speed_community_moderation_*.rs}`,`migration/src/*_precision_speed_community_moderation*.rs`；`tests/precision_speed_community_moderation.rs`,`tests/fixtures/precision_speed/community/moderation/**`,`examples/bruno_precision_speed_community.rs`,`tests/bruno/miniapps/precision-speed/community/moderation/**`；S 去掉 `src/tasks/mod.rs`,`src/integrations/mod.rs`,`config/scheduler.yaml`。不碰平台身份/会话、文字审核合同、话题/图片、公共角色管理。
- 四个操作加 `context.canModerate` 重验；举报只针对公开异主；场景覆盖同键 `submitted`、新键 `duplicate`、非维护者/去权、目标版本冲突、竞争后的唯一结论/审计/计数、独立回复案件证据、自删联动和注入失败回滚。维护角色读取与事务写同步，复用 B1a 父帖/所有权规则。验证 `moderation` 套件和 Bruno，用合成身份演练跨应用拒绝、下架后公开/本人视图及案件最小投影。

## B2 — 话题、一条 Hub 提交

- 允许 `src/miniapps/precision_speed/community/{mod.rs,topics/**,workflow.rs,posts/{submission.rs,projection.rs,removal.rs}}`；`src/controllers/miniapps/precision_speed_community{.rs,/topics.rs}`,`src/dtos/precision_speed_community{.rs,/topics.rs}`,`src/models/{precision_speed_community_topic_*.rs,_entities/precision_speed_community_topic_*.rs}`,`migration/src/*_precision_speed_community_topic*.rs`；`tests/precision_speed_community_topics.rs`,`tests/fixtures/precision_speed/community/topics/**`,`examples/bruno_precision_speed_community.rs`,`tests/bruno/miniapps/precision-speed/community/topics/**`；S 去掉 `src/tasks/mod.rs`,`src/integrations/mod.rs`,`config/scheduler.yaml`。不改会话、审核 provider、媒体、维护角色、客户端或 H 数据。
- 搜索/聚合与 `topics` 业务字段；用上游固定 Unicode 夹具核对规范规则及首次公开命名，等价名并发、草稿顺序、搜索预算、零帖直达、当前父帖复核、发布和移除计数、事务注入失败。同一 workflow 同步调用，禁止靠 hook 事后增减。验证 `topics` 套件与 Bruno，补未注册分类和旧帖空字段夹具；扩分类仅需修改帖子准入/DTO 与客户端映射，话题不依赖分类编码。

- `PS.COMMUNITY.B2` 实施裁定（`task_3925671b6757`）：仅话题名称固定采用 Unicode 18.0.0。Hub 已锁 NFC 18.0，但通用分段仍是 17.0（`q` 加 `U+1ADE` 的字素数不同）。允许复用冻结前端 `dev@fc3b7d7` 的同源最小 UCD 派生表与完整许可，记录可复现来源、校验和及一致性用例；不改普通文字分段，不引入旧后端、SDK、DTO 或新依赖。话题按应用、帖子、修订保留有界私有快照；当前版审核问题只输出安全字段和原提交的零基项索引。`policy`、`moderation/text`、`posts/persistence` 及必要 DTO 仅接话题问题和同版快照，复用同应用 T1，私有快照不代替公开关联。Hub 与目标客户端只认 `remainingTopicCount`，不把旧 `moreTopics` 作为别名。共享注册和公共生成物仅交单独、可撤销的接线补丁，等独占窗口后组合；默认关闭不变。

## B3 — 图片、审核及读图、一条 Hub 提交

- 白名单限社区 media、业务审核结果/证据和发布事务、媒体 HTTP/DTO、社区媒体模型/迁移及对应 Rust/Bruno；共用注册另申请。复用平台 F1/M1 和唯一 `GET/POST /webhooks/wechat/apps/{app}`，禁止添加社区 callback 控制器、微信协议适配或第二套存储。
- 交付媒体预留/完成/授权和字节读取，验证精确代次、错版、撤销、私有候选、证据及事务；消费 M1 规范结果，只在社区发布事务提升。用合成图验证安全响应头与短期失效，回归文字/维护和会话，不启用真实调度。

- 4.1 [原子预留与原键查证证据](../../../docs/miniapps/precision-speed/b3-reservation-verification.md)：已知槽位的精确取消经实际通用 F1 路径证明可阻断新领取和最终权威追加。跨旧实例停写、槽位完整盘点与旧键清理后不得重新首做仍未签；不能仅撤社区路由，正式图片 HTTP 保持未注册。该证据只供后续组合，不代签 F5/F8。
- 全局停写先采用**证实旧写者退出、完整对账、精确取消**，不先加通用平台开关。具备权限的部署方须提供实际签发、完成、上传路径及副本／版本、后台重启来源、同一权威库和私有对象根的脱敏证据。先冻结新签发和完成，排空或隔离仍有写能力的旧实例与作业；再由 B3 对账域槽、回执、同用途的平台精确槽与代次／引用，包含仍在途、提交未知及未归因项。只取消已归因且可撤的未绑定槽，保留活引用、案件、原键和回收依据。停写从证实无新增、无漏项、无旧写者时起算，不回推到摘路由时刻；不能确认归属或盘点完整则保持关闭。
- 停写验收需在另行批准的固定隔离部署里覆盖至少两个实际实例路径、未过期旧表单、已初验未领取及已开始的暂存／封存，独立权威读回确认无新领取和最终追加，并复验头像和活引用不受影响。若要求立即单用途停写或盘点无法举证，再评估仅覆盖精确应用和用途的持久栅栏，必须用于签发、初验、领取与最终暂存／封存；旧二进制仍须先断绝写能力。M1 成组不代签此门，前端合同与操作不变。
- 4.2 [只读裁定和验证矩阵](../../../docs/miniapps/precision-speed/b3-publication-boundary-decision.md)：接受配图版后只持精确未绑定代次，M1 持久收件不调用公开。合法新待审状态必须有同版出处，保留 R7 对旧字面 `pending` 的禁令；全部通过后在最终锁内复核全批资格与截止，同事务登记稳定文件引用、确认 M1、公开当版、链接 B2 并记 S1 最小事实。待冻结 M1 领取／取图／批量确认的窄端口、绝对时间预算、旧表单及停写隔离，不靠放宽平台谓词或续期解决。11 项只是待执行验收，不等于 4.2 开工或通过。
- M1 已交[平台机制候选](../../../docs/verification/b3-m1-claim-group-verification.md)：真实泛用领取闭锁、私有全批 `NOWAIT`、原序分类及原事务精确标记。B3 不能直接调用私有标记，也不能用现有行数或 M1 尝试期限代替受信域冻结组及不可延长业务绝对期限。下一道门先证后台原会话和九图保守余量，区分最早 F1／域实际截止、会话期限、送审／取图及收件；不续原上传窗、不改旧收件期限、不启用调度。前端配图使用及合同尚无变化。
- [单图／九图时序及原会话核证](../../../docs/verification/b3-m1-window-feasibility.md)已验收为设计证据。裁定保留现有最早绝对窗，单图和九图均只在证据及时齐备时尽力处理：任一权威期限等号／过期即拒，时间尚正也不等于可送。实际出站前须证在剩余窗内能完成可控内部步骤或有界退出，等待后重验；未证预算不送，不许取样例、旧常量或微信期限当阈值。确知不可用走当版私有处置，原权威结果未知保持待查；不降为纯文、不补发。不承诺最低成功窗、微信回调或追回已发生的外部 I/O。域当版上限保留，M1 按当次场景持久独立的不可延长业务上界，不能用仅存域的备选替代或回填无出处旧行。
- 下一实施门只验证后台原会话的内部接缝：B3 受信受理事务才可冻结原会话、当版和有序精确槽／代次，后台定位只找锁键，先按应用／主体和原会话取锁，再按域、M1、F1 的既定顺序同事务重验。F1 窄口只复用精确未绑定资格和实际截止，不签发、绑定、读字节或制造 `Authenticated`；不向任意调用者开放裸会话行号。先在隔离组合实证来源与锁序，再决定真实 stage／claim、迁移／注册和出站取图的各自写窗。无公开合同、前端操作或启用变化。
- 副编排已派 `b3-f1-background-session`（`task_33ffd1e421e6`／`ctx_820a8ca91984`，`msg_11cb46e2194d`），只核 auth／F1 后台原会话和同事务精确截止；真实 B3 受理出处、迁移、M1、公开接线和停写均不在此件。[受控报告](../../../docs/verification/b3-f1-background-session-verification.md)已核独享库 6/6：替代会话、撤销及等待跨原会话／精确代次截止均闭锁。该机制密封于平台、生产无构造或消费者；后续真实 B3 出处仍由域受理事务持有，不把领域规则搬入 auth／F1，不开裸引用端口。前端合同、用法及状态不变。
- 主线已派隔离 `ps-b3-pending-schema`（`task_943851fa865a`／`ctx_1e58505eaf78`）。只在已验证 4.1 组合上新增 B3 向前迁移和专测：保留 R7 禁旧字面 `pending`，新 `media_pending_v1` 只能指向同应用、同作者及当前帖版的候选；验证旧合成库存不变、脏库存整笔拒绝和错范围约束。合成出处不是真实受理，临时迁移注册须撤回；不接 HTTP、后台取图、实际送审或公开。不改前端，4.2 不勾。
- [待审出处迁移候选](../../../docs/miniapps/precision-speed/b3-pending-schema-verification.md)已核冻结树 `36cb835cb0d1…`、归档 114/114 与独享库 5/5。旧文字和举报库存逐值不变，旧禁令缺失／漂移或脏库存整笔拒绝；错应用／作者／帖／版、孤儿及缺位在约束处拒绝。仅向前，临时注册已撤。数据库证明本地形状，不证明 M1 真实登记、活会话或授权。强引用影响域槽归因字段及历史保留，正式组合须核撤销／擦除、同版释放、终态和清理，不得通过改写冻结候选或删历史绕过。
- [M1 绝对上界数据候选](../../../docs/verification/b3-m1-absolute-bound-verification.md)已验 7/7；正式迁移未注册、出生来源仅为测试。下一批合并为一个受理组合：在隔离 Hub 上用真实合成身份、原事务 F1 精确未绑定证据及已审核文字／话题，验证同一提交冻结当前版、有序 1／9 图、真实平台登记及不可延长上界、R7 原键回执。提交前无独立可见待审，部分失败或提交失败无半组；确认未知只查原权威，同键不再登记。跨边界不能伪造来源、调用私有测试构造或从裸行号授权；域持受理与版本，平台持登记、时钟、安全会话与对象证据。进入组合时核冻结史、槽／尝试的防重开与擦除／有界保留相容，不以无期限留整行代替履约。隔离受理不能开放 `202` 路由；领取、传输／取图、收敛、公开及跨实例停写分别保留。S2 完成并交还错峰验收窗后，主线已派唯一 `ps-b3-admission-composition`（`task_1e5ab43ede55`／`ctx_4080143f804a`）。复用冻结的待审 schema、F1 及平台 M1 机制，从真实合成认证贯通同事务受理；后台 F1 只读参考，不在本批另做后台接线。只占隔离组合窗，不新增分散准备工位，也不重跑 P2。前端契约与用法不变。
- 受理组合 `9c13d6b303dd…` 已可逐件复原，但冻结 B2 只持原选择，旧缺行表示空，不能证明该版确已审核。`msg_5fb62a211e2c` 只给原工位扩 B2 的专属写读与向前迁移：复用同版快照行，保留原输入，另以可辨识的版本化表示冻结 T1 通过的有序规范结果；持久 `[]` 是确切空集，缺行／旧空列／损坏一律不授权，不回算今日目录、不再造快照表、不提前公开链接。保留旧原件、拒审位置及重提；定向实证后继续原受理，不开新工位、不改变前端或公开合同。此前未启库、未验受理，强引用与历史保留仍须独立组合验收。
- [原工位受理组合](../../../docs/miniapps/precision-speed/b3-admission-composition-verification.md)现已通过独享 PostgreSQL 4/4 和旧 B2 定向 1/1。冻结 B2 规范快照与精确当版、M1 staged／上界及原键回执同事务；无公开、提前绑定或发送。只签隔离受理，真正已提交但驱动确认丢失、同毫秒等号、后台真来源与锁、领取、取图、公开、保留／擦除和停写均不代签。临时注册已撤，前端用法不变，4.2 保持未签。
- `ps-b3-background-claim`（`task_9ac7e5a17147`／`ctx_5020e1eabcc8`）已获得退出 P2 后的唯一隔离验证窗。从固定受理候选 `985e1eccb081…` 验持久当版全组经后台原会话、精确 F1 与 M1 的锁序复核后，只同事务领取一个精确 staged 尝试。未确认不发许可或重领；本轮只做数据库持久领取，不接真实运输、取图、收敛、公共入口或调度。合成阈值不签真实预算，保留生命周期与停写门；不改前端。[后台精确领取](../../../docs/miniapps/precision-speed/b3-background-claim-verification.md)已核隔离专库 5/5（3 新增、2 邻接），原会话／当版完整组及精确尝试锁后才写一次持久意图，失败不交许可；未产出票据、身份或出站。COMMIT 等锁时断连不代签已提交后丢确认。候选未注册，生产预算、送审、取图、公开及有限保留／擦除未验。
- 联调模式已派 `ps-b3-live-use`（`task_3ff1b3c75075`／`ctx_56301a52d145`）：从固定领取树 `fc336cfe52e9…` 只验提交确认后单次内部许可、交给本机受控传输前的最终授权，以及既有 M1 私有取图前后同版／原会话／精确代次复验。不新增社区 HTTP，不真实出站、公开或生产启用。锁内授权和物理 I/O 分开记录；没有可信证据则保持关闭。前端退云准备独立，不修改此批合同。`msg_2c91d1f3a260` 裁定：确定领取事务回滚时零意图与许可，仍是 `staged`，不在同次自动重试；只有另有权威证据证未领、原资格仍有效时才可能另行批准纯数据库领取，本批不实现恢复。确认未知／取消时不交许可、不重调、不从一次空读推断回滚；已提交的 `sending` 耐久拒重领，重启不重建同次内存许可。不承诺以回滚事务给重启后的调度留下标记；未决识别未验前不接运行态调用者，不加墓碑或改变事务。
- [B3 临用与取图报告](../../../docs/miniapps/precision-speed/b3-live-use-verification.md)已复核归档 37/37、正反组装和实跑 8/8（6 新增、2 邻接）。1 图与 9 图候选各取一原尝试，各一次实际回环 POST 和净化图 GET；无许可时零 POST，读后原会话已到界返回空 `404`。不代签整批九图送审、物理 I/O、确已提交但驱动丢确认、正式出站/停写或 4.2。临时注册已撤。没有前端公开合同、操作或启用变化。
- 原工位继续独立收敛（`task_67543a68e5ed`／`ctx_cb89f1fe0af1`），固定未装配临用树 `fd0cb115302c…`。只验已持久 M1 判定与公开分离、精确全批原版原子发布、同次 B2 计数及 S1 最小事实；不扩成客户端 HTTP、4.3 读图或定时运行。在所有可争用锁后按数据库时钟做最后整批授权；失败无半套。生产停写、保留／擦除、通知启用仍独立。
- [独立原子公开报告](../../../docs/miniapps/precision-speed/b3-publication-verification.md)已复核发布包 15/15、正反复放树 `7e3fa63c22d0…` 与隔离专测／邻接 3/3。末图回执提交仍不公开；独立收敛一次提交同版、稳定引用、M1 标记、B2 计数和一条 S1 最小事实。真实 B2 等锁跨期及延迟约束提交失败均无半套。实际断连发生在 COMMIT 等锁，未证已提交却丢驱动确认。只签隔离发布，不签 4.2 整体或通知消费。
- 4.3 [隔离读图](../../../docs/miniapps/precision-speed/b3-image-read-verification.md)（`task_52ae541b7bb0`／`ctx_5c981f474489`）已核后继树 `551ff8b2ba15…`、归档 14/14、35 次真实图片 HTTP 行为断言、Bruno 3/3；以结构化结果的 `run3` 为成功轮，不计 `run-final` 的汇总文本断言失败。仅 `public` 与已绑定 `mine`，`report` 缺正式维护权限和同帖案件精确保留/释放权威，保持封闭。可信闲时清扫、正式 HTTPS/OpenAPI 注册、前端 F5、完整 4.3 及生产均未签。
- 与订阅 S1 的接缝：[合成消费者已验记录](../../../docs/miniapp-platform-dispatch-plan.md#工作包与阶段判定)不替代本批生产者。B3 在确切配图帖版本经异步审核、实际切换为公开的同一事务写最小事实，包含应用、已核作者、帖子、版本及稳定事件依据，不包含原文或图片，不从回调、单图通过或客户端读回合成。S1 只读已提交事实；消费失败、停用或积压不倒转公开。正式意向签发、实际联验及 R4 出站按 `add-miniapp-subscriptions` 另签。本批移交事实的权限、事务和恢复证据，不启用通知。

## B4 — 测速附件、一条 Hub 提交

现行独立端口只引用同应用已登录本人确认的私存成绩 UUID v4、字符串 revision 和权威摘要；附件登记、原确认与五字段快照归社区。旧 B4 候选报告 `../../../docs/miniapps/precision-speed/b4-attachment-admission-verification.md` 的 8/8 仅是旧合成报告独立准入前置，不证明所有权、真实注册或新版消费；不复用旧 wire/网络字段。

## C2 — Hub-only 客户端

按冻结的文字/作者 fixture 即可独立接线，不等真实 Hub 或 B6+R7+R7-D 固定联调；共同会话契约保持，前端只替换本仓宿主/传输。B2、B3、B4 和维护按窄能力接线；正式维护、清扫、媒体及案件图信任前置不可跳过。C3 最后检查完整退云闭包；不可发布只迁一部分的包。已发生的 C2 回环报告不重跑、不作为当前门。

## 单仓验收与签收

按 [Tasks](tasks.md) 的 H-COM 和前端 F-COM 对账同一行为，各仓独立验证。协调者核受影响规格、用法、状态和证据。全部实施收口后，各仓一次独立全差异审查，修复只复核问题差异；交用户手测。旧 V0/C4 未来执行要求不再适用。

## V1/V2 — 独立签收、零提交

这些是验收输入，不是生产写入步骤；持有人未获单独授权时只提交缺项报告，不连接云、修改配置或请求实际账户数据。

| 阻塞（M0 已核实） | 阻塞范围 / 后续需交的脱敏证据 | 本地可先完成 |
| --- | --- | --- |
| `src/platform/auth/mod.rs` 的已启用应用口与 `src/controllers/platform/miniapp_sessions.rs` 私有 Bearer 解析；平台当前未提供社区昵称、维护权限或媒体专用会话引用 | B1a/B3 要协调共享文件与 H1/H2/H3 重叠，不扩大现有会话公开合同；座席/租约以协调者最新状态为准，本计划未占用任何锁。若生成器超出 `S`，按路径申请独占。 | R7 专属模型、替身及夹具；C2 文字／作者先行 |
| `cloud-delivery.md` 历史仅记录可列出环境，上游配图/话题 `tasks.md` 对跨实例、对象、微信行为及双端仍待验证；本机未见目标实证，非声称验收失败 | V1 需真实授权的微信兑换、近期访问、文本/图片 V2 资格/固定出口、签名安全模式消息、私有对象最小角色/净化/回收、网关域名与头、实际隔离 PG 索引/跨实例一致和撤权。真机两账号 iOS/Android 记录换号、相册/拍照与权限、慢网取消上传、长图/顺序/重试、输入法与光标、登录回跳和页面返回。记录应用/配置版本和样本产物，不含原图、密钥、账号或私有标识。 | 适用的各仓独立协议、事务、权限与宿主替身证据 |
| 旧 `server/modules/identity/index.ts` 单向 HMAC；未见权威目标库存、归属/角色映射、媒体/案件/在途任务或恢复点 | V2 需有权责任人提供环境/版本可追溯的脱敏库存、可信映射可行性、未映射/重复/孤儿裁决、帐号删除及留存、引用完整和计数对账、已接受写及挂起审核在原权威停写和恢复时的处置与恢复演练。真实数据、导入策略、停写窗口或不停机目标、保留旧只读策略均另立裁决；未证实不能开启生产。 | 空库合成用户下验证停写、原 Hub 授权只读与保持待查；真实库存、旧包和恢复点另授权 |
| 客户端 `business/ranking-release.ts` 无活跃公开口径，H2/H3 候选不是正式成绩登记 | 真实附件接收另签同版节点/口径、协议、速率范围、档位、许可和真机实测；不阻塞本地，不从未批准来源生成。 | B4 合成登记，缺登记继续拒绝附件，不影响纯文字发布 |

V1/V2 的报告记录证据来源、受权范围、版本/时间、实际通过项和缺项；不能仅以「命令成功」代替权威或真机证据。受控候选不启用 Hub 生产或改变旧库存。M0 提交前只运行 `openspec validate add-precision-speed-community --type change --strict --no-interactive` 和 `git diff --check` / 暂存检查等本地规划验证，不启动上述运行时。
