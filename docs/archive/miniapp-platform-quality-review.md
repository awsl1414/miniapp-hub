# F1 后全仓质量审查与 1.0 前重写方案

历史验收记录。下文的源码行号、测试计数和未交付判断只适用于冻结基线。现行计划见[通用能力路线图](../miniapp-platform-roadmap.md)和[精准测速需求与迁移路线](../miniapps/precision-speed/README.md)。

## 基线与结论

冻结基线为 `dev` 的 `1c712abfa2b02945cea7a4f6c2bc86704e018f25`（F1 合入）。汇总开始时 `HEAD`、`dev`、协调者的 `baseline.sha` 以及风格、逻辑、架构、兼容、验证五份报告和架构 CLI 补证均一致。本文是重写计划，不是生产签收；不改实现、规格、配置、数据或外部客户端。行号均指冻结树，专项证据索引见文末。

**先收敛配置、测试保护和授权边界。M1 正式接线前必须解决 F1 封存物的引用与回收；P3 正式接线前必须解决会话撤销与资料事务的顺序。K2/W1/S1 不以标准 CLI、空调度器或注入夹具作为可信运行入口。** 已有协议、持久化等准备片段可保留，但不能原样接入旧共享接口。未发现证实的 P0；下表共 **27 项**，25 项已证实、1 项部分证实（仓内外部依赖有证据，真实调用未验）、1 项待验证。P1 包含下一批合入或启用门槛，不代表已经发生生产数据丢失、越权或泄露。

### 覆盖矩阵

主责是该范围的复核责任，不表示每个测试断言、依赖或环境组合都已穷尽。`git ls-files` 410 项；`cargo metadata --offline --locked --no-deps --format-version 1` 确认 `miniapp-hub`（库、正常 CLI、OpenAPI 导出、5 个示例、8 个集成测试目标）及 `migration`（库），Rust 2024、无自定义包特性。Loco 1.3.1 启用 `cli/with-db/cache_inmem/worker/db-postgres/compression/generators`，开发另加 `testing-core`；关键锁版为 SeaORM 2.0.4、SQLx 0.9.1、Axum 0.8.9、utoipa 6.0.0、turbojpeg 1.5.1/sys 1.2.0、ip2region Git `d003e9e`。原生验证为 Darwin arm64、Rust/Cargo 1.100.0、PG 18.7 授权回环专库及独占 schema、TurboJPEG vendor/static。

| 跟踪范围 | 主责 / 复核 | 已覆盖入口、状态及生成边界 | 剩余验收责任 |
| --- | --- | --- | --- |
| `src/` 147：app/bin/lib、controller/DTO/openapi、middleware/telemetry | 架构 / 风格、验证 | Hooks/CLI/路由顺序、错误/头、日志、导出；探针、默认/启用/受控三种装配区分 | R0/R1/R6 验实际运行组合；日志接收端与真实网关另验 |
| `src/platform`、`src/integrations`、`src/tasks`、`workers/initializers/mailers/fixtures` | 逻辑 / 架构、验证、兼容 | 登录/登记/会话撤销清理，A1 取票，A2 GET/POST、K1 收件，T1/P1 行权，F1 上传/净化/封存/删除；任务依赖、无注册 worker 和空调度；空模板无运行责任 | R2–R5 补锁定序、断链/RPC 结果不明、真实作业驱动及停用保留 |
| `src/miniapps` | 逻辑 / 兼容、架构 | 社区受控文字、回复、举报、下架/重提/回执；H1 双栈、H2 目录发布/回退/准入；H3/B2–B4 非冻结树交付 | R7/R10 补社区实装与状态边界、测速端到端及真机资格 |
| `src/models`、`migration/` 19、`scripts/` 1 | 逻辑 / 验证 | 35 模型项、17 注册迁移的约束、事务/状态/留存、回滚源码；SeaORM 实体抽核，P1/K1/F1 参数化 SQL；仅空卷运行 PG 引导 | R0 归档副本全量再生成与迁移往返核对；各域负责人验证非空升级与恢复。不访问实际库存 |
| `tests/` 148、`examples/` 5 | 验证 / 风格、逻辑 | Rust、内联和回环微信、五示例及 Bruno 全套；核对四张 F1 图片的消费者、格式/尺寸和 XDB 固定双栈 hash | R0/R11 补生成来源、错库闭锁、失败清理和代表性断言缺口；不保证所有分支有用例 |
| `config/` 4、容器/CI、根 manifest/锁、工具链、`.cargo`、环境模板、ignore/worktree | 验证 / 架构、兼容 | 默认 development/test/production 的应用清单为空；显式启用走回环夹具；核锁、生成、Linux 构建步骤、空调度及卷定义 | R0/R8 实跑冻结 Linux 候选；生产所有者核准挂载、容量、外部预算、备份恢复；不查看本机配置值 |
| `docs/` 9、README、`openspec/` 55、项目规则/派生件、跟踪的 MCP 定义 | 兼容 / 架构、验证、风格 | 导出 23 路径/30 操作（含 A2 GET/POST，含受控社区），运行入口与主规格/活动增量对照；Rulesync 缓存冻结校验和生成同步；跟踪的生成源与入口归属 | R6/R9/R11 补语义对账、冷缓存及生成模板；MCP 本机凭据和生产环境排除，R10 只向外部责任人索取脱敏证据 |

### 验证口径与装配实测

