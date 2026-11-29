# Dispatch Plan

## Goal

境内部署的 Miniapp Hub 仅用本地目录和免费的 ip2region IPv4/IPv6 XDB，为免登录的 Precision Speed 小程序下发 1–3 个已准入的中国大陆站点。手机先轻量并发探测，再直连同一站点完成上下行。候选请求不等 GitHub、节点探测或在线归属服务；不接官方测速 SDK、不建自有测速点、不经 Hub 转发流量。不新增历史、排行榜或社区业务。以请求路由、脱敏日志、加载/回退记录与双端真机网络证据分别核实这些边界。

## Verified Baseline

- Hub `dev` 基线 `3c3828a`：`src/miniapps/precision_speed/mod.rs`、`src/controllers/miniapps/mod.rs` 只有模块声明；`src/app.rs` 已挂现有会话路由和任务，`config/scheduler.yaml` 无作业。应用身份绑定、会话启用状态及凭据配置、统一 API 错误、请求日志、OpenAPI 路由一致性测试已存在。未发现已登记的测速能力、节点目录或免费 XDB；候选启用不得依赖用户登录、微信兑换或会话凭据。Hub CLI 由 `src/bin/main.rs` 进入 Loco；是否在真实入口暴露传输层对端仍须行为验证，不能从路由测试推定。规划期间 `dev` 合入现有会话追踪及会话规格归档；已复核受影响的 `src/app.rs`、`access_log.rs` 和追踪入口，测速实现从规划提交后的 HEAD 开始，保留现有日志、追踪及启动语义。
- 直接引用 [Design](design.md) 的既有核验：`spiritLHLS/speedtest.cn-CN-ID` 的 `CN.csv` 在 `586b267` 快照有 57 条、35 个 HTTPS 下载地址，移动、电信、联通子表分别等价于按 `operator` 筛选。未重测。HTTPS 和上游标签不是授权、归属或协议可用性证明。
- 客户端 `/Users/logan/Desktop/workspaces/WeChatProjects/precision-speed` 的 `dev` 基线 `28f9f49`；已只读核对 `AGENTS.md`、`README.md`、测速模块、测试入口及构建边界。`weapp-vite.config.ts` 的源码根是 `src`，微信工程指向 `dist/`；`project.config.json` 有他人的未提交改动，另有独立 `community-preview` 工作树。客户端实施从已确认基线起隔离工作树，不复制该改动，也不使用社区预览的配置、账号或产物。
- 当前 `src/features/speed-test/session.ts` 已有轮次、连接订阅、取消、全轮时限、迟到回调封存；`src/app.vue` 已接应用退后台，前台切页不是退后台。`src/platform/wechat/speed-test-runtime.ts` 装配静态清单、可选 UAPI 测速出口自查及单节点体验资格入口；网络详情的手动公网自查有独立构建配置，不是测速归属。当前发布文档要求线上空清单，未取得真实节点签收。`tests/speed-test-home/ACCEPTANCE.md` 的构建、IDE 及测试记录只证明旧实现及受控替身；本次未重跑，不能作为新契约或真机证据。

## Decisions Before Integration

协调者签收以下裁决后，由指定范围的 worker 同步对应 OpenSpec；本计划不改已有契约。未裁决项阻塞对应实现合入及启用，不阻塞后端存储、XDB、API 受控替身和客户端纯传输试验。

