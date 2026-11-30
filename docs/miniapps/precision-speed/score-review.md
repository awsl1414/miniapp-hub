# PS.SCORE.Review 独立代码审查

**结论：暂缓签收这组受控候选。** C1 有两项阻断。历史详情重建后丢失已确认撤回的本机恢复状态。本人管理在收到明确资格拒绝，或查实撤回后已有更新版本时，仍停在未知结果，无法按当前状态完成本人行权。Hub 的私有归属、撤权锁序、公开原子退出和比较零写有独立证据，可保留现有切片结论。签收前只补修复涉及的断言与回环，无需重跑原矩阵。

## 固定范围

| 仓库及工位 | `dev` 基线 | 候选差异 SHA-256 |
| --- | --- | --- |
| Miniapp Hub `ps-b4-publication-persistence` | `f024ee442cf089d88711bac5c6085c762e6838b8` | `f75fa0f49032f18a1de8a10ba179b9b7cc12384e501ea8037633ef992e290a9d` |
| Precision Speed `ps-c1-private-results` | `fc3b7d77071c1aceab2bb24dc380f8c2d28c29c0` | `4af0317fccde1b70e09241a98b0736fcb76d6993c2b4dda80c5af4294dfdccff` |

按 `git diff --binary HEAD`、有序未跟踪文件的 `shasum -a 256` 原行拼接复算，两组均匹配。前端 `src/` 的 209 个文件与 `ps-c1-b3-loopback/target/c1-history/frozen-frontend/src/` 逐文件一致。更早三次联验使用阶段性的前端冻结件，Hub 一直是同组差异。对比公开读与最终 `src/`，行为变化集中在历史详情、原条目删除通知及首页、本人 HTTP 端口的共享装配。B6、私传、榜单和比较的实现字节未变。

按 Hub `docs/openspec-stage-closeout.md:13–16,36–45` 完成一次 `PS.SCORE.Review`，Orca 任务 `task_499a39f52c4f`。以下源码路径相对于各自冻结仓库，回环路径相对于 Hub 验收工位 `ps-c1-b3-loopback`。审查只读固定源、主树规则和已有验收证据，本工位只写本页。各缺陷依据静态调用链判断，未作现场复现、全量重跑、外联、真机、生产、提交或推送。

## 阻断项

### 1. 高 · 代码 · 历史详情卸载后无法只重试本机删除

- **触发与影响。** 已有确证关联的历史项收到当版撤回 `204`，随后本机写入失败。用户返回列表，再打开同一详情。页面重建会丢失已确认的退出状态，再次请求 Hub。此时 Hub 若暂停服务，用户无法完成已经安全的本机删除。若同一公开 ID 已由另一设备重新发布，重开会把用户带回撤回新版本的流程。旧回执本身不会自动撤回新版本，用户原来的本机恢复路径仍被改变。
- **证据。** 前端 `src/features/history/detail.ts:34–49,230–235,268–301` 将 `safeLocal` 留在控制器闭包，只有同一实例重开才走本机分支。`src/pages/history/detail.vue:13–18,54–72` 在页面实例中创建控制器，`src/platform/wechat/speed-test-runtime.ts:26` 与 `src/platform/wechat/speed-test-home-runtime.ts:94–104` 每次调用重新创建。真实回环 `tests/c1_history_loopback.mjs:269–292` 断言已撤回、失败和零额外请求，但重开复用同一个 `detail` 对象。A2F `openspec/changes/add-mini-program-experience/specs/speed-test-history/spec.md:56–59` 要求已撤回后只重试本机删除。
- **责任与建议验证。** C1 历史及宿主接线负责。把已确认退出后的本机恢复状态绑定到原主体、精确本机快照和确证关联，并让它跨详情页面实例可用，失配时保持原安全检查。补一个替身用例，用同一运行时和存储创建新的详情实例，Hub 此时不可用，确认重试仍只写本机。再断言换号和同 ID 的替换条目均不可借用该状态。无需在此次修复中接真实关联来源或持久化跨冷启动恢复。