- **以验证专项的同 SHA 实测补齐风格、架构和兼容工位未跑的 PG/Bruno。** `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`、`cargo test --workspace --locked`、`cargo build --locked --examples` 均退出 0；Rust 152 通过、1 默认忽略，按手册固定 XDB 双栈文件另用 `--ignored --exact` 复验 1 通过。风格工位无 PG 环境时的 11 条非零不计产品回归；示例连库 guard 的工程缺口仍成立。Bruno 运行 101 次、去重 99 个请求全部通过、无跳过（A2/会话重复两条 smoke），164 个 `tests`、103 个 `assert`；五例都跑，社区各跑文字/维护，使用显式回环、`--noproxy --bail`，报告只保留脱敏计数。OpenSpec strict 9 项，Rulesync `install --frozen`（已有缓存）、`doctor --strict`、`generate --check` 通过；Loco task 生成器仅在归档副本实跑。逻辑专项另有 124 条定向 Rust 通过及真实迁移上的 SQL/MVCC 探针，不能与整仓数相加或当作 HTTP 竞态实测。
- **标准 `start` 与 `routes/task` 不等价。** CLI 补证在一次性授权库先 `db migrate`：`routes` 列出 A2 和 F1 上传、不列社区，`task` 列出四个任务；两个命令均不建应用绑定；标准 `start` 执行 `before_run`，应用表从 0 到 1，readiness 200、A2 合成 GET challenge 200 逐字节回显，换未知应用 404，SIGTERM 退出 0。未用这次实测证明 POST 消费、微信真实权限或社区接通。源码为 Loco `cli.rs:804–847,859–886`、`boot.rs:426–470,492–517,599–600` 与 `src/app.rs:66–78,100–123`。
- **F1 普通 CLI 真能做 Local 回收，K1 普通 CLI 不能作为可信驱动。** F1 经 `after_context`：禁用或启用无合法根返回 1，记录/文件不动；配置绝对独占根后，合成已释放槽的已知 staging 代次 `confirmed=1 needs_recheck=0 failed=0`，设置 `deleted_at`、清除 `reap_at` 和租约，只删除配置根的目标，兄弟根同相对路径和根内无 DB 记录的哨兵文件均不变；重跑 `confirmed=0`。不证明封存孤儿、未确认写、共享挂载、符号链接或掉电安全。K1 合法 `read`、`clean` 均返回 1，源码证明普通路径没有夹具插入的 `JobBinding`，不是迁移或动作语法失败。原正例在 `tests/fixtures/miniapp_customer_service_k1/wire_cases.rs:186–219` 手动跑 Hook 并注入绑定；K2/W1 正向逐次授权与 S1 可信生产者及实际出站均缺生产等效驱动证据。
- **生产配置原生启动不等于 Linux 或真实启用。** 验证专项在空隔离 schema 以生产形态配置启动，探针 200、正常关停，调度器列表为空；没有 Linux/容器运行时、CI 远端执行、部署拓扑、真实微信/CloudBase、真实库存、全量生成实体反向比对、备份恢复或长跑/断电证据。各缺口分配给下列卡；没有批准不得用真实服务补证。

## 去重后的问题与验收索引

「证实」可指确定的源码/协议路径或实测，不能把静态状态机推论当作已复现的完整调用。所有行的目标和验收由最后一列的卡负责。