| 分歧与证据 | 需确认的范围与建议 |
| --- | --- |
| `readCandidates()` 读取同步构建清单；旧客户端按本地 UAPI 归属优先（最多 4 个、分批、3 秒），可能选中较慢的匹配点。[Hub 规格](specs/precision-speed-testing/spec.md) 要求按轮取 Hub 候选、最多 3 个、手机最快胜出，Hub 顺序只打平。旧空清单场景要求零网络请求。 | 为 Hub 模式同步客户端 `add-network-speed-test` 的选点、故障和真实接入范围。建议明确未配置 Hub 或离线为零请求；Hub 已配置、在线且用户点击时发一次可取消的候选请求，失败/全淘汰回到无节点重试，不走 UAPI、旧清单或硬编码 URL。批准 `use_ip_hint` 默认关闭的告知和选择语义，不把客户端代理未知当成 `false`。确认该 Hub 专用匿名接入的配置归属，保留其他功能的 CloudBase 接线。 |
| API 返回 URL、稳定来源 ID 与展示字段，现有清单还需要批准 origin、精确响应校验、档位与 `methodId`；客户端旧成绩终点迁移规则与 Hub 稳定来源 ID 不是同一身份。客户端旧裁决用 `wx.request` 二进制原始上传、三次正式延迟、顺序样本和 12.09375/3.09375 MiB 档；Hub 设计用 `wx.downloadFile`/`wx.uploadFile`、明确载荷与清理、默认每向 6 秒/最多并发 2、建议 24+8 MiB，显式展示探测耗时及预算/单项失败。 | 由协调者确认 API 和客户端共同版本边界。建议先保持现有 API 字段，以客户端受批准的协议/档位配置按精确 URL 三元组绑定候选（含 origin 和端口，不凭 ID 或 HTTPS 自动构造通道）；不匹配即不探测。若要改 DTO 则先单独批准 Hub 规格/OpenAPI 变更。以 Hub 设计的文件传输评估替身与实际协议；若原始上传节点不接受 multipart，不准入，除非双方同意并修订规格/设计后复验。裁决正式延迟与探测耗时显示、弱网档/预算、单项失败是否续测、短窗预算标记、结果口径和 `methodId`。不把失败、未验收口径或测试轮次写成成绩；既有历史/排行资格不得被稳定来源 ID 自动继承。 |
| `src/platform/wechat/network.ts` 为同类 Wi-Fi 切换读取并在内存比较 BSSID，首页摘要订阅读取信号也可能触发该路径；独立详情还读取局域网 IP。Hub 规格禁止选站采集这些值。 | 区分测速专用粗粒度连接源与独立详情；首页测速期间核查间接读取，不只检查请求参数。优先不读标识，用宿主连接变化事件触发封存，实测同类切换能否观察；宿主无法无标识检测时须明确覆盖缺口并协调，不能静默保留 BSSID 依赖。不得扩大到网络详情或替换其公网自查。 |
| 客户端既有发布裁决要求至少两个不同地区或运营商组的合格节点及获准第三方出口查询；Hub 规格允许实际合格节点只有一个且没有第三方归属服务。 | 两节点门槛是客户端发布政策分歧，不降低为接口有单条就可发版。签收前按更严节点数门槛安排授权覆盖；用境内免费 XDB 真实归属及未知回退取代测速 UAPI 前置条件，须经客户端规格/裁决同步。不修改独立网络详情的供应商前置条件。 |

## Delivery and Dependencies

**独立提交数：本规划 1 条，后续代码完成前 5 条（Hub 3、客户端 2），共 6 条。** 每条独立评审、按显式路径提交；受控集成和生产签收不产生功能提交。另需规格裁决写回 Hub 时，由协调者先批准并独立安排变更，不搭车到数据或客户端提交；归档/同步主规格是验收后独立动作，不计入这 6 条。

| 批次 / 单提交 | 派发依赖 | 合入依赖 |
| --- | --- | --- |
| H1 离线归属数据 | 规划签收即派；可与 C0 并行 | 规划 → H1 |
| H2 目录、准入与健康 | H1 合入后派；同一 Hub 注册/Cargo 写锁交接 | H1 → H2 |
| H3 可信入口、候选 API、OpenAPI、Bruno | H2 合入且目录读取端口可用后派；Hub 契约变更如需裁决须先批准 | H2 → H3；启用默认关闭。无需客户端真实节点证据即可合入 |
| C0 客户端 OpenSpec | 规划签收即派，与 H1 并行；协调者先给出上述裁决再定稿 | 规划和双方裁决 → C0；不等 Hub 代码 |
| C1 客户端测速接入 | C0 合入后派；使用固定候选 JSON、注入时钟及微信任务替身，不等 H2/H3 或外部输入 | C0 + H3；先做两端隔离联调，核对同一 JSON/错误契约再合入客户端 `dev`，未签收不得进入可用发布配置 |
| V0 受控集成／V1 真实签收（零提交） | V0 在 H3 合入、C1 可构建时派；V1 只在两端代码、V0 与外部前置批准齐备后派 | V0 通过后可合入 C1；V1 通过后才允许启用/归档或按项目规则推进稳定分支 |

