# Precision Speed 社区实施派发计划

B1a/B1b 已交受控切片，证据见[主规格](../../specs/precision-speed-community/spec.md)与[对账覆盖表](../../../docs/miniapp-platform-roadmap.md#交付与验证覆盖)，不重新派发。下列 B1 白名单仅为历史定位。R7 文字及作者路径复用 R1/R2/R6 与 T1，不等 R4；正式可信清扫与维护组合另等 R4。先清点旧动作与 `pending` 库存，再直切 `mode`、文字 DTO 和状态，交 B2。目标候选只走 Hub，未签真实门前保持生产关闭。

## 顺序、并行和共享锁

| 批次 | 何时可派 | 合入门槛 |
| --- | --- | --- |
| B1a 文字及作者 | M0 签收即可派；专属模块、替身与测试先行；写共享文件前取锁 | M0 + 共用注册锁交接；行为、OpenAPI、Bruno 通过；受控模式，默认关闭 |
| B1b 举报及维护 | B1a 合入及移除事务端口可用后派 | B1a 后；角色实时复核、案件原子性回归，登记扩展不改会话合同 |
| B2 话题 | R7 已接共用 T1；专属模型、规范化和测试可提前准备 | 验同一发布/移除事务；不新增审核端口 |
| B3 图片/审核/读图 | R3/R5、M1、已接线的 B2；真实启用另等 R8 | 复用 F1/M1 和唯一 A2，域保有引用、授权和发布事务 |
| B4 附件 | B1a 附件接缝确定后可在专属文件用合成登记开发；不等真实节点、不占测速目录 | B3 合入后接组合事务、验证带图和话题；B4 的唯一提交再与 B3 后基线对照 |
| R7 文字与作者 | 已定双仓规格；标准启动和共享 API 窗口经协调者发放后组合 | 严格文字合同、统一 T1、最终会话栅栏、R7-D、实际 OpenAPI 和 Bruno；不代签可信清扫 |
| C2 文字／作者先行 | 固定 R7 目标夹具与 B6 候选可派客户端控制器，不等 R4、富内容或真实原型 | 固定 B6、R7 文字与 R7-D 后签本机 HTTP 回环，不代签正式装配或全 C2 |
| C2 其余能力 | 分别等正式 R7/R4、社区 B2/B3/B4 和适用客户端原型 | 只消费已交付字段；角色、话题、字节、附件与回执分别验收 |
| V0 受控联验 | 文字先行可独验；完整 V0 等各能力成套 | 记录两端版本、命令、非零断言及缺项，不代签生产或全包 C4 |
| V1 目标云/真机、V2 权威数据/切换决策 | V0 后且各自前置获准，协调者另外派给有权限人员 | V1/V2 均通过仍只提供决策证据；不授权自动启用或导入数据 |

**共享锁由协调者发放，工作者不得自行解锁或合入。** 先报当前 H1/H2/H3 状态与预定合入点。H1 持有 `Cargo.toml`、`Cargo.lock` 和 `src/miniapps/precision_speed/mod.rs`；H2 除它们还占用 `migration/src/lib.rs`、`src/models/{mod.rs,_entities/{mod.rs,prelude.rs}}`、`src/app.rs`、任务及 `config/*.yaml`；H3 占用 Cargo、应用/控制器注册、`src/app.rs`、中间件、OpenAPI、请求测试注册、Bruno 公共文档及配置。B1a–B4 对触及的所有这些共享注册文件与平台会话/身份、DTO 注册、集成/任务注册、配置项一并申请独占窗口；只可排在 H 批锁释放或协调者明确批准的批间窗口内。若 H 批正在持有整组，不写其中任一文件，不提交损坏的半接线；可先做专有代码/夹具、独立测试，再在合入基线移植并重跑。协调者检阅所有生成文件及最终暂存列表，确认不组成两套 app resolver、error mapper 或工作调度；保留 H 现有候选、归属和日志行为。B1b/B2/B3/B4 若并行准备，`posts`、`moderation` 入口与 `workflow.rs` 的修改仍只在自己的组合接线窗口；同一时点只有一个写者。两个仓库分别派发，社区 C2 不写 Hub，Hub 批不写客户端。共享 B6 身份、宿主和构建由所有者串行交接；C1 成绩与 C2 社区只在各自专属文件并行。

## 所有代码批次的执行合同

- 只在获派隔离工作树改本批白名单，未列的一律只读。允许本地 Git、读取/编辑、OpenSpec、任务表关联的 Loco/Cargo、Node/pnpm、隔离 PostgreSQL、Bruno、受控微信/对象替身及回环 HTTP；不得调用真实微信、外部节点、后台、云资源/真实媒体/生产 DB，也不得部署、push、触碰未授权配置、改动别人的暂存/工作树或再派工。测试产物只在本机独享 schema、`target/`、专用临时目录或客户端忽略的构建输出；仅清理自己的。真实 AppID、令牌、云账号和媒体不进输出或日志。
- 本计划的生成路径是上限，不是必须改齐；按 Loco doctrine 使用 `cargo loco generate`，先核对预计输出和共享锁，生成实体只写本功能及其注册；禁止全仓重生成改变无关模块。数据库变更前读 Supabase PostgreSQL 技能；设计/实现 HTTP 回归用项目 API 与 Bruno 技能。版本或 Loco 生成路径需要扩白名单、发现共享文件冲突/缺测试库/测试角色/工具时，报协调者 **文件或命令、阻塞原因、影响的任务、未受影响可先完成部分**；不以其他目标补测，不自行加脚手架、修改会话公共合同或挪用既有测试环境。
- Hub 共享接线白名单 **S**（每批还须明确启用其中子集）：根 `Cargo.toml`,`Cargo.lock`（确需直接依赖，不更新无关包）；`src/miniapps/precision_speed/mod.rs`,`src/controllers/miniapps/mod.rs`,`src/models/mod.rs`,`src/models/_entities/{mod.rs,prelude.rs}`,`migration/src/lib.rs`,`src/dtos/mod.rs`,`src/integrations/mod.rs`,`src/tasks/mod.rs`,`src/app.rs`；`src/openapi.rs`,`docs/api/openapi.json`,`tests/requests/{mod.rs,openapi.rs}`,`tests/bruno/README.md`；`config/{development,test,production,scheduler}.yaml`（仅本功能键，生产默认关闭、不写实际端点或密钥）。平台 auth 或会话路径不属于 S，见具体批。无关 Git、发布/部署、规则、共享文档及 OpenSpec 现有变化禁止写入。各批的任务进度由协调者合并登记，不由并行 worker 同改 `tasks.md`。
- Hub 每批从根运行 `cargo test --locked --test precision_speed_community_<批名>` 下列指定套件，并在有专用库时运行（不得全跳过）`cargo test --workspace --locked`。运行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs && cargo api-docs --check`、`git diff --check`。OpenAPI 核对实际启用应用下路径、method、状态、schema、Bearer/图片凭证、头与不透传错误。最后验证仅本批白名单、一个提交、测试数非零。对声明的 HTTP 契约变化一并提交对应 Bruno 集合 B1a 起逐批追加，不能留待 V0。
- 启动 B1a 提供的 `cargo run --locked --example bruno_precision_speed_community`，只监听 `127.0.0.1:<端口>`，测试用 `TEST_DATABASE_URL` 仅注入本机专用 PostgreSQL（能创建独立 schema，杜绝实际会话、共享库；不打印连接串）。合成配置含两个启用应用、一个停用/未开放应用，甲/乙及另一应用身份、独立时钟与可控审核，B1b 后用测试角色。专库清理随入口退出；固定每个 suite 请求顺序，成功/失败及请求-id 断言。由 `tests/bruno` 运行 `npx --yes --package=@usebruno/cli@latest bru run miniapps/precision-speed/community/<批名> --env local --env-var baseUrl=http://127.0.0.1:PORT --noproxy --bail --reporter-json ../../target/bruno/community-<批名>.json --reporter-skip-all-headers --reporter-skip-body`（先建 `target/bruno`，替换端口及批名 `text/moderation/topics/media/attachment`；使用本机获准 CLI，禁止对任何外部 baseUrl）。每批可单独跑，负责自己的认证、数据和清理，不依赖上批凭据或测试执行顺序；提供实际请求数、测试数和失败/跳过，报告不得保留正文/令牌。负权限、故障注入、多连接事务由 Rust 做。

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

- 允许 `src/miniapps/precision_speed/community/{mod.rs,posts/{attachment.rs,submission.rs,projection.rs},workflow.rs}`,`src/dtos/precision_speed_community{.rs,/attachment.rs}`,`src/models/{precision_speed_community_attachment_*.rs,_entities/precision_speed_community_attachment_*.rs}`,`migration/src/*_precision_speed_community_attachment*.rs`；`tests/precision_speed_community_attachment.rs`,`tests/fixtures/precision_speed/community/attachment/**`,`examples/bruno_precision_speed_community.rs`,`tests/bruno/miniapps/precision-speed/community/attachment/**`；S 限 Cargo、模型/实体和迁移注册、OpenAPI、Bruno README 与请求测试注册。禁止使用 H 路由、H IP/目录、生产节点或批准清单代替成绩登记；不加排行、测速代码、调度或任何真实网络调用。
- 用合成口径和严格 `ScoreReportV1` 验证报告、投影和轮次所有权；未知组合、错档、边界、同轮不同摘要、异主拒绝与并行首写；附件在待审核图帖不公开、确认复用和退役快照不变；注入落盘失败状态/声明/计数一起回滚。运行 `attachment` 套件/Bruno 含旧纯文输入和换账号、不得含附加敏感字段。正式准入证据未齐也可合入，但不能接收真实组合。

- [合成准入与裁剪候选](../../../docs/miniapps/precision-speed/b4-attachment-admission-verification.md)已验 8/8，无运行注册。后续组合不可从六字段快照反推摘要或轮次；须先定经验证的规范摘要及报告归属，再证明同版绑定、退役复用、公开与失败回滚。F7 附件使用、5.1 及真实登记均未签。

## C2 — Hub-only 客户端

- 以小程序仓 `openspec/changes/adapt-community-to-miniapp-hub/{design,contract-fixtures,tasks}.md` 为目标消费合同。M0、原可选候选 `a9af2cf` 和旧 RPC 只供历史对照，不移植社区独立登录、两套配置、旧信封或 DTO。
- `PS.COMMUNITY.C2-TEXT-OWNER.Apply`：小程序专属传输、公开文字／回复、作者查询与确认及定向测试一个工位。复用 B6，按 F1–F4/F6/F8/F9 的文字／作者子集验首提、两种 `mode`、当前版下架后删除和同源恢复。不写全局会话、构建、真实页面交互、Hub 或旧 RPC；案件仅用于受控证据，不交维护 UI 或清扫。
- `PS.COMMUNITY.R7-TEXT-OWNER.Apply`：Hub 文字 DTO、状态、重提、T1 与最终会话栅栏由社区工位拥有。按原件取 R7-D 候选，不重做已验作者删除；核旧 `pending` 和已确认／待查动作，不能猜测迁移。共享启动、注册、迁移与 OpenAPI 分配独占窗口后再接线，按实际路由更新 Bruno。未获窗先做专属模块和隔离用例。
- `PS.COMMUNITY.C2-TEXT-OWNER.Verify`：固定前端 B6／C2 与 Hub R7 文字／R7-D 的同一候选组合，跑定向客户端测试、真实回环及独享 PostgreSQL。缺组合只签替身。正式 R7 另核标准装配与 T1、OpenAPI、Bruno；不代签正式维护或全 C2。
- 后续分别接 B2 话题、B3 图片和读图、B4 测速附件，以及正式举报维护和清扫。以各域实际合同为准；相关正式维护依 R4，生产媒体另等 R8。实际页面交互按适用原型验收，不能用控制器替身或构建产物代签。

## V0 — 双仓受控联验

按小程序仓 F1–F9 分批验证。对照当批 OpenAPI、Bruno、Rust 事务与客户端消费路径，核对请求、响应和后置条件；独享 PostgreSQL，使用合成身份、本机回环与受控微信和字节替身。正常、缺配置、关闭和故障下旧云 SDK／RPC、旧媒体、旧存储及代理调用均为零。停写时无新增业务写和上传；只允许获授权的原主体同源查证，证据不足保持待查。仅在写入恢复、动作仍有效且用户再次确认时，才可按原键、原开始时间、原条件及原负载重放。记录版本、命令、请求及断言数、失败／跳过和清理结果。

同阶段核对两仓 OpenSpec、用法与验收证据，注明另一仓无影响的依据。正式 R7 与社区 B2/B3/B4、C2 候选成套并通过关键回归后，执行一次 `PS.COMMUNITY.Review`，只审未覆盖差异的代码质量、项目规范和职责边界。C3 全包收口、C4 双仓组合终验、真实资格、生产、真机和旧包迁移分别签收。

## V1/V2 — 独立签收、零提交

这些是验收输入，不是生产写入步骤；持有人未获单独授权时只提交缺项报告，不连接云、修改配置或请求实际账户数据。

| 阻塞（M0 已核实） | 阻塞范围 / 后续需交的脱敏证据 | 本地可先完成 |
| --- | --- | --- |
| `src/platform/auth/mod.rs` 的已启用应用口与 `src/controllers/platform/miniapp_sessions.rs` 私有 Bearer 解析；平台当前未提供社区昵称、维护权限或媒体专用会话引用 | B1a/B3 要协调共享文件与 H1/H2/H3 重叠，不扩大现有会话公开合同；座席/租约以协调者最新状态为准，本计划未占用任何锁。若生成器超出 `S`，按路径申请独占。 | R7 专属模型、替身及夹具；C2 文字／作者先行 |
| `cloud-delivery.md` 历史仅记录可列出环境，上游配图/话题 `tasks.md` 对跨实例、对象、微信行为及双端仍待验证；本机未见目标实证，非声称验收失败 | V1 需真实授权的微信兑换、近期访问、文本/图片 V2 资格/固定出口、签名安全模式消息、私有对象最小角色/净化/回收、网关域名与头、实际隔离 PG 索引/跨实例一致和撤权。真机两账号 iOS/Android 记录换号、相册/拍照与权限、慢网取消上传、长图/顺序/重试、输入法与光标、登录回跳和页面返回。记录应用/配置版本和样本产物，不含原图、密钥、账号或私有标识。 | V0 的协议、事务、权限与宿主替身；B1a–B4 的代码完成 |
| 旧 `server/modules/identity/index.ts` 单向 HMAC；未见权威目标库存、归属/角色映射、媒体/案件/在途任务或恢复点 | V2 需有权责任人提供环境/版本可追溯的脱敏库存、可信映射可行性、未映射/重复/孤儿裁决、帐号删除及留存、引用完整和计数对账、已接受写及挂起审核在原权威停写和恢复时的处置与恢复演练。真实数据、导入策略、停写窗口或不停机目标、保留旧只读策略均另立裁决；未证实不能开启生产。 | 空库合成用户下验证停写、原 Hub 授权只读与保持待查；真实库存、旧包和恢复点另授权 |
| 客户端 `business/ranking-release.ts` 无活跃公开口径，H2/H3 候选不是正式成绩登记 | 真实附件接收另签同版节点/口径、协议、速率范围、档位、许可和真机实测；不阻塞本地，不从未批准来源生成。 | B4 合成登记，缺登记继续拒绝附件，不影响纯文字发布 |

V1/V2 的报告记录证据来源、受权范围、版本/时间、实际通过项和缺项；不能仅以「命令成功」代替权威或真机证据。受控候选不启用 Hub 生产或改变旧库存。M0 提交前只运行 `openspec validate add-precision-speed-community --type change --strict --no-interactive` 和 `git diff --check` / 暂存检查等本地规划验证，不启动上述运行时。