| ID · 严重性 · 状态（专项编号） | 冻结证据、触发、影响和受影响调用方/数据 | 唯一处置与交接验收 |
| --- | --- | --- |
| Q01 · P1 · 证实（V01） | `src/bin/main.rs:5–7` 直交 Loco；`config/production.yaml:11,32–45` 渲染秘密，锁版 `cli.rs:781–805,903–907` 的 `doctor --config` 输出 `config/mod.rs:289–294` 整份 YAML。回环合成密码命中内存检查，未保存原值。影响诊断自动化/人工报告，未证实历史生产泄露。 | R0：在加载配置前限制全量输出命令面，只留白名单诊断；同切镜像、手册及确认的脚本。用合成密码/URI 断言 stdout/stderr；历史使用由运维核查。 |
| Q02 · P1 · 证实（V02、STYLE-03、V05 隔离部分） | `tests/common/mod.rs:3–10` 主动截断；`tests/models/mod.rs:15–25` 等仅查 URL 非空，`config/test.yaml:28–38` 有回退且自动迁移。`examples/bruno_sessions.rs:71–122` 仅校验同名库、不校验回环；P1 fixture 亦缺回环保护且失败可能不清理。两个工作树内 `serial` 不互斥，有权限的误连可写错库。未对远端试验。 | R0：测试及五示例用唯一显式回环目标/角色/schema guard，执行 DDL/DML 前验证；错库拒绝、两并行 schema、迁移失败/TERM/强杀残留治理及保护记录不变。 |
| Q03 · P1 · 证实（L01） | `storage/sealing.rs:340–374,388–460,515–520` 封存设 `reap_at=NULL`；`sealing/reap.rs:41–54` 只扫到期非空；现在 `complete` 消费者是测试/示例，未来 M1/P2/B3 封存成功后失去响应或域写回失败即可能持久孤儿。真实迁移 SQL 显示过期封存一行、回收候选零，显式 retire 后才有候选。未证明已有生产孤儿。 | R3：持久 `unbound` 到期、同事务绑定/释放、精确代次授权；测丢 ACK、域回滚、争抢、已绑定不误删，盘点旧盘/库后才迁移。 |
| Q04 · P1 · 证实（L02） | `models/miniapp_privacy.rs:121–139`、`platform/users/profile.rs:78–93`、`miniapps/precision_speed/community/workflow.rs:405–439` 的提交前重验用普通 SELECT，未与撤销 UPDATE 互斥；两连接 PG 证明可先撤销后提交业务。现有社区测试只覆盖审核中、最终重验前的撤销。影响同意/撤回/擦除、资料和社区计数/回执，并非已证明生产越权。 | R2：提交型授权共享短事务行锁；真实 P1 PATCH 与社区双连接栅栏测两种合法顺序、撤销先成功不落库；P3/P2 复用。 |
| Q05 · P1 · 证实（C05、ARCH-01、STYLE-07 配置部分） | `platform/auth/mod.rs:45–101,134–252`、`callback/dispatch.rs:93–173`、`platform/{customer_service/mod.rs,content_safety/text.rs,users/privacy.rs,storage/mod.rs}` 各自解析，未识别顶层键静默当关闭，后置失败还可能发生在应用登记提交后。配置事实重复但不是 alias。影响所有应用、部署及夹具；一天内换绑也不能重建 UUID。 | R1：严格单一配置与先验证后发布，开发/测试/生产模板和调用方一次切换；空/单/双应用、旧错键、依赖未启用、失败无发布、现有 UUID/声明不变。 |
| Q06 · P1（启用门）· 证实（V03） | `Dockerfile:17–24` UID/GID 65532、server-only；`compose.yaml:8–32` 无私有盘，`config/scheduler.yaml` 空，Loco readiness 不查盘。F1 默认关闭合法；只开开关可能把字节落在会随重建消失的容器层。Native Local 回收是另一条已证实路径。 | R8：单实例持久独占根、网关限体/超时、显式回收、有界重试与计数告警；Linux 挂载重建、部分失败、备份/恢复对账均通过后才真启用。 |
| Q07 · P2 · 证实（L03、ARCH-02、CLI 补证） | `customer_service/jobs.rs:28–39,55–75,109–113` 先取一次性可信绑定，再查程序模式及回调；纯 CLI 合法 read/clean 均拒绝；`models/miniapp_customer_service_inboxes.rs:120–158` 拒读到期数据但物理清理需要调用。有状态启用可以收件，停收却关掉 clean；W1/W2 要防同类问题。 | R4：写入/读取/清理分权，独立受信驱动，停收仍能按 app 清理；普通 CLI 仍拒绝。合成真实驱动正向、撤权/过期/跨应用/重领、7 天端点、非到期行不动及无正文输出。 |
| Q08 · P2 · 证实（ARCH-05、STYLE-09 的 Ignore） | `callback/dispatch.rs:29–215` 读配置和 Sessions，`customer_service/mod.rs:34–94` 先改共享表再回读回调启用，持久模型接 `CustomerText`。K1 text 是唯一正式业务消费者，M1/S2 若照抄会加注册顺序耦合。 | R5：不可变 `(AppId, kind)` 单注册表、协议→领域值、显式 `Ignored`，同一 webhook；多应用和消费者、重复注册、确实提交才 ACK、未知/冲突/失败分别断言。 |
| Q09 · P1 · 证实（C01） | 社区 `input.rs:104–155` → `workflow.rs:462–470` → `posts/submission.rs:110–130,151–177`：当前本人 `reviewUnavailable` 原样重审既接受省略也接受 `retryUnchanged:true`，设计第 34 行写明旧客户端。未来富内容易重新解析不同快照。 | R7：同路由严格 `mode` 联合和模式入散列，仅原快照重审；拒绝旧、混合形态。文字 Rust/Bruno 同切，旧回执/进行中动作先结清或按签收策略终止。 |
| Q10 · P1（B2 接线门）· 证实（C02、ARCH-04、L08） | `app.rs:66–109` 不装社区；`Community::controlled` 只有文字夹具和 OpenAPI 测试使用。域 `moderation/text.rs` 的假实现只拿 `Author`，平台 `TextSafety` 用可信 actor/app/场景/期限，P1 已消费。字素数量也不能证明 T1 2500 Unicode 标量以内。不是 B1 默认关闭缺陷。 | R7：仅 T1 端口，启用态走真实 Hooks，保留字段审核规则、额度、拒绝/暂不可用、近期访问与提交栅栏；错应用、标量/字节/字素边界及停用矩阵。 |
| Q11 · P2 · 证实（C03、STYLE-09 社区部分；L 的 pending 备忘） | `dtos/precision_speed_community/input.rs:68–195` 对空图/话题及不支持成绩字段做专门分支，`topics:null` 实拒但 schema 允许；`posts/projection.rs:20–88` 固定空字段，`controller:98–99` 声明待审 202。`persistence.rs:150–214` 只有同步审核三终态写入，`removal.rs:157–203` 只删除/下架；迁移 `m20261129_044515…:18–24` 允许经 SQL/导入产生帖 pending。举报 pending 有真实生产者。 | R7：文本退回严格已交付字段；查清存量后删文本 pending 输入/映射/约束允许值，B3 用真实尝试恢复 202，举报不动。正反 wire schema、旧键/null、SQL 状态和后续迟到断言。 |
| Q12 · P2 · 证实（C04、STYLE-09 资料部分） | `models/miniapp_profile.rs:11–34,58–68` 固定头像 false/none；`platform/users/privacy.rs:119–130`、`dtos/profile_privacy.rs:43–56` 固定 `phone:null`，现有 P1 Bruno 是实际调用方。无占位表数据；社区公开自动昵称是不同业务。 | R9：P1 去占位；P3 单独交付本人副本手机号及普通资料不含完整号，P2 引真实 `avatar` 判别对象。P1 副本/撤回/擦除与晚到、无启用和两个 app 真值齐验，不迁社区昵称。 |
| Q13 · P2 · 证实（L04） | `community/posts/removal.rs:162–189` 当前修订的作者仍不能删除维护下架帖；设计第 36–37 行承诺可删。现有维护 Rust/Bruno 到脱敏，没有下架后的二次删除请求。 | R7：`takenDown` 可到作者 tombstone，保留案件证据；200、过版/`unpublishedOnly` 409、公共不复现、计数与审计不重复。 |
| Q14 · P2 · 证实（L05、L 的回执备忘） | `community/{receipts.rs:95–148,moderation/cases.rs:35–46,89–110,moderation/reports.rs:190–224}` 与迁移 `m20261129_044520…`：已结案件隐身不物理删除，回执读不看 purge_at，到期键仍冲突；JSON result 数据库可接受错形状。影响回放/作者/维护留存，B3 加图扩大残留。 | R7：回执操作与结果类型约束、过期键规则、证据与 tombstone 分开及受信有界清扫；损坏行失败关闭、不重放写，7/30 天、FK 顺序、回收及并发检查。 |
| Q15 · P2 · 证实（L06） | `sealing/reap.rs:22–94` 只删对象并登记，未清槽位、授权摘要、确认代次及目录；Loco `storage/drivers/local.rs:67–70,99–124` 的写删无显式文件/目录同步。这是合同边界，未观察到掉电数据丢失。 | R3/R8：保留不确定写复查，终态清理、目录容量、掉电后缺/坏字节关闭并对账；不把普通成功等同跨 PG/磁盘持久。 |
| Q16 · P2 · 待验证（L07） | `sealing.rs:127–154,192–241,302–365` 先采样再等 session 锁；应用时间与 PG 活性判定可能越授权截止；现无完整复现。90 秒租约、120 秒 grace、单个 I/O 预算和 HTTP 60 秒用途不同。 | R3：双连接锁定 session 后跨等号、时钟偏差与迟到 finish 复现；确定以取得所有必需锁后、持久条件写采样为准，未确认结果可对账。 |
| Q17 · P2 · 证实（STYLE-01/02、ARCH-03） | `private_file_limits.rs:47–65` 的外层社区 408 绕开社区 no-store 层；`openapi.rs:191–302` 路径/标签猜响应，未分页 GET 声明游标错误、所有登录 503 声明 Retry-After，Grant 6144 解析预算不是协议长度 43。生成一致并未检测语义。 | R6：操作显式元数据、在 timeout 外统一应用响应策略；实际 408、条件头、43 长度、NoQuery、204/HEAD/405/未知路径以及默认/启用矩阵，修 OpenSpec/导出/Bruno。 |
| Q18 · P2 · 证实（STYLE-04/05、ARCH-06） | `middleware/api_errors.rs:7–66` import 社区 503 extension，Bearer/限流头重复；会话、P1、社区各解析 JSON，P1 的 Axum 接受 `+json`，其余要求单一 `application/json`。F1 平台还拼 URL、消费 HTTP 头；社区域依赖 DTO。 | R6：共享安全错误投影和严格 JSON 两阶段读取、typed actor/访客、平台返回字节元信息由 HTTP 渲染；保留语法优先、协议头、A2 body 和真正错误差异。 |
| Q19 · P3 · 证实（STYLE-06/07） | `private_files/form.rs:134–152` 与 `storage/images/decode.rs:14–23` 重复格式表；微信三端点各建同策略客户端/限体读取；版本/分页预算、SecretRef、单位分散，但端点期限、失败和 P1 最大减一各有语义。 | R1/R3/R6 对应所有权各自收敛，测试 MIME 声明不代替净化、同协议 builder 不共享重试、非 ASCII byte 限、分页与版本边界。 |
| Q20 · P2 · 证实（V04/V05 执行部分） | `.github/workflows/ci.yaml:3–6,41–70` 编译/链接/`--help`，未跑镜像服务；Bruno 手册遗漏 A2、F1 依赖未入仓 wrapper，报告可能含合成 grant。 | R0/R8：统一 runner 及脱敏摘要；Linux 候选真正启动/停服、空卷/保留卷及 DB 故障，保留静态链接检查、全套业务与结构验证。 |
| Q21 · P2 · 证实（C07、ARCH-07、V06 文档部分） | `docs/{architecture.md,api/README.md,miniapp-platform-roadmap.md}` 仍以旧会话范围叙述，派发残留未合入首批和虚构 `/wechat-callback` 计划路径；主规格只有会话/A1/A2，已验 T1/P1/K1/F1 与未完成项混在活动变更。 | R9：按交付证据同步及归档，计划拆增量；真实路由/受控/未实现分别列，规则只改源，严格验证 9 项之外按实际操作逐条校对。 |
| Q22 · P3 · 证实（L09） | `models/precision_speed_catalogs.rs:157–173,202–224`、`catalog/types.rs:312–330` 的候选读暴露所有目录节点及另一个 eligible 集合；无 H3 HTTP 消费者，不能报已泄露。 | R10：H3 只接获准、健康且同版本的候选投影；空候选不回退旧源；撤销/过期/回滚/XDB 降级仍不披露未准入 URL。 |
| Q23 · P1（外部切换门）· 部分证实（C06、ARCH-07 外部备忘） | `add-precision-speed-community/{design,dispatch-plan,tasks}.md` 所列 20 个旧 RPC 和 `docs/miniapps/precision-speed/{remaining-scenarios,dispatch-plan}.md` 的 CloudBase 身份/排行、测速旧清单/UAPI 有仓内证据；无当前外仓 SHA、装机/流量、库存或归属证明。 | R10：由外部负责人提供脱敏证据、同 app 的主体证明、按能力单写切换、未知动作在原后端结清；禁止把旧 HMAC/昵称当 Hub ID 或新增兼容代理。 |
| Q24 · P3 · 证实的保留项（C08） | Loco fallback 在非生产缺项可默认开启；项目 `config/*.yaml` 显式关 HTML fallback，F1 `integrations/storage/local.rs:121–145` 的静态资源根防护是另一回事。`app.rs:42–45` BUILD_SHA/GITHUB_SHA/dev 是构建标签，不是旧客户端协议。 | R11：前两项保留，校验 JSON 404/HEAD/独占根；标签仅在外部构建消费者确认后一次切 BUILD_SHA + 本机 dev。 |
| Q25 · P3 · 证实（STYLE-08/10、ARCH-07 清理部分） | `dtos/common.rs:9–37` Page、空 `controllers/admin` 无仓内消费者；公开 Rust 符号要区分 examples/集成测试真实引用，schema-only `UploadMultipart` 有导出消费者。`users/profile.rs:36–49` 预算从初锁后开始；`telemetry/tracing.rs:154–159` 关闭结果丢弃。 | R11：消费清点后删除死模板与 `loco-tool`，收窄可见性；注释记理由，脱敏诊断不延长退出；保护生成挂钩及真实 schema/测试。 |
| Q26 · P3 · 证实（V06 资产部分） | F1 四张图片由 `storage/images/tests.rs:8–12`、F1 Rust/Bruno 消费；冻结树无生成来源/配方。确认用途与字节不等于证明来源纯合成。XDB 已由锁定哈希复验。 | R11：固定合成来源、编码参数、散列和用途；若无法证明来源，换可再生合成等效件并保留边界断言，不用用户照片。 |
| Q27 · P3 · 证实（L 的凭证/默认预算备忘） | `auth/mod.rs:117–118,173–228,384–408` 每进程仅一次有效 `BOOT_GENERATION=1`；`access_token.rs:210–257,420–442` 热重绑/None 淘汰只有内部测试。实际刷新、拒票、短 TTL 和暂态旧租约回退仍可达。会话空/全禁用也先要求兑换预算。 | R1：去未接热重绑，绑定实例/lease 身份保留；默认关闭先判断能力，再验证所需预算；冷启、两 app、重启轮换、明确拒票/未知不盲重发。 |