H1 → H2 → H3 串行交接 `Cargo.toml`、`Cargo.lock`、`src/miniapps/precision_speed/mod.rs` 及生成器可能涉及的 `src/app.rs` 等共享注册点；H2 先独占模型、迁移、任务注册，H3 后独占路由、启动、错误和 OpenAPI 注册。不让生成器的暂时改动越出白名单；未授权共享文件需协调者先分配。客户端 C0 → C1 串行，跨仓只交换契约和报告，不由同一 worker 两端写入。

## Worker Boundaries

所有实施 worker 只进获派隔离工作树，读取必要上下文，写入仅限下列路径。工具只用本地 Git/文件操作、表内验证命令及与本批对应的 Loco/Cargo、OpenSpec、Node/pnpm、Bruno；只用独享 PostgreSQL/schema、进程内替身或回环入口。首次运行前检查目标；验证命令要有实际匹配的用例，零用例不算通过。缺专库、可核验构件、配置、共享文件权限或清单契约时，通过 Orca 报具体路径/命令、缺项、影响和仍可推进的替身任务；不改默认密钥、不以其他网络目标补测。除明确授权的 V1 人员外，禁止微信后台、真实节点探测和真实上下行、第三方节点运营方联络、部署及发布。全员不得 push、改别人的暂存/配置、清理共享资源、派子 worker、打印 AppID/凭据/原始 IP。任何工作树使用前后核对显式路径；用报告记录实际命令、状态码、样本/提交版本、失败和缺项，不勾选其他批次或替未验收任务签字。

### H1 — 离线数据与版本（任务 1.3）

- 允许 `src/miniapps/precision_speed/{mod.rs,ip_region/**}`、`tests/fixtures/precision_speed/ip_region/**`、`docs/miniapps/precision-speed/ip-region.md`、根 `Cargo.toml` / `Cargo.lock`；禁止目录模型、迁移、任务、入口、客户端。允许核对官方发布、许可及校验和证据；下载公开数据/依赖须按后续派发明确许可，仅进本批临时目录。无获准数据时用合成样本推进，不写伪造版本。
- 在 `ip-region.md` 分别固定 IPv4/IPv6 的上游引用（不可变提交或发布版）、文件名/格式、SHA-256、许可及免费分发条件，记录兼容稳定 Rust 客户端及锁文件版本。生产 XDB 作为包外可核验部署构件，拒绝未经批准的大文件入 Git；当前基线没有已签收的版本和散列。先验证两个家族，提供向量索引缓存和有界阻塞读，成对校验、成对热切换；缺失、损坏、未知、超预算返回无提示，更新失败保留旧对。
- 合成测试固定独立小型有效 XDB 双栈样本（或按格式确定性生成，记录生成步骤和散列）、截断/坏头/错误校验和/单家族缺失、无记录与成功切换样本；TEST-NET IPv4/`2001:db8::/32` 只进直接读取或注入的测试判定，线上公网规则不为样例放开。固定省市/ISP 同义名、空字段和非大陆的预期；不含真实用户 IP。单测证明不访问网络，文档以实际文件与兼容性核验为完成判据，缺正式构件只报替身完成。

```sh
cargo fmt --all -- --check
cargo test --locked --lib miniapps::precision_speed::ip_region
cargo clippy --workspace --all-targets --locked -- -D warnings
git diff --check
```