### 2. 高 · 代码 · 本人管理缺少从明确拒绝和新版读回恢复的分支

- **触发与影响。** 发布预览后，登记被停用，确认收到 Hub 明确的 `422`。客户端把确定未完成的发布归入未知，刷新同一状态也无法解除。另一条路径是撤回回执未知，原主体按公开 ID 查实它仍公开且版次比所撤版本更高。此时已有足够信息呈现新版供重新确认，客户端仍停在未知并隐藏行权操作。关闭、换条目或刷新列表可清空本地阻塞，但会丢掉动作上下文。两条路径均无自动重放，受影响的是恢复与明确的再次行权。
- **证据。** Hub `src/models/precision_speed_publications.rs:199–214,679–689` 在确认前核实独立资格，`src/controllers/miniapps/precision_speed_publication.rs:233–249` 将资格拒绝映射为 `422`，导出合同亦列出此状态（`docs/api/openapi.json` 的 `PUT /me/speed-test-results/{roundId}/publication`）。前端 `src/features/private-results/owner-management.ts:215–246,312–329` 漏分 `422`，撤回查证只接受 `withdrawn` 或 `ended`，对读回的新版 `published` 继续保留 `unknownAction`。`src/features/private-results/OwnerManagement.vue:127–135` 据此隐藏操作。A2F `openspec/changes/add-mini-program-experience/cloud-delivery.md:129–133` 和排行规格 `specs/speed-test-ranking/spec.md:104–112` 要求按读回当前版本重新呈现和确认。真实本人管理回环 `tests/c1_owner_loopback.mjs:242–272` 验了停新公开的 `404` 与丢响应后读回撤回版，前端 `tests/private-results/owner-management.test.ts:216–283` 验了明确冲突、已观察公开和删除后不可见，这些断言都未覆盖上述两条分支。
- **责任与建议验证。** C1 本人管理及排行行权入口负责。将确定拒绝、未知响应、读回新版分别呈现。确认新版本前须显示原主体已核实的当前状态并重新取得明确确认。只有新动作可以发送一次写入，`404` 继续表示不可见且不能推定原动作成功。补 Hub 的 `422` 到前端状态、未知撤回到读回新版这两条定向用例，并断言独立删除入口仍可用、无自动或跨会话重放。

## 其他发现与证据缺口

