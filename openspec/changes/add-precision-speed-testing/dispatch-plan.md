# Dispatch Plan

## Goal

境内部署的 Miniapp Hub 仅用本地目录和免费的 ip2region IPv4/IPv6 XDB，为免登录的 Precision Speed 小程序下发 1–3 个已准入的中国大陆站点。手机先轻量并发探测，再直连同一站点完成上下行。候选请求不等 GitHub、节点探测或在线归属服务；不接官方测速 SDK、不建自有测速点、不经 Hub 转发流量。不新增历史、排行榜或社区业务。以请求路由、脱敏日志、加载/回退记录与双端真机网络证据分别核实这些边界。

## Verified Baseline

下列是立项时的冻结基线，不是当前交付状态。H1/H2/H3、C1 和受控 V0 的现行边界见[应用路线](../../../docs/miniapps/precision-speed/README.md)和[验收记录](../../../docs/miniapps/precision-speed/verification.md)。此处的已执行卡片只供追溯，待办以[任务表](tasks.md)为准。

- Hub `dev` 基线 `3c3828a`：`src/miniapps/precision_speed/mod.rs`、`src/controllers/miniapps/mod.rs` 只有模块声明；`src/app.rs` 已挂现有会话路由和任务，`config/scheduler.yaml` 无作业。应用身份绑定、会话启用状态及凭据配置、统一 API 错误、请求日志、OpenAPI 路由一致性测试已存在。未发现已登记的测速能力、节点目录或免费 XDB；候选启用不得依赖用户登录、微信兑换或会话凭据。Hub CLI 由 `src/bin/main.rs` 进入 Loco；是否在真实入口暴露传输层对端仍须行为验证，不能从路由测试推定。规划期间 `dev` 合入现有会话追踪及会话规格归档；已复核受影响的 `src/app.rs`、`access_log.rs` 和追踪入口，测速实现从规划提交后的 HEAD 开始，保留现有日志、追踪及启动语义。
- 直接引用 [Design](design.md) 的既有核验：`spiritLHLS/speedtest.cn-CN-ID` 的 `CN.csv` 在 `586b267` 快照有 57 条、35 个 HTTPS 下载地址，移动、电信、联通子表分别等价于按 `operator` 筛选。未重测。HTTPS 和上游标签不是授权、归属或协议可用性证明。
- Precision Speed 客户端仓库的 `dev` 基线 `28f9f49`；已只读核对 `AGENTS.md`、`README.md`、测速模块、测试入口及构建边界。`weapp-vite.config.ts` 的源码根是 `src`，微信工程指向 `dist/`；`project.config.json` 有他人的未提交改动，另有独立 `community-preview` 工作树。客户端实施从已确认基线起隔离工作树，不复制该改动，也不使用社区预览的配置、账号或产物。
- 当前 `src/features/speed-test/session.ts` 已有轮次、连接订阅、取消、全轮时限、迟到回调封存；`src/app.vue` 已接应用退后台，前台切页不是退后台。`src/platform/wechat/speed-test-runtime.ts` 装配静态清单、可选 UAPI 测速出口自查及单节点体验资格入口；网络详情的手动公网自查有独立构建配置，不是测速归属。当前发布文档要求线上空清单，未取得真实节点签收。`tests/speed-test-home/ACCEPTANCE.md` 的构建、IDE 及测试记录只证明旧实现及受控替身；本次未重跑，不能作为新契约或真机证据。

## Decisions Before Integration

协调者已将以下裁决用于后端设计和客户端规格实施。客户端 `52903d8` 记录 Hub 请求、原始传输、预算和真实发布门槛。客户端旧有功能的交叉引用同步后，C1 以合入的客户端规格为基线。