### H2 — 目录、准入、健康（任务 2.1–2.3、5.2 的隔离演练）

- 允许 `src/miniapps/precision_speed/{mod.rs,catalog/**}`、`src/models/{mod.rs,precision_speed_*.rs}`、`src/models/_entities/{mod.rs,prelude.rs,precision_speed_*.rs}`、`migration/src/{lib.rs,*_precision_speed_*.rs}`、`src/tasks/{mod.rs,precision_speed_*.rs}`、`src/app.rs` 的任务注册、`config/{development,production,test,scheduler}.yaml` 的本功能配置、`tests/precision_speed_catalog.rs`、`tests/fixtures/precision_speed/catalog/**`、`docs/miniapps/precision-speed/catalog.md`、根 `Cargo.toml` / `Cargo.lock`。禁止改 H1 实现、旧会话模型、候选路由/OpenAPI、Bruno、客户端。先读 Loco doctrine 和 Supabase PostgreSQL 技能；用 Loco 生成模型、迁移及任务骨架，核对生成器跨文件输出，不以全仓实体重生成更新其他应用。
- 目录导入来源只认 `CN.csv`，上游引用、散列、同步成功时间分开；固定快照引用可追溯，同步用有界受控文件/响应测试解析、格式异常、空表、哈希去重、重试和超时。审批绑定应用、来源、源 ID、完整端点及证据版本；只读发布指针可见完整快照。停用/撤销即时生效，换地址同旧端点退出，旧健康写入不能覆盖新版本。回退重算当前准入及健康；所有合格节点退出时目录读取不得提供默认候选。
- 调度每天同步，健康默认 10 分钟、并发 ≤4、2 秒/请求、成功时效 30 分钟、失败 3 次退出、成功 2 次恢复，运营方额度更紧则下调。仅已准入 HTTPS 允许目标、小负载、拒绝重定向及非公网目标并核对连接地址；解析/下载/网络检查都在发布事务之外。所有网络边界只测试拒绝与合规行为，使用 DNS/连接/时钟替身。不启动真实调度。交付目录端口供 H3 只读已发布快照，以及导入、停用和回退运行手册。

先显式注入独享 `TEST_DATABASE_URL` 且使用准备好的合成 CSV（下列集成测试需验证数据库状态、并发、边界、停用、回退；定时任务仅列出）。任务名及 `file:` / `source_ref:` 是本批交付接口，补导命令必须实际跑通。

```sh
cargo fmt --all -- --check
cargo test --locked --lib miniapps::precision_speed::catalog
cargo test --locked --test precision_speed_catalog
cargo loco --environment test scheduler --config config/scheduler.yaml --list
cargo loco --environment test task precision_speed_import file:tests/fixtures/precision_speed/catalog/valid.csv source_ref:synthetic-v1
cargo clippy --workspace --all-targets --locked -- -D warnings
git diff --check
```

### H3 — 可信来源、候选 API 和契约回归（任务 3.1–3.4）

