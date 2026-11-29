# Precision Speed 社区实施派发计划

本文件是未来派发的建议边界，不是实施、访问云、修改客户端或启用生产的授权。M0 基线 Hub `dev@68ab7ae`；客户端证据 `28f9f49`，取证只读。M0 撰写期间 `dev` 又合入 H1 `9e8dacc`；该提交只涉及离线归属、Cargo、本应用注册和测速文档/夹具，不改变本计划的接口证据。实施以含 H1 的已合入最新基线开始，不为 M0 重写基线或直接触碰 `dev`。每批接单须以协调者给出的已合入提交为起点，按本 change 的 `design.md` HTTP 表、delta 场景和 `tasks.md` 验收。交付计数：**M0 一条纯规划提交；后续 5 条 Hub 实现提交（B1a/B1b/B2/B3/B4）和 2 条客户端提交（C0/C1）；V0/V1/V2 各零提交，仅报告**。归档、部署/生产迁移、真实准入口径均不计入，不直接合入 `dev` 或 push。

## 顺序、并行和共享锁

| 批次 | 何时可派 | 合入门槛 |
| --- | --- | --- |
| B1a 文字及作者 | M0 签收即可派；专属模块、替身与测试先行；写共享文件前取锁 | M0 + 共用注册锁交接；行为、OpenAPI、Bruno 通过；受控模式，默认关闭 |
| B1b 举报及维护 | B1a 合入及移除事务端口可用后派 | B1a 后；角色实时复核、案件原子性回归，登记扩展不改会话合同 |
| B2 话题 | B1a 的发布/移除端口固定后可与 B1b 并行做规范化、读、测试和自有模型；不得提前写组合入口 | B1b 合入后领取共享/组合锁，对删除及下架补同事务接线再验收 |
| B3 图片/审核/读图 | B2 合入后派；净化/储存和验签/审核可在本批专有目录内独立验证 | B2 后；包含受控替身、角色/证据联动和完整审核/字节验收 |
| B4 附件 | B1a 附件接缝确定后可在专属文件用合成登记开发；不等真实节点、不占测速目录 | B3 合入后接组合事务、验证带图和话题；B4 的唯一提交再与 B3 后基线对照 |
| C0 客户端变更 | M0 签收即可另仓派，只写 OpenSpec、无需 Hub 代码 | M0 + 两端 HTTP 样例签收；客户端仓一条规划提交 |
| C1 客户端适配 | C0 合入后可基于固定夹具做映射；若共用宿主文件/构建开关与测速客户端工作冲突先取锁 | B4 + C0，且 V0 对其候选提交通过；CloudBase 仍为默认 |
| V0 受控联验 | B4 合入、C1 有候选提交 | 报告两端版本、命令及结果；放行 C1 代码合入，不放行生产 |
| V1 目标云/真机、V2 权威数据/切换决策 | V0 后且各自前置获准，协调者另外派给有权限人员 | V1/V2 均通过仍只提供决策证据；不可自动打开默认开关或导数据 |

**共享锁由协调者发放，工作者不得自行解锁或合入。** 先报当前 H1/H2/H3 状态与预定合入点。H1 持有 `Cargo.toml`、`Cargo.lock` 和 `src/miniapps/precision_speed/mod.rs`；H2 除它们还占用 `migration/src/lib.rs`、`src/models/{mod.rs,_entities/{mod.rs,prelude.rs}}`、`src/app.rs`、任务及 `config/*.yaml`；H3 占用 Cargo、应用/控制器注册、`src/app.rs`、中间件、OpenAPI、请求测试注册、Bruno 公共文档及配置。B1a–B4 对触及的所有这些共享注册文件与平台会话/身份、DTO 注册、集成/任务注册、配置项一并申请独占窗口；只可排在 H 批锁释放或协调者明确批准的批间窗口内。若 H 批正在持有整组，不写其中任一文件，不提交损坏的半接线；可先做专有代码/夹具、独立测试，再在合入基线移植并重跑。协调者检阅所有生成文件及最终暂存列表，确认不组成两套 app resolver、error mapper 或工作调度；保留 H 现有候选、归属和日志行为。B1b/B2/B3/B4 若并行准备，`posts`、`moderation` 入口与 `workflow.rs` 的修改仍只在自己的组合接线窗口；同一时点只有一个写者。两个仓库分别派发，C1 不写 Hub，Hub 批不写客户端；与测速 C0/C1 交接公共宿主文件和构建开关。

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

## B3 — 图片、审核及读图、一条 Hub 提交