## 唯一目标与切换原则

- **装配与依赖。** Loco Hooks 保留；`app` 只解析一次严格 `settings.platform`（标准 Loco 字段不迁），`apps` 以公开键声明稳定内部 ID、微信 AppID、登录秘密引用和 `capabilities`。回调 token、AES key 与 AppSecret 独立；预算、私有根、遥测是进程配置，部署引用一次离线迁移，无旧键解析。配置/依赖/实现可构造性在绑定和隐私公告发布之前验证；绑定与公告失败不得留下半发布。按 `AppId` 给 auth、微信票据与各域注入窄依赖；启用/资格、凭证、主体授权不能互相代替。HTTP/worker 运行态、纯 DB 维护、F1 独占根回收、可信单次作业分开。只要配置现有平台能力，新小程序不改 Rust；新业务域才注册自己的路由/契约、模型/迁移、测试。新微信能力只交显式端口、事件和自身状态；不改其他小程序、不拆新 crate 或泛型审核/仓储层。
- **数据与授权。** 控制器做解析和投影、模型执行 SQL/约束，业务编排归平台能力或小程序域；适配器不查 Sessions/YAML/其他域。变更业务的短事务统一顺序：应用（需要公告/策略时）→主体（需要时）→当前会话共享锁→域资源/维护角色；若某路径不使用上游锁只跳过、不逆序。F1 短事务现有槽→会话次序需同批重排及验并发，撤销只更新会话；网络、净化和磁盘 I/O 不跨锁。最终条件写按 PG 实际时间判失效，单调 `Instant` 只做过程预算。发送前持久单次意图、确认提交后出站、按同应用和尝试回写；本地授权失效先提交不再开送，已提交开送点的外部结果不可撤回，但不能复活本地绑定。未知只读回/对账，只有端点合同允许且明确未送达才按定额重领。
- **私有文件。** `complete` 只产不可变、到期可扫的 `unbound` 净化代次；凭短期带目的授权可读未到期审核候选，不公开且不延长堆积窗口。`bind_in(tx)` / `release_in(tx)` 与域所有权、同应用/主体/用途/精确代次一体提交，区分有期限的审核证据和长期生效引用，失效即拒绝新读，释放后回收。Local 单根单实例，不用公开源图或旧 staging 存储回退，不承诺跨 PG 和文件系统原子恢复；恢复先按摘要/代次对账，缺失关闭。W2 按父记录授权即时净化交付，不建 F1 上传槽或长久副本。
- **公开合同。** HTTP 模块拥有路由、DTO、操作元数据及缓存策略，导出只聚合，确定性且无 DB；不用 URI 字符串推测权限、超时、错误和头。HTTP 最外层策略覆盖 timeout，日志只观察且脱敏；共享封闭的公开错误分类、Bearer/Retry-After，通用 5xx 不透出内部错。普通 JSON 统一单头 `application/json`（有效参数可用，不接受重复或 `+json`；确认实际消费者再同切），先语法后无损严格解析，字节/字素/标量由边界分别验证，不能用 `Value` 吞重复键。必鉴权只产 Actor，公开访客允许降级的范围保持现有合同，不把库故障当访客。A2 安全 JSON 的 GET/POST、SHA-1/AES、辅助字段、原样回显/ACK 和响应预算有独立协议所有权；F1 multipart 的 grant 优先、限体、缺省 Content-Length、HEAD 无体也非历史兼容。
- **社区和本人资料。** 原重提资源只认 `{mode:"retryUnchanged",expectedRevision}` 或 `{mode:"revise",expectedRevision,...已交付编辑字段}`；当前作者的不可用快照可重审、被拒须改被拒字段。文本只发布真实字段，不接收空富字段；B2 交真实 `topics`/非负 `remainingTopicCount`，B3 才有持久媒体待审和 202，B4 才有成绩附件。作者删除下架帖后的 tombstone 与案件证据分开；旧操作起点超出窗口不可再执行，回执只在 30 天保留内可重放且受当前权限；到期后经有界清理释放键，只接受具备新开始标记的独立动作。P1 只投影已交付字段；P3 绑定后本人副本才有 `phone`，普通资料不回完整号码；P2 `avatar` 以 `status` 区分 none/pending/active，活动和候选不能互相遮蔽当前授权状态。声明整项停用之前必须有独立行权处置；保留旧声明记录允许同用途本人撤回的规则。
- **不可按关键词删。** 保留 A1 `force_refresh:false`、未过期且未被拒的同应用旧 lease 暂态回退、真实无效/拥塞/超时/未知；K1 非文本解析不等于已注册，K2 只有经核准的原收件证据才有回复资格；S2 仅精确可靠 ID，不用近邻模板/时点猜配。保留 PG `40001/40P01` 整个短事务重试、导入/解码失败关闭、F1 不确定代次读回、目录回退对最新政策及 XDB 双栈互相匹配的检查。对 编码/协议数值、能力预算和产品限额分类归属，真实同义才共享；注释说明不变量和适用前提。移除死分支前查构造器、导入、配置和使用方，不用 `unreachable!` 代替持久边界检查。
- **存量切换。** 未知库存不等于空库。实现前由有权负责人只读汇总 app/主体/状态/引用/期限、旧回执与物理对象，核查旧 demo、配置客户端和 CloudBase 调度。确认全可丢弃的隔离库可重建；已应用共享迁移用一次前向事务/再校验，不改已运行迁移、不留双 schema/双写/旧 envelope/旧 bearer。真实停写窗先结清旧请求，再用一次搬迁或获批保留/销毁策略，核对数量/归属/删除义务；失败停在关闭状态，恢复用完整旧版本与约定库存，不跨后端补发未知动作。