- 允许 `src/miniapps/precision_speed/{mod.rs,candidates/**,ingress/**}`、`src/controllers/miniapps/{mod.rs,precision_speed.rs}`、`src/app.rs` 的本能力初始化和路由、`src/bin/main.rs`（仅当需接真实 socket metadata，保留现有启动语义）、`src/middleware/{access_log.rs,api_errors.rs}` 的本接口范围、`src/openapi.rs`、`config/{development,production,test}.yaml` 的本功能配置、`docs/api/openapi.json`、`tests/requests/{mod.rs,precision_speed_candidates.rs,openapi.rs}`、`examples/bruno_precision_speed_candidates.rs`、`tests/bruno/{README.md,miniapps/precision-speed/**}`、`docs/miniapps/precision-speed/ingress.md`；必要依赖由本批独占根 `Cargo.toml` / `Cargo.lock`，不得更新无关依赖。禁止改旧会话权限/错误语义、H1/H2 数据实现、生产反代、客户端。若 Loco 真实入口需要额外公共文件或更改已有启动契约，先报协调者；隔离测试继续做，来源默认未知，不退回信任客户端头。
- 复用应用键校验和 ID 绑定，测速能力单独启用并默认关闭。验证真实 TCP 入口直连对端；反代模式只允许受信的直接对端和被入口覆盖的单值规范来源头，拒绝异常、多值、非公网/自报地址。说明网关删除同名入站头、脱敏入口日志；分别用本地启动/真实 socket 和注入测试证明来源选择，不拿测试伪头代替部署核验。未授权、已知代理、不可信来源、未知或预算超时直接用通用候选；归属过程不得输出原始地址。
- 只读当前目录，过滤、探测入口去重、确定性排序和跨运营商备选，稳定同分，未知时按健康和多样性。H3 用 H1/H2 的端口测试同城同运营商、同省、部分字段、两家族、单条、过期及撤销后的下一次读取；拒绝客户端提交 IP、重复/非法参数。对 `GET /api/v1/apps/{app}/speed-test-candidates` 核对 `200`（1–3 条、字段/null、稳定排序）、`404`（应用未知/关闭/能力未开）、`422`、`429`（`Retry-After` 秒数）、`503`（无节点），适用响应 `no-store`、`x-request-id` 和统一错误。限流应用级每进程默认 600/min，不等待；测试两应用隔离且匿名无微信兑换。隔离请求捕捉日志/trace 检查无用户、凭据、原始 IP，并断言候选处理未调用同步、健康或第三方。
- 生成控制器后只注册本能力；`cargo api-docs` 更新 OpenAPI，路由测试核对注册/文档一致。新 Bruno example 出独立测试 schema、仅绑定 `127.0.0.1`、只加载合成目录、归属及应用开关（至少启用有/无候选、停用、其他应用），固定测试限额/时钟供 `429` 独立覆盖，退出只清理自己创建的 schema。Bruno 按本项目测试技能做 HTTP 方法、参数、状态、响应头结构和隔离断言；并发/网络替身边界由 Rust 覆盖。

```sh
cargo fmt --all -- --check
cargo loco --environment test routes
cargo api-docs
cargo api-docs --check
cargo test --locked --test mod requests::precision_speed_candidates
cargo test --locked --test mod requests::openapi
cargo clippy --workspace --all-targets --locked -- -D warnings
openspec validate add-precision-speed-testing --type change --strict --no-interactive
git diff --check
```

另用显式 `TEST_DATABASE_URL` 指向专库，在两个终端分别执行下列命令（`BRUNO_PORT` 由隔离运行者预留；示例用 15150，已占用则两端统一改值）。不打印配置或响应体。

```sh
BRUNO_PORT=15150 cargo run --locked --example bruno_precision_speed_candidates
```

```sh
mkdir -p target/bruno
cd tests/bruno
npx --yes --package=@usebruno/cli@latest bru run miniapps/precision-speed \
  --env local --env-var baseUrl=http://127.0.0.1:15150 --noproxy --bail \
  --reporter-json ../../target/bruno/precision-speed.json \
  --reporter-skip-all-headers --reporter-skip-body
```

### C0 — 客户端行为裁决落稿

- 允许客户端 `openspec/changes/add-network-speed-test/` 既有测速提案、设计、任务、`transport-decision.md` 与 `specs/network-speed-test/spec.md`；如果协调者选择建立接入变更，则改为单独授权的新变更目录，两种方式择一，避免并列矛盾。禁止 Hub 写入、客户端代码/构建/后台配置及其他功能规格。只用 Git/文件/OpenSpec。提交前明确同一组跨端 JSON 错误样例、默认关闭、用户许可和回退、协议/字段与历史边界，和 H3 使用同一 Hub 规格版本。

```sh
pnpm spec:list
pnpm spec
git diff --check
```

### C1 — 既有测速会话接入（任务 4.1–4.2）