| 严重度及归类 | 位置、触发、影响和已有证据 | 责任与建议验证 |
| --- | --- | --- |
| 中 · Hub 回归盲区 | `src/miniapps/precision_speed/score_receipts/intake.rs:150–186,269–284` 在所有业务锁后重验会话和接收窗，随后还有 INSERT 和提交。撤销与撤同意受前置锁串行保护，时间自然到期不受锁保护。`tests/fixtures/precision_speed/score_receipts/postgres.rs:386–423` 证明等待轮次锁跨截止时零写，无法证明 INSERT 等待跨会话、凭证或绝对接收截止时的裁决。B4 写后复验见 `src/models/precision_speed_publications.rs:289–295`。没有观察到迟到落库，当前记录为缺证。 | B3 与平台会话共同明确最终授权时点，补一条隔离 PostgreSQL 边界用例，断言已开始持久化但跨截止时的固定状态和首写行数。若合同以最后持久化等待后的授权为准，在提交前再做对应复核。 |
| 中 · 规格接缝 · 历史与私有记录独立退出 | 有确证关联且服务器私有成绩已从另一入口删除，或先于公开自然期限失效。Hub `src/models/precision_speed_publications.rs:322–339,647–654` 和 `src/models/precision_speed_score_receipts.rs:118–128,262–285` 会使同一公开 ID 无法通过本人状态查证。前端 `src/features/history/detail.ts:89–94,125–145,164–169` 保留本机条目，与 `c1-history.md:3–7` 的 `404` 安全语义一致，但该既有确证关联可能一直停在待核。真实历史回环 `tests/c1_history_loopback.mjs:230–238,333–352` 删的是另一条没有确证关联的服务器成绩，仅证明独立删除不动本机。 | A2／A2F 负责人和真实关联来源负责人确认生命周期及可靠退出证据。以已删除、到期、他人 ID 和未知回执分别验收，维持统一 `404` 和原主体边界。本项随真实关联门收口，当前受控合同要求的保留行为可保留。 |
| 低 · HTTP 配置覆盖 | A2 规范的成绩响应要求 `no-store` 和请求 ID。测试配置默认开启框架请求 ID（`config/test.yaml:13–19`），Bruno 实际断言了报头。若受控框架关闭 `request_id`，`src/middleware/access_log.rs:67–94` 的现有补位名单缺成绩路由，成绩路由自己的中间件只加 `no-store`。生成 OpenAPI 仍列 `x-request-id`，这个配置组合没有实测证据。 | Hub HTTP 负责人在合流时明确该报头的框架前提，或将成绩路由纳入既有生成机制。用一条成功和一条拒绝请求核对关闭框架生成时的宣告行为。 |
| 低 · 文档 | Hub `openspec/changes/add-precision-speed-result-reporting/design.md:5` 的产品路线链接在冻结 Hub 内缺文件，主树新版 `docs/miniapps/precision-speed/README.md:15` 有对应锚点。前端 `docs/product/c1-public-read-verification.md:10,16` 等早期切片页仍以历史待迁措辞描述当时状态，最终配对入口已记录历史受控回环。 | 主编排在原 `.Docs` 项合流路线链接，并把阶段页的后续计划标成当时记录，沿用最终配对入口。核对受影响相对链接与 OpenSpec 勾选。 |
| 低 · 可维护性 | 前端 `src/features/ranking/hub-comparison.ts:1–15` 经 `private-results/measurement.ts:3–17,33–50` 借用了公共摘要、UUID 和资格校验。同一函数允许显式比较用途，当前没有共用私传同意或登记。文件归属仍容易误导维护者，默认参数还隐含上报用途。Hub `src/models/miniapp_privacy.rs:276–306` 在已有 B3 正常调用后仍保留数处 `allow(dead_code)`。 | 前端共用测量接缝后续有合适写窗时可明确中立归属和显式用途，保持私传与比较分别登记。Hub 平台收口时删掉已失效的兼容注解。用既有同轮 ID、比较匿名与独立资格断言查行为。 |

## 已核验的调用链和证据