### 实施前必须补齐的事实

| 缺口 | 谁补、怎么补 | 未补时禁止的结论或操作 |
| --- | --- | --- |
| 真实配置、旧键/媒体类型/构建变量/Rust 调用方 | 部署与 API owner 提供脱敏字段名、使用点和受影响版本；R0/R1/R6/R11 用合成负对照校验。查历史 `doctor --config` 仅由安全/运维所有者在授权范围进行，若发现真实输出另按凭据事件处置。 | 不宣称已泄露或无人使用；未签调用方不切输入或删外部入口。 |
| 存量数据库与文件 | 各域 owner 加部署 owner：仅取按 app/状态的计数、孤儿/引用匹配、留存政策和备份恢复结果。F1 分类待绑定、证明有域引用和无法证明三类；第三类隔离不公开、不按上传窗盲删，对账后明确迁移或清理。社区盘点 pending、旧 mode 回执、案件引用，旧动作按明确结果结清后才换约束。P1 保留仍有效的同意/擦除记录；K1 停收之前验证独立清理，不延长期限。 | 未知库存不删 migration/表/私有根，不静默发布 pending，不把旧回执当新 mode；不把停用等同于行权或物理删除。 |
| 精确定序和持久性 | R2 双连接实际路由补最终重验之后窗口；R3 锁过期等号、撤销、时钟偏差、丢 ACK、重启及坏字节；R8 固定 Linux SHA、UID/GID、同一挂载重建、备份恢复与限体/超时；按代表性数量验证保留索引、积压和增长。 | Q16 仍只候选；现有 SQL、原生 Local 或探针不能签实网关、断电或多副本。 |
| 真实消费者、回执和额度 | K2/W1/S1 作业 owner 提供能启动、授权、撤销的驱动证据；微信应用 owner 后续经批准核对订阅可靠 ID、审核可拉取/回调明细、手机号资格费用、客服回复/反馈权限、配额和单点生产者。外部 owner 提供 CloudBase/两平台版本、开关和权威库存。 | 正向只在 fixture 的功能不能签生产；不得拿真实凭据执行本轮审查、猜不到的 ID 不关联、部署未签默认关闭。 |
| 再生成、依赖和测试深度 | 验证/R11 在隔离归档副本复做 SeaORM 实体和 Loco controller/model/task 模板，验证 Rulesync 冷缓存可恢复；有 F1 来源记录才保留原件，缺失则合成等效替换。逐项对应实际约束和测试正反结果，外部依赖弃用检查只按锁定用法及一手协议签收。 | 不将生成一致、CI 编译、覆盖计数或无 lint 告警当作完整语义/弃用证明。 |