- 允许客户端 `src/features/speed-test/**`、`src/platform/speed-test/**`、`src/platform/wechat/{speed-test-runtime.ts,network.ts}`（仅增加测速专用边界、不改详情行为）、`src/pages/index/index.vue` 的测速交互、`tests/{speed-test,speed-test-http,speed-test-home}/**`、`tests/network-info/wechat-network.test.ts` 的边界回归。禁止 `project.config.json`、私有配置、`weapp-vite.config.ts`、云适配、社区/广告/历史/排行实现、依赖清单/锁及 Hub。若无法在白名单内验证隐私和切换，先报告冲突；不拿社区预览资产或真实 AppID 做替身测试。
- 沿用 `createSpeedTest` 和既有首页，配置只注入无凭据的 Hub 地址与应用键（建议变量 `VITE_PRECISION_SPEED_HUB_ORIGIN` / `VITE_PRECISION_SPEED_HUB_APP`，详见本批更新的 `src/platform/speed-test/README.md`。批准的端点协议表单独注入 `VITE_PRECISION_SPEED_HUB_PROTOCOLS`，只提供候选匹配和校验规则，不能产生候选或启用未批准协议）；缺配置失败关闭。候选请求只在非离线轮次用户开始后发一次，使用专用取消句柄，与节点传输分开；不发送用户标识、IP、Wi-Fi 标识或授权令牌。候选不跨轮缓存，不接力旧清单或测速 UAPI；HTTP 和协议无效时只显示可理解的重试状态。对 JSON、响应大小、URL、顺序和档位做本地验证，严格匹配已核准协议而非拼 URL。
- 用现有轮次封存、假时钟及微信任务替身验证：正常 ≤3 条共享 1.2 秒、弱网 ≤2 条且至多 2 秒，最快有效者胜出，同耗时用 Hub 顺序；慢首选/全失败、超时/重复点击、不授权/允许且不弹定位、失败后重试均有断言。对批准的传输口径测试同节点双向、有界时长和并发、发起前的字节预算、精确回执和实际长度、短窗口、部分失败及十进制 Mbps；取消/断网/切网/退后台清理临时文件，迟到任务既不产生读数也不保留临时文件，重试重新取候选。浏览首次进入零请求、连接确认不闪动、前台切页保留轮次；回归既有历史、单位、网络详情；不新增历史持久化/API。

```sh
node --test tests/speed-test*/*.test.ts tests/network-info/*.test.ts tests/history/*.test.ts tests/speed-units/*.test.ts
pnpm typecheck
pnpm spec
pnpm exec eslint src/features/speed-test src/platform/speed-test src/platform/wechat/speed-test-runtime.ts src/platform/wechat/network.ts src/pages/index/index.vue tests/speed-test tests/speed-test-http tests/speed-test-home tests/network-info/wechat-network.test.ts
VITE_PRECISION_SPEED_HUB_ORIGIN='' VITE_PRECISION_SPEED_HUB_APP='' VITE_PRECISION_SPEED_HUB_PROTOCOLS='' VITE_PRECISION_SPEED_TEST_MANIFEST='' VITE_PRECISION_SPEED_TEST_EGRESS='' VITE_PRECISION_SPEED_TEST_QUALIFICATION='' VITE_PRECISION_NETWORK_INFO_PUBLIC_IP='' pnpm build --outDir .tmp/precision-speed-disabled
VITE_PRECISION_SPEED_HUB_ORIGIN='https://hub.example.invalid' VITE_PRECISION_SPEED_HUB_APP='precision-speed' VITE_PRECISION_SPEED_HUB_PROTOCOLS='[]' VITE_PRECISION_SPEED_TEST_MANIFEST='' VITE_PRECISION_SPEED_TEST_EGRESS='' VITE_PRECISION_SPEED_TEST_QUALIFICATION='' VITE_PRECISION_NETWORK_INFO_PUBLIC_IP='' pnpm build --outDir .tmp/precision-speed-fixture
git diff --check
```