| 分歧与证据 | 需确认的范围与建议 |
| --- | --- |
| `readCandidates()` 读取同步构建清单；旧客户端按本地 UAPI 归属优先（最多 4 个、分批、3 秒），可能选中较慢的匹配点。[Hub 规格](specs/precision-speed-testing/spec.md) 要求按轮取 Hub 候选、最多 3 个、手机最快胜出，Hub 顺序只打平。旧空清单场景要求零网络请求。 | 为 Hub 模式同步客户端 `add-network-speed-test` 的选点、故障和真实接入范围。建议明确未配置 Hub 或离线为零请求；Hub 已配置、在线且用户点击时发一次可取消的候选请求，失败/全淘汰回到无节点重试，不走 UAPI、旧清单或硬编码 URL。批准 `use_ip_hint` 默认关闭的告知和选择语义，不把客户端代理未知当成 `false`。确认该 Hub 专用匿名接入的配置归属；目标发布包不保留 CloudBase 业务接线或回退。 |
| API 提供 URL 和稳定来源 ID。客户端已具备 Speedtest.cn 原始传输、字节回执和低流量档。 | 按单一 DTO 契约接入，不保留旧 DTO 别名。首期复用 `wx.request` 的原始二进制上传、三次正式延迟、顺序吞吐样本和 12.09375/3.09375 MiB 档。客户端校验 Hub 下发的完整同源三元组和固定协议。节点地址由 Hub 管理并由微信合法域名配置限制。Hub 候选 ID 不授予既有成绩登记资格。 |
| `src/platform/wechat/network.ts` 为同类 Wi-Fi 切换读取并在内存比较 BSSID，首页摘要订阅读取信号也可能触发该路径；独立详情还读取局域网 IP。Hub 规格禁止选站采集这些值。 | 区分测速专用粗粒度连接源与独立详情；首页测速期间核查间接读取，不只检查请求参数。优先不读标识，用宿主连接变化事件触发封存，实测同类切换能否观察；宿主无法无标识检测时须明确覆盖缺口并协调，不能静默保留 BSSID 依赖。不得扩大到网络详情或替换其公网自查。 |
| 客户端既有发布裁决要求至少两个不同地区或运营商组的合格节点及获准第三方出口查询；Hub 规格允许实际合格节点只有一个且没有第三方归属服务。 | 两节点门槛是客户端发布政策分歧，不降低为接口有单条就可发版。签收前按更严节点数门槛安排授权覆盖；用境内免费 XDB 真实归属及未知回退取代测速 UAPI 前置条件，须经客户端规格/裁决同步。不修改独立网络详情的供应商前置条件。 |

## Delivery and Dependencies

**独立提交数：本规划 1 条，后续代码完成前 5 条（Hub 3、客户端 2），共 6 条。** 每条独立评审、按显式路径提交；受控集成和生产签收不产生功能提交。另需规格裁决写回 Hub 时，由协调者先批准并独立安排变更，不搭车到数据或客户端提交；归档/同步主规格是验收后独立动作，不计入这 6 条。

| 批次 / 单提交 | 派发依赖 | 合入依赖 |
| --- | --- | --- |
| H1 离线归属数据 | 规划签收即派；可与 C0 并行 | 规划 → H1 |
| H2 目录、准入与健康 | H1 合入后派；同一 Hub 注册/Cargo 写锁交接 | H1 → H2 |
| H3 可信入口、候选 API、OpenAPI、Bruno | H2a 只读端口可用，由协调者在 H2b 签收后分配共享写窗；不依赖实际同步或 H2c 调度 | 启用默认关闭；合成 V0 不要求真实节点或生产入口 |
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
- 联网同步默认关闭、单独执行；健康作业默认关闭，获准调度后每 10 分钟运行，并发 ≤4、2 秒/请求、成功时效 30 分钟、失败 3 次退出、成功 2 次恢复，运营方额度更紧则下调。仅已准入 HTTPS 允许目标、小负载、拒绝重定向及非公网目标并核对连接地址；解析/下载/网络检查都在发布事务之外。所有网络边界只测试拒绝与合规行为，使用 DNS/连接/时钟替身。不启动真实调度。交付目录端口供 H3 只读已发布快照，以及导入、停用和回退运行手册。

按 [R0 验证环境](../../../tests/README.md) 注入独享 `TEST_DATABASE_URL`。H2b 用合成 CSV 和回环 HTTP 替身验证同步；`precision_speed_catalog_sync` 在护栏创建的 schema 中运行真实 Loco CLI，检查任务列表、默认关闭及 `file:` / `source_ref:` 补导和 `version:` 回退。H2c 单独验证调度注册，只列出、不运行。

```sh
cargo fmt --all -- --check
cargo test --locked --lib miniapps::precision_speed::catalog
cargo test --locked --test precision_speed_catalog --test precision_speed_catalog_sync
cargo api-docs --check
cargo clippy --workspace --all-targets --locked -- -D warnings
git diff --check
```

### H3 — 可信来源、候选 API 和契约回归（任务 3.1–3.4）