- 允许 `src/miniapps/precision_speed/community/{mod.rs,media/**,moderation/{mod.rs,text.rs,review/**,evidence.rs},workflow.rs,posts/{submission.rs,projection.rs,removal.rs}}`；`src/controllers/miniapps/precision_speed_community{.rs,/{media,callback}.rs}`,`src/dtos/precision_speed_community{.rs,/media.rs}`,`src/models/{precision_speed_community_media_*.rs,_entities/precision_speed_community_media_*.rs}`,`migration/src/*_precision_speed_community_media*.rs`,`src/tasks/precision_speed_community_media.rs`,`src/integrations/precision_speed_community_review/**`；如 B1a 暴露了稳定会话查验，直接复用；确需时仅 `src/platform/auth/mod.rs`,`src/models/miniapp_sessions.rs`,`src/models/miniapp_identities.rs` 加窄只读会话引用/按应用取受信审核身份，先独占、不改既有会话/身份表或 HTTP 合同；`tests/precision_speed_community_media.rs`,`tests/fixtures/precision_speed/community/media/**`,`examples/bruno_precision_speed_community.rs`,`tests/bruno/miniapps/precision-speed/community/media/**` 及 S。不改生产微信回调设置/角色、CDN、H 文件或通用认证框架。
- 四媒体 RPC、字节、微信回调及图帖生命周期；私有对象/时钟/工作器用受控替身，接入能独立测试的配置驱动微信协议适配，不需实际凭据。用官方向量验证回调（含应答前持久化），并跑当版、乱序、重复、过期、冲突、净化、封存、撤销、证据和事务场景。内存/故障脚本对象实现及两种审核实现复用同一接口测试，切换只改适配/装配、无领域分支；角色、可见性和证据均调用 B1 端口。不启用真实任务调度。执行 `media` 套件、Bruno（用合成图验证安全响应头、证据和短期失效），跑 B1 会话回归。回滚保留数据库和对象，停新写/推进而不变更旧状态读取。

## B4 — 测速附件、一条 Hub 提交

- 允许 `src/miniapps/precision_speed/community/{mod.rs,posts/{attachment.rs,submission.rs,projection.rs},workflow.rs}`,`src/dtos/precision_speed_community{.rs,/attachment.rs}`,`src/models/{precision_speed_community_attachment_*.rs,_entities/precision_speed_community_attachment_*.rs}`,`migration/src/*_precision_speed_community_attachment*.rs`；`tests/precision_speed_community_attachment.rs`,`tests/fixtures/precision_speed/community/attachment/**`,`examples/bruno_precision_speed_community.rs`,`tests/bruno/miniapps/precision-speed/community/attachment/**`；S 限 Cargo、模型/实体和迁移注册、OpenAPI、Bruno README 与请求测试注册。禁止使用 H 路由、H IP/目录、生产节点或批准清单代替成绩登记；不加排行、测速代码、调度或任何真实网络调用。
- 用合成口径和严格 `ScoreReportV1` 验证报告、投影和轮次所有权；未知组合、错档、边界、同轮不同摘要、异主拒绝与并行首写；附件在待审核图帖不公开、确认复用和退役快照不变；注入落盘失败状态/声明/计数一起回滚。运行 `attachment` 套件/Bruno 含旧纯文输入和换账号、不得含附加敏感字段。正式准入证据未齐也可合入，但不能接收真实组合。

## C0 — 小程序变更规格、一条客户端提交

- 仅写客户端 `openspec/changes/adapt-community-to-miniapp-hub/**`，用本地 Git、文件工具和 OpenSpec。不得改现有文字/配图/话题/测速变更、仓库配置、客户端源码或 Hub。两端共享映射版本以 M0 hash/HTTP 表为基准；记录旧版信封和回退、社区独立身份、游标/错误/时间字段、待核验写入和受控/真机的差别。
- 以 Hub 原有会话与合成样例建立验收场景：登录只恢复确认、内容同步不可见、请求重放不跨库、关闭开关后旧版不受影响。运行 `openspec validate adapt-community-to-miniapp-hub --type change --strict --no-interactive`、`git diff --check`；一个提交，协调者先确认双方样例。

## C1 — 小程序传输适配、一条客户端提交

- 允许 `src/platform/wechat/{community-hub*.ts,community-media*.ts,community-image-*.ts}`、`src/features/{community,community-author,community-hashtags,community-media,moderation}/**` 中社区注入和类型、`src/features/identity/contracts.ts` 仅扩已有窄端口类型、`src/pages/{community,moderation}/**` 仅最少的运行时依赖/作用域接线；`tests/{community-hub,community-client,community-client-write,community-author-client,community-topic-client,community-media,community-media-wechat,moderation}/**`，客户端 `openspec/changes/adapt-community-to-miniapp-hub/tasks.md`。若要改通用 request、微信构建注入或公共身份 Runtime，先按文件申请协调；只允许以本功能局部、默认关闭的接线起步。禁止更改 `project*.config.json`、真实域名/后台、现有 CloudBase server/shared 公开 RPC、测速/排行/广告、Hub 路径或页面重构。
- 现有 `IdentityPort`、社区 call、上传/读图端口收敛为所需契约；不要全局替换 `cloudRuntime`。Hub 本地账号用已认证 UUID，CloudBase 不重定义旧凭证语义。对照 HTTP 表覆盖 20 RPC、两种字节行为（上传签发表单与净化下载）、写头和路径映射；受控响应夹具独立跑授权、拒绝、取消、慢网进度、换号、未知结果查证、短图授权、两适配并存无串路。维护页面只把 `canModerate` 当门控。用默认关闭、可显式选择 Hub 的合成配置构建，不写真实端点。保留旧 `wx.cloud.callFunction` 包装及 CloudBase 图片路径、用户确认、原页状态恢复；未启用完整功能不能让客户端切去 Hub。
- 从客户端根（Node 24）运行 `node --test tests/community-hub/*.test.ts tests/community-client/*.test.ts tests/community-client-write/*.test.ts tests/community-author-client/*.test.ts tests/community-topic-client/*.test.ts tests/community-media/*.test.ts tests/community-media-wechat/*.test.ts tests/moderation/*.test.ts`、`pnpm typecheck`、`pnpm lint`、`pnpm build`、`git diff --check`；C0 严格验证复跑。提供受控版及默认版各自构建证据，检查两端样例并等 V0 对本提交的报告后合入。