第二次构建只检查注入和产物，不启动网络；运行态通过 `tests/speed-test-home/release-runtime.test.ts` 编译入口并注入请求、文件、时钟与连接替身，需断言精确请求序列、合法端点、不泄露、未验收清单不启用。不以旧验收页记录的测试数或旧 lint 失败代替本批结果。

### V0 — 两端受控集成（任务 5.2–5.3 的代码证据）

协调者或隔离验证 worker：只读两端代码，允许工件 `target/bruno/`、客户端 `.tmp/` 和运行者独享临时资源；禁止写跟踪文件、共享配置、微信后台及真实服务。按 H2 演练回退，复跑 H3 Bruno 与 C1 发布接线/构建；用同一份合成响应/错误消费契约对照 Swagger 的字段、空值、顺序、重试及状态映射。用替身实际确认两端行为，不把宿主模拟器、样例响应或本地 P95 写成生产证据。运行（Hub 根；数据库显式隔离）：

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo api-docs --check
cargo test --workspace --locked
openspec validate --all --strict --no-interactive
git diff --check
```

再在客户端根运行 C1 所列命令；在两端报告中互引基线/待合入提交和脱敏的失败记录。被基线失败挡住时注明原命令与归属，不能宣称已通过，不修无关代码。

### V1 — 免费节点与真机发布签收（任务 1.1–1.2、4.3、5.1–5.3）

仅协调者另发授权给境内部署负责人、微信管理员及指定体验验收员。默认只读代码，写入只限另行批准的部署配置、微信后台对应类别及私有脱敏验收产物；当前规划不授权这些工具或动作。缺一项权限或证据，就保持 Hub 能力关闭或候选池为空；撤销节点后按回退流程重新计算，资料未齐不能用旧目录复活节点。

1. 先有境内 Hub/可信入口和日志权限，部署 H1 核准的 XDB 数据对，核验双栈生效、离线降级、可回退。运营方书面许可明确节点所属中国大陆、探测/上线/验收上下行都免费、具体端点/协议、并发/频率/流量上限，约定证据采集。公开 CSV 不等于许可。持证人员核对节点域名 ICP、TLS/证书及端口、目标 AppID 容量与 `request`（Hub 和 ping）、`downloadFile`、`uploadFile` 类别；仅改变需用项，不开启跳过域名/TLS 校验。
2. 有权限人员用批准的试验构建和发布手册，先在真实体验版做小样本：探测正确响应、两个受限下载大小及受限上传字节回执（文件协议按批准后的格式），核对 302、字节和超时停止；协议/域名/端口/返回不符不准入。再按批准档位作真机完整一轮，客户端和节点证据要能对应：同一站点、Hub 仅接候选、有效字节、窗口、耗时、用户取消/断网/切网/进入后台、迟到数据和临时文件回收。记录两端 iOS/Android、微信及基础库、renderer、Wi-Fi/蜂窝、实际运营商、出口归属/回退及覆盖范围；测试尾量与后续零新增负载，不在记录中带真实 AppID、原始出口、凭据。单设备小样是可行性，不是发布批准。
3. 只在境内隔离预发布、获准容量内评估 P95（Hub 处理初始目标 50 ms），用受控快照做负载，不把压力送至第三方。以独立窗口日志的请求完成事件核对 P95/样本数、降级原因、状态分布及缺失日志；真机逐轮记录点击至选中、有效候选比例和完整成功率，列分母、失败阶段、覆盖设备/运营商/档位。演练按节点停用、目录回退、GitHub 不可达/数据缺失及所有节点退出后 `503`，不让过期/撤销节点恢复。由协调者对照 V0、实际覆盖和发布政策签收，再启用，最后归档；未覆盖不得宣称可用。

V1 工件校验与诊断命令（明确已批准环境；先校验目标与数据；不在本规划运行）。下面的 `XDB_DIR` 必须是 H1 手册提供的验收目录，`V1_*` 日志/文件仅为授权运行者私有的脱敏产物。构建时按 C1 手册注入签收的协议配置，验证下载/上传类别是否足够，不从 Hub 响应生成协议参数。

```sh
(cd "$XDB_DIR" && shasum -a 256 -c SHA256SUMS)
cargo loco --environment production scheduler --config config/scheduler.yaml --list
openspec validate --all --strict --no-interactive
```

```sh
trial_protocols=$(jq -ce . "${APPROVED_TRIAL_PROTOCOL_FILE:?}") && \
VITE_PRECISION_SPEED_HUB_ORIGIN="${APPROVED_TRIAL_HUB_ORIGIN:?}" VITE_PRECISION_SPEED_HUB_APP='precision-speed' VITE_PRECISION_SPEED_HUB_PROTOCOLS="$trial_protocols" VITE_PRECISION_SPEED_TEST_MANIFEST='' VITE_PRECISION_SPEED_TEST_EGRESS='' VITE_PRECISION_SPEED_TEST_QUALIFICATION='' VITE_PRECISION_NETWORK_INFO_PUBLIC_IP='' pnpm build --outDir .tmp/precision-speed-trial
```

```sh
jq -s '[.[] | select(.fields.message == "http_request_completed" and .span.route == "/api/v1/apps/{app}/speed-test-candidates") | .fields.duration_ms] | sort | if length == 0 then error("no samples") else {samples:length,p95_ms:.[((length * 0.95 | ceil) - 1)]} end' "${V1_HUB_LOG:?}"
```

P95 命令针对 H3 输出的 JSON 完成事件；在正式测量前用隔离日志验证字段和筛选（若采集器包装不同，先导出为同一形状），不使用其他路由或包含节点流量的样本。境内受控样本命令如下，仅在隔离预发布 Hub 主机，确认 15150 是专用回环入口、`precision-speed` 已装合成快照、健康和同步均未开启外部网络、窗口内无其他候选请求后执行。示例上限是 100 次、并发 2；需先经环境负责人批准，且不得改成公网地址。它只测处理时延，不代表容量上限或手机体验。

```sh
seq 100 | xargs -P 2 -I '{}' curl --silent --show-error --noproxy '*' --max-time 5 \
  -H 'x-request-id: precision-speed-load-{}' -o /dev/null -w '%{http_code}\n' \
  'http://127.0.0.1:15150/api/v1/apps/precision-speed/speed-test-candidates?network_type=wifi&use_ip_hint=false' | sort | uniq -c