## 重写卡、并行和合入顺序

这些是待协调者签收的建议卡；每卡展开精确白名单、签定最新 `dev` SHA。每次只有一个共享窗口（app/config、模块注册、迁移序号、HTTP/OpenAPI、任务、测试注册、依赖）；可并行写专属模块/草拟场景，不同时改共享文件或重置已有工位。每卡先核 OpenSpec，客户可观察改动先有提案/设计/规格增量/场景/任务；实现同批 `cargo api-docs`、真实路由集差和响应断言、Rust 与受影响 Bruno，验证后同步主规格/归档已交付部分。内部 job 无公开 HTTP 则标注 OpenAPI/Bruno 不适用；微信共用回调变化仍验其 OpenAPI/wire，不另造路由。公共关卡：fmt、Clippy all-targets、OpenAPI check、workspace Rust、OpenSpec strict、`git diff --check`；规则另 `rulesync doctor --strict` 和 `generate --check`。全仓 DB 套件同一时间由一个验证负责人在已批准专库运行。

| 卡 / 建议主责 | 可写范围及依赖 | 验收与后继 |
| --- | --- | --- |
| R0 验证护栏与脱敏诊断 / 测试、运维 owner | `tests/common`、夹具与内联 DB 测试、`examples`、测试配置/README、基础 CI；CLI 及镜像入口的诊断限制独立子批，shared lock 串行。首派；现有专库包装只作重写期间的隔离保护，不留第二内部 runner。 | Q01/Q02/Q20：错目标不连接，确认每次 schema/目录隔离和各类退出、保护记录、全 99 请求不跳过。诊断仅安全白名单；测试防护未签不扩大带写测试。全卡下游复用。 |
| R1 配置、运行态和出站基础 / 单一装配 owner | `app/bin` 装配、`platform/{applications,auth}` 及各能力初始化器、`integrations/wechat` 票据/传输、配置/模板/夹具；与 R0 可先独立准备，双方在共享和示例处串行。 | Q05/Q19/Q27：关闭/两应用/旧键/重复/配置失败无发布；会话、A1/A2/T1/P1/K1/F1 Rust 与现有 Bruno smoke/平台套件不退化，验证短 TTL/取消/明确拒票。给 M1/P3/K2/W1/S1/W2 一个绑定与传输底座，S2 取已验回调身份。真实部署先盘点 YAML/秘密引用及多实例票据/额度，未签限单实例、应用统一预算。 |
| R2 写入授权 / 会话与资料 owner | `platform/auth`、`models/{miniapp_sessions,miniapp_privacy}`、P1 写路径、社区 workflow 与 F1 session 锁调用点；R1 接面定稿后合入，社区/文件独占交接。 | Q04：`miniapp-sessions`、`add-miniapp-profile-privacy`、社区/文件受影响增量说明撤销；Rust 双连接实际入口竞争，Bruno 会话/资料/社区验证撤销后拒绝；P3/P2/M1 最终写复用，K2/S1 用受信开送而非客户端快照。 |
| R3 封存/引用/释放 / 文件 owner | storage、私有文件控制器边界、模型/迁移、任务、Local 及 F1 测试；专属设计与 R4/R5 并行，R2 的锁顺序签收后合入。 | Q03/Q15/Q16/Q19：`add-miniapp-private-content`、F1 Rust/Bruno、相关 OpenAPI；丢 ACK/撤销、迟到回收、租约换主、绑定回滚/已绑定保留、兼容数据清点和错代次读。M1/P2/B3 合入必须等；W2 只等格式/净化端口稳定及 W1，不必等持久 F1 盘或 M1。 |
| R4 可信驱动与退役 / 支持和通知 owner | `platform/customer_service/jobs`、tasks、inbox 模型与 fixtures，必要的 app 作业接缝；不改 A2 协议。由部署 owner 批准用有受管身份的内部驱动调用领域入口，每次校验并单次消费 `(AppId,principal,action,resource,deadline)`，不接受 CLI 参数供应信任；确认无合法外部调用后删除 K1 普通 shim，不加第二个业务入口。 | Q07：`add-miniapp-support`/`add-miniapp-subscriptions` 定受控输出和身份，真实进程/驱动跑 read/clean、授权撤销和隔离交付，停收可清、同一调用不可重领。S1 另证真实已提交事实适配器和 dispatch 的实际调用，不能用 K1 正例冒充。K2/W1/S1 正式接线等对应驱动；W2 继承。 |
| R5 回调组合 / A2 owner | 回调集成/controller、K1 入站类型/模型、app 注册和 A2/K1 fixture；R1 后，不与 R4 同改客服共享文件。 | Q08：`wechat-openapi-foundation`/支持增量，`wechat_foundation_a2`、K1 Rust/回调 Bruno 证明合成 GET/POST、重复冲突、故障与 ACK；M1/S2 只提交消费适配与事件注册，不加回调路径。 |
| R6 HTTP 契约基座 / HTTP owner | controllers、DTO、middleware、OpenAPI、路由/Bruno 测试；R1 后可与 R2–R5 准备并行，交共享窗口后再入；先冻结接缝供 M1 读取线、P3 与 S1 公开面。 | Q17–Q19：实际 wire + 生成 schema，multipart/A2 例外，登录有/无 Retry-After、社区超时、HEAD/Allow、未知 5xx、严格媒体类型和 schema 值；同步会话、社区、隐私/F1 OpenSpec；确认 `+json` 调用方后直接切。 |
| R7 社区直接改写 / 社区 owner | 社区域及自身 controller/DTO、社区模型/迁移、fixtures、C0/C1 与该变更；R1/R2/R4/R6 签接口后合入，清点旧数据再上约束；R4 可信维护的窄入口用于留存。 | Q09–Q11/Q13/Q14：社区 OpenSpec/OpenAPI、文字/维护 Rust+Bruno、已启用标准启动 + 同一 T1。B2 源码不重复审核端口，B3 等 R3/M1/R5、B4 等权威附件；默认不启外部切换。 |
| R8 Linux 及 F1 启用 / 部署 owner | 容器、Compose、CI、runbook、调度/探针接缝；默认镜像补验可首派，与 R0 协调 CI 所有权。F1 启用候选在 R3 后。 | Q06/Q15/Q20：冻结 SHA 在 Linux 独立 Docker project 实跑 vendor/static、`nm/ldd`、默认/显式启用、空卷/保留卷/DB 停恢复、最小权限与正常 task；复建私有盘、F1 回收与 PG+盘备份恢复对账。M1/P2/B3 的真启用受此门，不阻塞 P3/W2（无该盘依赖）的隔离验收。 |
| R9 规格对账与资料切割 / 规格、资料 owner | 先独立对账 docs 与 OpenSpec 交付/计划；资料结构仅 `models/miniapp_profile`、users、HTTP/DTO、P1 fixtures 及增量，R2/R6 后独占组合文件。 | Q12/Q21：先拆出 T1/P1/K1/F1 与 B1 受控交付；P3 窗口与 P1 同切去占位并加真实手机号副本，P2 后续同位置加真 avatar；沿用 `profile_privacy` Rust/Bruno，必测撤回/擦除/换号/迟到；同改 OpenAPI，不能留 `phone:null` 和旧头像布尔别名。 |
| R10 目录安全投影及外部补证 / 测速、外部业主 | H2 读模型/类型、H3 规格及未来 DTO 可独立；外部只读取证，正式切换须单独授权和签收，不动其它仓库。 | Q22/Q23：H2 Rust 双应用及现行准入；H3 新接口建测速 OpenSpec/OpenAPI/Rust/Bruno；外部定版本、调用及库存、两平台/两账号换号和禁用、旧动作结清演练。缺证默认不切，受控 B2/H3 不等正式切换。 |
| R11 窄清理与资产来源 / 工程规则、测试资产 owner | 入口可见性与空模板、构建标签/alias、注释/关闭诊断、F1 fixture 配方、规则源及生成说明；可独立准备，接共享时等 R6/R8。 | Q24–Q26：外部调用未核实不删公开 Rust 入口、alias 或编译变量；经确认无消费者才一次切。验证生成器 controller/model/task 归位、保留挂钩，原生与 Linux 用同一合成边界回归；涉及真实合同再同步对应 OpenSpec/OpenAPI/Bruno。 |