- R10 准备与接线分开：准备只写 `src/miniapps/precision_speed/catalog/`、`src/models/precision_speed_{catalogs,admissions,snapshots}.rs`、`tests/precision_speed_catalog.rs`、目录文档及本变更的 H3 材料；不挂公共路由。正式 H3 在共享窗口内方可接线，使用 `src/miniapps/precision_speed/{mod.rs,candidates/**,ingress/**}`、`src/controllers/miniapps/{mod.rs,precision_speed.rs}`、`src/dtos/{mod.rs,precision_speed_candidates.rs}`、`src/app.rs` 的本能力初始化和路由、`src/platform/{settings.rs,runtime.rs}` 的 R1 单一装配、`src/middleware/{access_log.rs,api_errors.rs}` 的窄响应接缝、`src/openapi.rs`、`config/{development,production,test}.yaml` 的本功能配置、`docs/api/{README.md,openapi.json}`、`tests/requests/{mod.rs,precision_speed_candidates.rs,openapi.rs}`、`examples/bruno_precision_speed_candidates.rs`、`tests/bruno/{README.md,run.py,miniapps/precision-speed/candidates/**}` 和 `docs/miniapps/precision-speed/ingress.md`。`src/bin/main.rs` 仅用于经确认必须接的 TCP 对端元数据，保留既有启动语义；额外公共文件、根 `Cargo.toml` / `Cargo.lock` 或启动契约改动须另交共享锁。测试可在 H3 专属夹具内适配 H2b 测试的旧读端口；不得恢复完整读投影。禁止改旧会话权限/错误、H1/H2 写入协议与迁移、生产反代和客户端。若入口无法证明来源，默认不用 IP 提示，不退回信任客户端头。合成 V0 可用 H2a 直接构造目录和健康状态，不等 H2b 同步或 H2c 探测上线。
- 复用应用键校验和 ID 绑定，测速能力单独启用并默认关闭。验证真实 TCP 入口直连对端；反代模式只允许受信的直接对端和被入口覆盖的单值规范来源头，拒绝异常、多值、非公网/自报地址。说明网关删除同名入站头、脱敏入口日志；分别用本地启动/真实 socket 和注入测试证明来源选择，不拿测试伪头代替部署核验。未授权、已知代理、不可信来源、未知或预算超时直接用通用候选；归属过程不得输出原始地址。
- 只读当前目录，过滤、探测入口去重、确定性排序和跨运营商备选，稳定同分，未知时按健康和多样性。H3 用 H1/H2 的端口测试同城同运营商、同省、部分字段、两家族、单条、过期及撤销后的下一次读取；拒绝客户端提交 IP、重复/非法参数。对 `GET /api/v1/apps/{app}/precision-speed/speed-tests/candidates` 核对 `200`（1–3 条、字段/null、稳定排序）、`404`（应用未知/关闭/能力未开）、`422`、`429`（`Retry-After` 秒数）、`503`（无节点），适用响应 `no-store`、`x-request-id` 和统一错误。限流应用级每进程默认 600/min，不等待；测试两应用隔离且匿名无微信兑换。隔离请求捕捉日志/trace 检查无用户、凭据、原始 IP，并断言候选处理未调用同步、健康或第三方。
- 生成控制器后只注册本能力；`cargo api-docs` 更新 OpenAPI，路由测试核对注册/文档一致。R6 在 H3 未导出时移除空 `precision-speed` 标签，随 H3 实际操作导出才挂此标签；`precision-speed-community` 保持仅受控，测试断言每个展示标签至少挂一个显式操作，同时更新 API 清单。新 Bruno example 出独立测试 schema、仅绑定 `127.0.0.1`、只加载合成目录、归属及应用开关（至少启用有/无候选、停用、其他应用），独立应用使用低限额供 `429` 覆盖，Rust 使用可控时刻验证窗口边界，退出只清理自己创建的 schema。Bruno 按本项目测试技能做 HTTP 方法、参数、状态、响应头结构和隔离断言；并发/网络替身边界由 Rust 覆盖。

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

显式注入独享回环专库的 `TEST_DATABASE_URL`，从仓库根运行下列命令。运行器只启动候选示例，等待独占 schema 清理并仅保留计数。