```

核对状态数与日志样本数均为 100；不足、超时或 `429` 均保留结果并单独解释，不能当成 100 次成功样本。另用启用归属的合成可信入口场景复测处理时延，境内真实入口取证单列。体验版上传和域名审核由有权限人按客户端手册完成；入口、协议和抓取位置未授权前没有可执行的真机命令。真机操作以步骤 1–3 的逐节点矩阵为验收，不以构建成功代替。

## Open Inputs

- **现在可派：** H1 的合成双栈、版本/许可核对与 C0 的客户端裁决草案；后续 H2/H3 及 C1 的受控实现不等实际节点。数据库隔离及本机工具是否就绪应由实施 worker 在运行时确认；本规划没有启动或占用它们。
- **待协调的内部裁决：** 两端选点、传输/预算、结果身份及隐私/配置边界，是否要修订 Hub 的公开契约；反代没有真实 socket 和头覆盖证据时只验通用候选，不能上线宣称可信归属。
- **实际外部输入：** 经核验许可、版本、散列及兼容性的免费 IPv4/IPv6 XDB 部署构件；境内 Hub、测试/预发布的网络入口权限及真实日志/网关证据；节点运营方免费书面许可及批准端点/额度/协议（尚无本功能已签收节点）；目标 AppID 的管理员/体验权限、各类合法域名容量及 ICP/TLS 审核；iOS/Android 真机和获准网络覆盖。源码里的 AppID、既有构建入口、候选公开快照和体验试验说明不能替代这些外部证据。