## V0 — 受控联验、零提交

只读两端跟踪文件，运行前核对 Hub B4 和客户端 C1 提交、专用库/角色、回环及实际替身（旧 RPC 用客户端 SDK 路由替身）。仅使用测试产物目录、运行者独享 schema、本机回环。按 Hub 共用命令分别重跑五组 Rust/Bruno，按 C1 命令跑 Node/类型/构建；用两套后端夹具演练游客→身份确认→提交失败→同键恢复、作者状态、两用户及另一应用、话题计数、图片拒绝/重提/乱序、举报去权和下架、附件不进排行。对比客户端真实消费的字段、空值、顺序、错误和空页，而非比较不同后端 ID。中途关 Hub 主动写并挂起审核，验证不重放到旧后端，保留客户端未知状态继续核对；新操作在 CloudBase 受控路径可确认，旧版和会话 API 保持不变。输出两端基线、执行命令及状态、非零断言数、未完成目标项；失败则报告，不勾选生产签收。不可用真实 AppID 或宿主模拟输出替代真机验收。

## V1/V2 — 独立签收、零提交

这些是验收输入，不是生产写入步骤；持有人未获单独授权时只提交缺项报告，不连接云、修改配置或请求实际账户数据。

| 阻塞（M0 已核实） | 阻塞范围 / 后续需交的脱敏证据 | 本地可先完成 |
| --- | --- | --- |
| `src/platform/auth/mod.rs` 的已启用应用口与 `src/controllers/platform/miniapp_sessions.rs` 私有 Bearer 解析；平台当前未提供社区昵称、维护权限或媒体专用会话引用 | B1a/B3 要协调共享文件与 H1/H2/H3 重叠，不扩大现有会话公开合同；座席/租约以协调者最新状态为准，本计划未占用任何锁。若生成器超出 `S`，按路径申请独占。 | B1a 专属模型、替身及夹具；C0 客户端契约 |
| `cloud-delivery.md` 历史仅记录可列出环境，上游配图/话题 `tasks.md` 对跨实例、对象、微信行为及双端仍待验证；本机未见目标实证，非声称验收失败 | V1 需真实授权的微信兑换、近期访问、文本/图片 V2 资格/固定出口、签名安全模式消息、私有对象最小角色/净化/回收、网关域名与头、实际隔离 PG 索引/跨实例一致和撤权。真机两账号 iOS/Android 记录换号、相册/拍照与权限、慢网取消上传、长图/顺序/重试、输入法与光标、登录回跳和回退。记录应用/配置版本和样本产物，不含原图、密钥、账号或私有标识。 | V0 的协议、事务、权限与宿主替身；B1a–B4 的代码完成 |
| 旧 `server/modules/identity/index.ts` 单向 HMAC；未见权威目标库存、归属/角色映射、媒体/案件/在途任务或恢复点 | V2 需有权责任人提供环境/版本可追溯的脱敏库存、可信映射可行性、未映射/重复/孤儿裁决、帐号删除及留存、引用完整和计数对账、已接受写及挂起审核在回退时的处置与恢复演练。真实数据、导入策略、停写窗口或不停机目标、保留旧只读策略均另立裁决；未证实不能开启生产。 | 空库、合成用户、一次只写一个后端，演练关开关、兼容读和非破坏性代码回退 |
| 客户端 `business/ranking-release.ts` 无活跃公开口径，H2/H3 候选不是正式成绩登记 | 真实附件接收另签同版节点/口径、协议、速率范围、档位、许可和真机实测；不阻塞本地，不从未批准来源生成。 | B4 合成登记，缺登记继续拒绝附件，不影响纯文字发布 |

V1/V2 的报告记录证据来源、受权范围、版本/时间、实际通过项和缺项；不能仅以「命令成功」代替权威或真机证据。即使受控方案合入，正式环境默认及旧数据都不改变。M0 提交前只运行 `openspec validate add-precision-speed-community --type change --strict --no-interactive` 和 `git diff --check` / 暂存检查等本地规划验证，不启动上述运行时。