| 核对项 | 代码与已有断言 |
| --- | --- |
| A2／A2F | 主树 `docs/miniapps/precision-speed/dispatch-plan.md:40–44` 记载两仓契约候选已验收。抽查 Hub `openspec/changes/add-precision-speed-result-reporting/design.md:16–42,47–68` 与前端 `openspec/changes/add-mini-program-experience/cloud-delivery.md:94–134`、`tasks.md:38–49`，双方对拒绝仍测速、合格同代次私传、逐条确认、本人行权、168 小时、19／20、等值与同轮排除的验收一致。B4 留存严格校验日志有 Hub 16／16、A2F 6／6，最终前端开发验收记录含 B6 为 7／7。Hub 活动变更 `tasks.md:5–21` 留待整阶段收口。 |
| 平台会话与同意，B3 私有首写 | 平台先锁应用、主体和当前会话，发布声明与撤同意与它串行，B3 消费当前声明、同意事件和会话签发时刻，接收上下文绑定同应用、主体、会话、授权代次与轮次。锁资格和轮次后按应用唯一首写，合规同摘要回放使用原截止。见 Hub `src/models/miniapp_privacy.rs:146–210,298–323,335–348`、`src/models/miniapp_sessions.rs:129–151`、`src/miniapps/precision_speed/score_receipts/intake.rs:40–50,103–185,198–244`。Rust 锁顺序断言见 `tests/fixtures/precision_speed/score_receipts/postgres.rs:335–423,459–555`，B3 回环另断言撤权先到返回 403、行数不增。 |
| 私有不可见与公开退出 | B3 按本人和固定留存断读。删除、到期经轮次锁调用 B4 退出，在同一事务删公开槽及级联投影，再写必要重放标记并删除私有行。榜单与比较按公开期限过滤，清扫尚未运行也不采样。B4 确认在锁内复核版本、资格、会话与期限，重发沿用公开 ID 与固定截止，撤回只影响被确认的版本并保留私有。见 Hub `src/models/precision_speed_score_receipts.rs:118–169,197–215,262–285`、`src/models/precision_speed_publications.rs:199–301,344–402,647–669`、`migration/src/m20261130_001438_precision_speed_publications.rs:23–51`；抽查 `tests/fixtures/precision_speed/leaderboard/postgres.rs:401–555` 的两种顺序及回滚断言。 |
| 游标与当前可见性 | 水位随发布同事务递增，首屏可冻结同毫秒的提交边界。签名绑定应用、已认证主体或匿名、首屏时间与页界限，页和已加载 ID 同一只读快照并重验有效期。见 Hub `src/models/precision_speed_publications.rs:405–441,541–614,749–755`、`src/miniapps/precision_speed/leaderboard/page.rs:31–56,104–132`。前端 `src/features/ranking/hub-board.ts:43–51,107–146` 弃旧身份和迟到页；真实回环见 `tests/c1_read_loopback.mjs:238–285,320–357`。 |
| 比较独立且零写 | 匿名比较由独立登记确认来源、口径、时限和值域。在只读快照中只从 B4 活动投影与公开槽取样，排除本轮，无身份解析、私有记录或附件查询。私传与比较只共享当次 UUID 和测量事实。见 Hub `src/controllers/miniapps/precision_speed_read.rs:159–180`、`src/models/precision_speed_publications.rs:468–538`，前端 `src/platform/wechat/speed-test-home-runtime.ts:43–69`、`src/platform/wechat/public-read-runtime.ts:33–50`。回环 `tests/c1_read_loopback.mjs:238–311,361–363` 有 19 条双空、20 条 60／35、等值、退役 422、故障与榜单独立及九表完整行摘要不变。 |
| 默认关闭与模块责任 | Hub 正常 `before_run` 装配平台；成绩路由接注册点，控制器解析、调用模型并返回 DTO。三组 `Controlled*` 装配仅允许 `Environment::Test`，缺装配闭锁。停新收／新公开／公开读时已装配的应用仍走独立本人入口。前端正式运行入口未注入受控宿主，首页和历史页经明确端口协作。历史负责本机快照、容量 100 和删除通知，配置与 B6 在宿主层，B3 和 B4 独立判定权威。抽查新增中文代码注释，锁序、水位及栅栏等注释给出维护理由。框架注册与迁移的最终产物可查，生成器执行过程无独立证据。见 Hub `src/app.rs:69–78,112–122`、`src/miniapps/precision_speed/score_receipts/http.rs:44–84`、`src/miniapps/precision_speed/leaderboard/{http,publication_http}.rs:28,14`，前端 `src/platform/wechat/speed-test-runtime.ts:16–26`、`src/features/history/index.ts:92–110,185–221`。 |
| D5 边界 | Hub `migration/src/lib.rs:66–71` 包含目录发现和递送审计迁移接缝。成绩资格查询以各自登记和精确来源为准，目录候选与健康不能授予能力。核对 `src/miniapps/precision_speed/catalog/candidates.rs:202–210`、`src/miniapps/precision_speed/score_receipts/intake.rs:198–231`、`src/models/precision_speed_publications.rs:679–689`。D5 的上游、派发、通知、运行和 cutover 验收仍由自己的工作包负责。 |