**建议合入窗口。** R0 的护栏和 R1 优先；R9 的规格对账、R8 的冻结 Linux 默认补证、R10 外部补证可在它们之外并行。R1 后优先 R2，同时独立准备 R3/R4/R5/R6；推荐共享窗口 R2 → R5 → R3 → R4 → R6（R4 驱动未获批可让出窗口，不视为其下游已解锁）。R9 资料组合先 P3、后 P2；社区 R7 和 R11 另排；同卡特别需要共享迁移或契约注册时，以先合入者为新基线。未满足部署门可完成默认关闭的受控接线，不据此批准真实启用。

### 已有准备代码如何回写

冻结树只有到 F1 的正式接线；七个准备分支的分支指针均停在 `a15b65b6b9a416417fea75229571ece2a1fb3463`。下表依据原准备报告，含未跟踪片段和归档副本试接线证据，不计作冻结树覆盖；不直接进入或修改其工位。协调者签收后由原 owner 对照实际现存文件和最新 SHA 逐项回写，保留既有协议/故障断言，撤掉专用试接线 helper、临时 lint 豁免和历史专库命令。

| 卡 | 回写/正式接线门及独立验收 |
| --- | --- |
| M1 | `media_safety/{transport,review_url,callback}` 及尝试模型改 R1/R2/R3/R5：独立审核 GET 只读已净化精确代次，绑定同应用、用途和尝试；持久意图、早到/接受未知、`(AppId, exact trace)` 判定，回调不发布。R6 确认读协议不进客户端 API，`add-miniapp-private-content` + `miniapp_media_safety_m1` 回环/PG 真实接线；R8 签真启用。 |
| P3 | 加密绑定、认领和 wire 可提前复验；将临时 `lock_for_phone_write` 换 R2 共用方法，复用 R1 出站，按 R9 组合 `invalidate_in_transaction`/本人副本和手机号用途；不把续同意、解绑或擦除后的晚到恢复为有效，不给一个码第二次出站。`add-miniapp-profile-privacy` 两增量、OpenAPI、`miniapp_phone_p3` 及资料 Bruno；核费用/资格、实际密钥与留存。不等 R3 的盘。 |
| K2 | `customer_service/{reply,inbox}` 保留 48 小时及一次领取，切 R1 票据和 R4 受信操作者、权限修订/退役；K1 原收件/片段证据，已开送未知不重放；真实 PG+HTTP 一次联测。支持规格 + `miniapp_customer_service_k2`，没有公开 API。 |
| W1 | `feedback/{list,sync}` 的 per-app fence 与有界重叠扫保留；从任意 `EnabledApp` 调用切 R4 作业和 R1 transport，授权后交付最小投影，停同步可清理，失败页不当空页。支持规格 + `miniapp_feedback_w1`，无用户 HTTP。 |
| S1 | `notifications/subscriptions` 的意向、事实、预算和尝试保留；R1 票据和应用预算、R4 可信已提交事实；先证明源资源提交/回滚与真实出站同链。未知不补发，明确未送达才按已定预算；`add-miniapp-subscriptions`、OpenAPI、`miniapp_subscriptions_s1` 及订阅 Bruno。 |
| S2 | 在 S1 不可变受理快照上复用 R5 验签/分流和 R4 清理接缝；与真实 S1 持久结果对接，不再只靠合成受理行。精确 ID、早到/无 ID/冲突和持久 ACK；订阅规格、`miniapp_subscriptions_s2` 及改到的 A2 wire/Bruno。 |
| P2 | 未见独立已交付准备代码；等 R2/R3/R6/R9、M1 与 P3 组合交锁。按同一 Subject 维护用途、清除与迟到回调栅栏，采用真实 `avatar`，保持当前有效图与在途候选各自权限。资料规格、OpenAPI、`miniapp_profile_avatar_p2` 及资料 Bruno。 |
| W2 | `feedback_media` 适配保留严格 GET、限体、同应用票据和脱敏；接 W1 父记录和 R4 作业，使用 R3 抽出的净化端口，重新验每次读取和限时交付，不依赖 F1 私有持久盘/上传 grant/M1。支持规格 + `miniapp_feedback_w2`，无公开 HTTP 不造 Bruno。 |