```sh
python3 tests/bruno/run.py candidates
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
- 沿用 `createSpeedTest` 和既有首页。构建只注入无凭据的 Hub 地址与应用键 `VITE_PRECISION_SPEED_HUB_ORIGIN`、`VITE_PRECISION_SPEED_HUB_APP`，详见本批更新的 `src/platform/speed-test/README.md`。候选请求在用户开始且已配置、非离线时发一次，与节点传输分开取消。按固定协议校验 JSON、响应大小、三条同源 HTTPS URL、顺序、下载字节与实收回执。候选仅供本轮，HTTP 或协议失败提示重试。候选请求和节点探测均省略用户标识、IP、Wi-Fi 标识和授权令牌。
- 用现有轮次封存、假时钟及微信任务替身验证：正常 ≤3 条共享 1.2 秒、弱网 ≤2 条且至多 2 秒，最快有效者胜出，同耗时用 Hub 顺序；慢首选/全失败、超时/重复点击、不授权/允许且不弹定位、失败后重试均有断言。对批准的传输口径测试同节点双向、有界时长和并发、发起前的字节预算、精确回执和实际长度、短窗口、部分失败及十进制 Mbps；取消/断网/切网/退后台清理临时文件，迟到任务既不产生读数也不保留临时文件，重试重新取候选。浏览首次进入零请求、连接确认不闪动、前台切页保留轮次；回归既有历史、单位、网络详情；不新增历史持久化/API。

```sh
node --test tests/speed-test*/*.test.ts tests/network-info/*.test.ts tests/history/*.test.ts tests/speed-units/*.test.ts
pnpm typecheck
pnpm spec
pnpm exec eslint src/features/speed-test src/platform/speed-test src/platform/wechat/speed-test-runtime.ts src/platform/wechat/network.ts src/pages/index/index.vue tests/speed-test tests/speed-test-http tests/speed-test-home tests/network-info/wechat-network.test.ts
VITE_PRECISION_SPEED_HUB_ORIGIN='' VITE_PRECISION_SPEED_HUB_APP='' VITE_PRECISION_SPEED_TEST_MANIFEST='' VITE_PRECISION_SPEED_TEST_EGRESS='' VITE_PRECISION_SPEED_TEST_QUALIFICATION='' VITE_PRECISION_NETWORK_INFO_PUBLIC_IP='' pnpm build --outDir .tmp/precision-speed-disabled
VITE_PRECISION_SPEED_HUB_ORIGIN='https://hub.example.invalid' VITE_PRECISION_SPEED_HUB_APP='precision-speed' VITE_PRECISION_SPEED_TEST_MANIFEST='' VITE_PRECISION_SPEED_TEST_EGRESS='' VITE_PRECISION_SPEED_TEST_QUALIFICATION='' VITE_PRECISION_NETWORK_INFO_PUBLIC_IP='' pnpm build --outDir .tmp/precision-speed-fixture
git diff --check
```

第二次构建只检查注入和产物，不启动网络；运行态通过 `tests/speed-test-home/release-runtime.test.ts` 编译入口并注入请求、文件、时钟与连接替身，需断言精确请求序列、合法端点、不泄露、未验收清单不启用。不以旧验收页记录的测试数或旧 lint 失败代替本批结果。

### V0 — 两端受控集成（任务 5.2–5.3 的代码证据）

协调者或隔离验证 worker：只读两端代码，允许工件 `target/bruno/`、客户端 `.tmp/` 和运行者独享临时资源；禁止写跟踪文件、共享配置、微信后台及真实服务。按[目录更新与回退](../../../docs/wiki/precision-speed.md#目录更新与回退已退役)在独占库演练，复跑 H3 Bruno 与 C1 发布接线和构建。隔离工作区中通过 C1 微信请求替身只把候选请求映射到真实回环 Hub，完整消费其状态、响应头和原始 JSON 字节；保持节点探测、下载和上传为受控替身。用同一回环合同核对 OpenAPI 的字段、空值、顺序、重试及状态映射，不把样例 JSON、宿主替身或回环延迟写成生产证据。运行（Hub 根；数据库显式隔离）：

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

1. 在有境内 Hub、可信入口和日志权限后部署 H1 核准的 XDB 数据对，核验双栈生效、离线降级和回退。运营方书面许可明确节点所属中国大陆、免费使用范围、具体端点和协议、并发、频率及流量上限。微信管理员核对节点备案、TLS、证书和端口，配置目标 AppID 的 `request` 合法域名，覆盖 Hub 及三个测量入口。真机保持域名和 TLS 校验开启。
2. 有权限人员用批准的试验构建和发布手册，先在真实体验版做小样本：探测正确响应、两个受限下载大小及受限上传字节回执（文件协议按批准后的格式），核对 302、字节和超时停止；协议/域名/端口/返回不符不准入。再按批准档位作真机完整一轮，客户端和节点证据要能对应：同一站点、Hub 仅接候选、有效字节、窗口、耗时、用户取消/断网/切网/进入后台、迟到数据和临时文件回收。记录两端 iOS/Android、微信及基础库、renderer、Wi-Fi/蜂窝、实际运营商、出口归属/回退及覆盖范围；测试尾量与后续零新增负载，不在记录中带真实 AppID、原始出口、凭据。单设备小样是可行性，不是发布批准。
3. 只在境内隔离预发布、获准容量内评估 P95（Hub 处理初始目标 50 ms），用受控快照做负载，不把压力送至第三方。以独立窗口日志的请求完成事件核对 P95/样本数、降级原因、状态分布及缺失日志；真机逐轮记录点击至选中、有效候选比例和完整成功率，列分母、失败阶段、覆盖设备/运营商/档位。演练按节点停用、目录回退、GitHub 不可达/数据缺失及所有节点退出后 `503`，不让过期/撤销节点恢复。由协调者对照 V0、实际覆盖和发布政策签收，再启用，最后归档；未覆盖不得宣称可用。

V1 工件校验与诊断只在已批准环境运行。`XDB_DIR` 使用 H1 手册中的验收目录，`V1_*` 日志和文件使用授权运行者的私有脱敏产物。构建时注入签收的 Hub 地址，核对三个节点接口都属于微信 `request` 类别。

```sh
(cd "$XDB_DIR" && shasum -a 256 -c SHA256SUMS)
cargo loco --environment production scheduler --config config/scheduler.yaml --list
openspec validate --all --strict --no-interactive
```

```sh
VITE_PRECISION_SPEED_HUB_ORIGIN="${APPROVED_TRIAL_HUB_ORIGIN:?}" VITE_PRECISION_SPEED_HUB_APP='precision-speed' VITE_PRECISION_SPEED_TEST_MANIFEST='' VITE_PRECISION_SPEED_TEST_EGRESS='' VITE_PRECISION_SPEED_TEST_QUALIFICATION='' VITE_PRECISION_NETWORK_INFO_PUBLIC_IP='' pnpm build --outDir .tmp/precision-speed-trial
```

```sh
jq -s '[.[] | select(.fields.message == "http_request_completed" and .span.route == "/api/v1/apps/{app}/precision-speed/speed-tests/candidates") | .fields.duration_ms] | sort | if length == 0 then error("no samples") else {samples:length,p95_ms:.[((length * 0.95 | ceil) - 1)]} end' "${V1_HUB_LOG:?}"
```

P95 命令针对 H3 输出的 JSON 完成事件；在正式测量前用隔离日志验证字段和筛选（若采集器包装不同，先导出为同一形状），不使用其他路由或包含节点流量的样本。境内受控样本命令如下，仅在隔离预发布 Hub 主机，确认 15150 是专用回环入口、`precision-speed` 已装合成快照、健康和同步均未开启外部网络、窗口内无其他候选请求后执行。示例上限是 100 次、并发 2；需先经环境负责人批准，且不得改成公网地址。它只测处理时延，不代表容量上限或手机体验。

```sh
seq 100 | xargs -P 2 -I '{}' curl --silent --show-error --noproxy '*' --max-time 5 \
  -H 'x-request-id: precision-speed-load-{}' -o /dev/null -w '%{http_code}\n' \
  'http://127.0.0.1:15150/api/v1/apps/precision-speed/speed-tests/candidates?network_type=wifi&use_ip_hint=false' | sort | uniq -c
```

核对状态数与日志样本数均为 100；不足、超时或 `429` 均保留结果并单独解释，不能当成 100 次成功样本。另用启用归属的合成可信入口场景复测处理时延，境内真实入口取证单列。体验版上传和域名审核由有权限人按客户端手册完成；入口、协议和抓取位置未授权前没有可执行的真机命令。真机操作以步骤 1–3 的逐节点矩阵为验收，不以构建成功代替。

## 定时同步与域名提醒：增补派发

以下增补以 `dev@f024ee4` 为已合入基线。前述 H1–H3、C0–C1 和 V0 是历史派发，不应重派；旧任务状态保留。双仓按统一契约直接替换，历史卡片不得用来保留过渡兼容代码、旧 DTO 别名、双后端开关、旧云适配或任何 CloudBase 回退。`precision_speed_sync` 已有默认关闭开关、固定 SHA 拉取和短事务比较发布序号；调度仅有健康作业。平台通知只有会话清理与试投，尚不能直接发送新增域名事件。本批规划没有上游依赖，不重新运行现有代码或真实服务；实施全部可用合成 CSV、回环响应和隔离存储/渠道替身推进。保留 5 个独立可验收的实施工作包（新增任务 6.1–6.5），不计入历史 6 条提交口径：

| 工作包 | 派发依赖和写边界 | 交接验收 |
| --- | --- | --- |
| D1 归集与分类（6.1） | 可先派；只写目录内新增归集模块、其 `mod.rs` 注册和专属合成夹具/单测。客户端和微信只读，不改准入、候选或 CSV 解析 | 交付规范键及保留显式端口形态的节点用途投影；三接口逐条确认，隐式端口与显式 `:443` 的变更可在诊断核对而不重报 |
| D2 事务与认领（6.2） | D1 键契约确定即可用替身开发，验收接 D1；只写目录模型/联网发布接口、专属持久化、必要实体/迁移注册和隔离数据库测试。共享 `migration/src/lib.rs`、`src/models/mod.rs` 等注册点另取窗口；不写上游调度或通知模块 | 失败与竞态零副作用；成功、已见、待发原子；认领持久化，重启/回退/快照淘汰不重报且审计可查 |
| D3 作业与单飞（6.3） | 可与 D1/D2 并行；只写 `src/tasks/precision_speed_sync.rs` 的单飞/作业门、专属测试、`config/scheduler.yaml` 本作业条目和必要同步开关/槽位配置。共享 `src/platform/settings.rs` 或环境配置若要改，由协调者授权；不碰 `Catalog::switch` 或通知 | `cargo loco scheduler --config config/scheduler.yaml --list` 加受控时钟/双触发验证 UTC 与单飞；不用真实 scheduler 或第三方证据 |
| D4 通知窄接口（6.4） | 由主编排确认契约，平台副编排交共享写窗后才正式接线；平台工位独占 `src/platform/notifications/` 的固定事件、路由、模板和测试，以及确需的通知配置/运维文档接缝。此前可做类型契约和替身，不改平台路径；不改目录侧持久认领或重写渠道 | 旧会话清理/固定试投不变；默认关闭不读秘密；新事件复用有界派发，逐路拒绝、限速或未知可区分，不接自由字符串或回落目标 |
| D5 端到端接线与演练（6.5） | D1–D3 合入后可用替身验收；真实通知接口接线须等 D4 合入及共享写窗交接；不阻塞替身闭环。仅在 D2/D3 已移交的目录与任务接缝、专属测试和相应目录文档/Wiki 使用页与状态页内修改；Wiki/通知文档栏位和平台设置由主编排另分配，不覆盖已有整理 | 受控闭环：成功目录 → 待发 → 单批识别 → 渠道替身/未知回执 → 不重发，失败或停用仍读有效快照；列出启用前置、停用恢复和独立告警诊断 |

D1/D2/D3 均不等微信调查或平台通知写窗；无上游实现依赖，内部交接按表安排。D4/D5 不改客户端、微信设置、OpenAPI 或 Bruno；如平台合同需同步，由协调者另行授权，而不创建并列描述同一事件的变更。任何批次不得启用真实任务或发送真实通知；生产启用需另授权并验证出站边界、受控告警目标、独立监控和回退。可选的微信合法域名自动读取及匹配调查不进实施关键路径。

**原 V1 门不变且仍未勾选。** 任务 1.1–1.2、4.3、5.1–5.3 仍须按前述 V1 签收运营方免费授权及协议/额度、目标 AppID 合法域名/ICP/TLS 与双端真机，完成境内部署入口、真实覆盖、性能/成功率、回退及发布验证；4.1–4.2 客户端实施仍按原任务保留状态。目录出现主机或告警成功均不算上述证据。

## Open Inputs

- **待验收：** H1、H2、H3 与 C1 已有实现，受控 V0 已有证据。V1 节点许可、真实链路、真机和发布覆盖仍待签；不要重派已完成的基础实现。
- **实施验收缺口：** 反代需要真实 socket 来源和覆盖入站头的证据。证据齐备前使用通用候选，不将测试替身的归属结果当作境内部署验收。
- **实际外部输入：** 经核验许可、版本、散列及兼容性的免费 IPv4/IPv6 XDB 部署构件；境内 Hub、测试/预发布的网络入口权限及真实日志/网关证据；节点运营方免费书面许可及批准端点/额度/协议（尚无本功能已签收节点）；目标 AppID 的管理员/体验权限、各类合法域名容量及 ICP/TLS 审核；iOS/Android 真机和获准网络覆盖。源码里的 AppID、既有构建入口、候选公开快照和体验试验说明不能替代这些外部证据。