Hub Bruno 计数文件 `target/bruno/*-summary.json` 对账为上报告知 8／8、旧隐私 60／60、私有成绩 12／12、公开读 5／5、公开行权 15／15，均无失败、跳过或缺项。抽查 `tests/bruno/miniapps/precision-speed/results/{submit,replay,conflict,removed}.bru`、`public-read/{continue,compare}.bru` 和 `publication/{check-by-id,stale-version,sample-withdrawn}.bru` 的状态、请求 ID／缓存、等价回执、分页和样本后置断言。导出 OpenAPI 对账为 8 路径、12 操作，核对身份、`If-Match` 和主要错误码；既有导出同步证据见 `docs/miniapps/precision-speed/b3-http-verification.md:15–22`、`b4-read-http-verification.md:28–34`、`b4-publication-http-verification.md:28–36`。B3 先前工作区 341 通过、7 个既有忽略见 B3 补证记录。B4 最终工作区原日志按各测试目标汇总为 346 通过、0 失败、7 个既有忽略，原格式、全目标 Clippy、OpenAPI 同步记录通过。Wiki 的成绩、隐私和状态入口与受控装配范围已抽查。

| 冻结回环 | 核对的断言和日志 |
| --- | --- |
| C1 私传 | `tests/c1_b3_loopback.mjs:249–326`、`target/c1-b3/verification.log`。7 次匿名候选，游客和拒绝零成绩请求，2 次首接、1 次撤权后拒绝，丢回执只原会话单项查证且摘要相同；换号不送旧 PUT。 |
| C1 本人管理 | `tests/c1_owner_loopback.mjs:238–325`、`target/c1-b4/verification.log`。真实关闭三类新动作，本人读删撤回保留；丢撤回响应通过原会话同 ID 查到撤回版，旧确认证据在换号后作废，库计数及本机存储键验证职责边界。首屏 20 加第二页 1，预览业务表零写。 |
| C1 公开读 | `tests/c1_read_loopback.mjs:238–363`、`target/c1-read/verification.log`。11 次榜单、5 次比较和 1 次跨主体旧游标见证。验证同毫秒提交水位、撤回／到期剔除、失效游标、不把故障报空；比较匿名且九业务表只读。 |
| C1 历史与最终相邻回归 | `tests/c1_history_loopback.mjs:214–238,256–352`、`target/c1-history/verification.log` 与 `adjacent.log:25–45`。关联撤回先于落盘，落盘失败在同一详情实例只重试本机，真 412、换号、新轮同 ID 和独立服务器删除均有断言。最终 24 项历史／首页加 5 项相邻接缝，共 29／29，零失败、零跳过。禁网空配置静态包 1.26 MB 与类型证据见 `docs/miniapps/precision-speed/c1-history-loopback-verification.md:39–43`。 |

## 后续签收门

- **真实登记与政策。** Hub A2 `design.md:88–95` 所列真实节点、不可变来源和实际测量口径，需分别批准接收、公开与比较。目录同步、选站、合成登记及合格读数各有自己的事实。告知接收方、字段、真实保留期限、清理与备份期限由数据责任方签收。
- **可信宿主和历史关联。** 小程序负责人验证目标基础库与 iOS／Android 的实际会话、网络与存储行为、每轮可信熵及可靠关联的签发、主体绑定、撤销和生命周期。受控回环使用合成身份、时钟、资格和历史关联，只提供约定的边界证据。
- **留存恢复与上线。** 运行和数据负责人核对固定 TTL、清理，以及备份恢复前删除与到期栅栏。另验密钥、限额、滚动停开用途、正式 AppID／域名和目标环境。C3 负责 Hub-only 目标包，C4 在其后验证组合零旧云和恢复边界。当前未签完整 4.1／4.2／4.3、C1、C3、C4 或生产启用。

两项阻断修复后，在同一 Review 项核对新候选差异和定向证据，再由主编排按阶段规则完成双仓文档对账与受控签收。