## 证据索引

- 汇总输入：协调者材料 `post-f1-audit/` 中 `baseline.sha`、`project-review-prompt.md`、`report-{style,logic,architecture,compat,verification}.md`、`report-architecture-cli.md`；各报告附实际命令、脱敏输出和各自边界。本工位复核 Git SHA/清单/metadata、关键源码和准备报告，未重复占用全仓 PG 或运行真实服务。准备证据为 `m1-media-review-{wire,persistence}-prep-report.md`、`p3-phone-persistence-prep-report.md`、`k2-reply-persistence-prep-report.md`、`w1-feedback-persistence-prep-report.md`、`s1-subscription-persistence-prep-report.md`、`s2-receipt-persistence-prep-report.md`、`w2-feedback-attachment-prep-report.md`。
- 一手边界：[锁版 Loco 1.3.1](https://docs.rs/crate/loco-rs/1.3.1/source/src/)、[Axum JSON 0.8.9](https://docs.rs/crate/axum/0.8.9/source/src/json.rs)、[PostgreSQL 18 隔离](https://www.postgresql.org/docs/18/transaction-iso.html)及[显式锁](https://www.postgresql.org/docs/18/explicit-locking.html)、[multipart RFC 7578](https://www.rfc-editor.org/rfc/rfc7578.html)、[微信安全推送](https://developers.weixin.qq.com/miniprogram/dev/framework/server-ability/message-push.html)、[稳定凭证](https://developers.weixin.qq.com/miniprogram/dev/server/API/mp-access-token/api_getstableaccesstoken.html)、[文本审核](https://developers.weixin.qq.com/miniprogram/dev/server/API/sec-center/sec-check/api_msgseccheck.html)和[图片异步审核](https://developers.weixin.qq.com/miniprogram/dev/server/API/sec-center/sec-check/api_mediacheckasync.html)。官方文档和合成向量不能代替目标应用启用、真实回执形态、供应商访问资格与运维所有者签收。
