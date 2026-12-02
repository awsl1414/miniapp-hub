# T40 联调文档补缺与冲突清理报告

工作树：`/home/logan/orca/workspaces/miniapp-hub/t40-docs-sync`（基线 `b85d68c`）。
改动 7 个文件，**未提交**，留待协调者核对后提交：

```text
docs/wiki/precision-speed.md
docs/miniapps/precision-speed/api-integration-audit.md
docs/miniapps/precision-speed/README.md
docs/miniapps/precision-speed/dispatch-plan.md
docs/miniapps/precision-speed/product-and-node-plan.md
docs/miniapps/precision-speed/integration-status.md
docs/miniapps/precision-speed/t16-design-reconcile-report.md
```

未改代码、未改 `openspec/changes/`、未改前端仓。

## 一、新增的联调准备步骤（实际文本）

位置：`docs/wiki/precision-speed.md`，插在「新版选站与采集桥接」之后、「自查本次连接的公网出口」之前；并在页首「按当前版本操作」导航加了条目。原文：

> ## 本机联调前的证据准备
>
> `config/scheduler.yaml` 里四个作业全部是 `run_on_start: false`，只启动 HTTP 服务不会产生任何证据。证据过期后候选按台账口径如实返回 `503`，看上去像联调失败，实际是作业没跑。本机联调候选、排行、历史与社区读之前，先把候选依赖的证据跑起来，并且严格按依赖顺序执行：
>
> ```sh
> cargo loco task precision_speed_web_job        # 采集：写本轮目录批次
> # 等这一轮采集跑完（通常不到 1 分钟），桥接排在采集之后
> cargo loco task precision_speed_catalog_bridge # 桥接：把完整批次推进为发布事实与端点技术事实
> cargo loco task precision_speed_health_measure # 健康测量：写健康与计量证据
> ```
>
> 按本机启动的环境补 `--environment <env>`，与应用启动使用同一套配置和进程变量。
>
> - **为什么必须按顺序**：健康测量只测「具备当前代端点事实」的成员，没有端点事实的节点在计划阶段就被跳过，也不占名额（`src/miniapps/precision_speed/catalog/health.rs` 的 `node_plan`）；端点事实由桥接维护；桥接又需要一整批采集结果。顺序错了，后一步只会打印 `nodes=0` 就退出，不写任何证据。
> - **微信双栏同样是前置**：健康测量的一致性视图同时要求当前代目录与当前代微信双栏事实，缺任一项就直接读到空计划。本机还没推进当前代双栏时，`precision_speed_health_measure` 会跳过全部节点；双栏写入口是 `precision_speed_domain_sync`，需要目标 AppID 的真实凭证（见本页「微信双栏同步作业」一节）。
> - **TTL 与过期表现**：健康证据 TTL 默认 30 分钟（`settings.products.precision_speed.health.ttl_ms`，允许 60000–1800000）。过期后读侧筛不出合格节点（`nodes` 为空），候选如实返回 `503 service_unavailable`，带 `Cache-Control: no-store` 与 `x-request-id`。**这是台账口径正确的表现，不是缺陷**：宁可 `503`，也不下发过期证据或示例节点。
> - **本机可选做法**：长时间联调不想手工触发时，复制一份 `config/scheduler.local.yaml`（`.gitignore` 已忽略 `**/config/*.local.yaml`），把要跑的作业改成 `run_on_start: true`，再用 `cargo loco scheduler --config config/scheduler.local.yaml` 启动独立调度进程。改的只是这份本机副本，仓库里的 `config/scheduler.yaml` 不动。作业定义只在 `--config` 指定的那份文件里读；不传 `--config` 时才从环境配置的 `scheduler` 块取，但那里要重复整份作业清单，不如复制文件直白。
> - **`run_on_start: true` 是安全的**：作业在没有可测节点时，在建立网络客户端之前就返回，不访问公网（`src/tasks/precision_speed_health_measure.rs` 的 `plan.nodes.is_empty()` 分支）。
>
> 恢复验证：把 origin 与应用键换成部署值后请求候选，期望 `200`。
>
> ```sh
> curl -s -o /dev/null -w '%{http_code}\n' \
>   'https://<origin>/api/v1/apps/<app>/precision-speed/speed-tests/candidates'
> ```
>
> 仍是 `503` 就按同一顺序往回查：端点事实（桥接是否推进）→ 健康证据（健康作业是否真的测到节点）→ 计量证据。逐级排查口径见本页「匿名选站」一节的 `503` 清单。

### 与任务要求的差异（三处，都有依据）

1. **「本机可选做法」改用 `config/scheduler.local.yaml`，不是 `config/development.local.yaml`。** 任务原话是在 `development.local.yaml` 里临时开 `run_on_start`。实际不行：`run_on_start` 只存在于调度配置里，而 `cargo loco scheduler --config config/scheduler.yaml` 只读 `--config` 指定的那一个文件（loco-rs 1.3.1 `scheduler::Scheduler::from_config` 直接 `read_to_string` + `serde_yaml` 解析，不做 `{env}.local.yaml` 深合并；`{env}.local.yaml` 合并只发生在主 `Config::from_folder`）。写 `development.local.yaml` 会变成又一条「照文档做但不生效」的坑，正是这次要清掉的问题。替代做法已验证可行：`.gitignore` 的 `**/config/*.local.yaml` 覆盖 `config/scheduler.local.yaml`，`cargo loco scheduler --config <path>` 的 `-c/--config` 参数在 loco 1.3.1 的 `Commands::Scheduler` 里存在。
2. **配置键写成完整路径** `settings.products.precision_speed.results.reporting_enabled`，不是表里的 `results.reporting_enabled`，与该页 `:97`、`:125` 和 `docs/api/README.md:128` 的既有写法一致，便于直接 grep。
3. **健康测量的前置多写了一条「微信双栏」**（任务只列了采集→桥接→健康三步）。核对代码：`health::plan` 走 `with_current`，`read_current` 要求目录与域名两路发布事实都未过期（`publication_facts.rs:610-630`），缺任一路直接返回空计划。也就是说本机光跑采集+桥接+健康，若当前代微信双栏事实也过期（TTL 同为 30 分钟），健康作业照样写不进证据、候选照样 `503`。这正是 T35 里健康证据已过期 250–358 分钟时同一批过期的东西。三步之外必须让读者知道有这一道门，否则「按顺序跑完还是 503」。

## 二、逐条改动清单

### 冲突 A：上报「只受用户开关约束」（D-01）

| 文件:行 | 原文 | 改为 |
| --- | --- | --- |
| `docs/wiki/precision-speed.md:5` | 上报默认开启，只受用户开关约束，不再有数据库用途登记 | 上报默认接收，由部署配置 `settings.products.precision_speed.results.reporting_enabled` 决定，用户无权关闭，也没有数据库用途登记 |
| `docs/wiki/precision-speed.md:9` | 上报默认开启并受用户开关约束，旧的四张用途登记表… | 上报默认接收，由部署配置 `settings.products.precision_speed.results.reporting_enabled` 决定，用户无权关闭；旧的四张用途登记表… |
| `docs/wiki/precision-speed.md:81`（改后 `:108`） | 远端成绩上报另由受信门控与上报开关决定 | 远端成绩上报另由受信门控与部署配置的上报开关 `settings.products.precision_speed.results.reporting_enabled` 决定（用户无权关闭） |
| `docs/wiki/precision-speed.md:87`（改后 `:114`） | 上报默认开启，只受用户开关约束，不再需要逐次同意或数据库用途登记 | 上报默认接收，由部署配置 `settings.products.precision_speed.results.reporting_enabled` 决定，用户无权关闭；不再需要逐次同意或数据库用途登记 |
| `docs/miniapps/precision-speed/api-integration-audit.md:99` | 上报默认开启并受用户开关约束 | 上报默认接收，由部署配置 `settings.products.precision_speed.results.reporting_enabled` 决定（用户无权关闭） |

同一成因、任务表里没列但在可写范围内的残留，一并改掉：

| 文件:行 | 原文 | 改为 |
| --- | --- | --- |
| `docs/miniapps/precision-speed/README.md:19` | 用户可在设置关闭上报 | 是否接收由部署配置 `settings.products.precision_speed.results.reporting_enabled` 决定，用户无权关闭（同句后半「关闭、游客未取得凭证或测速失败时不上报」改为「部署关闭上报、游客未取得凭证或测速失败时不上报」） |
| `docs/miniapps/precision-speed/README.md:38` | 候选、默认私下上报（可在设置关闭）及排行走 Hub | 候选、默认私下上报（是否接收由部署配置控制）及排行走 Hub |
| `docs/miniapps/precision-speed/README.md:12` | Hub 只保存经开关上报的私有成绩 | Hub 只保存上报后的私有成绩 |
| `docs/miniapps/precision-speed/dispatch-plan.md:16` | 现行代码已按新合同实现默认上报 + 用户开关并删除登记表；…设用户可关闭的成绩上报开关：…用户可在设置关闭；关闭后不再上报。 | 现行代码已按新合同实现默认上报 + 部署开关并删除登记表；…是否接收成绩只由部署配置 `settings.products.precision_speed.results.reporting_enabled` 决定，用户无权关闭：…关闭后不再上报。 |
| `docs/miniapps/precision-speed/dispatch-plan.md:21` | 必须提供用户可关闭的上报开关（2026-12-02 用户最终决定的复述） | 是否接收由部署配置 `settings.products.precision_speed.results.reporting_enabled` 决定，用户无权关闭 |
| `docs/miniapps/precision-speed/dispatch-plan.md:50` | 默认私下上报（可在设置关闭） | 默认私下上报（是否接收由部署配置控制） |
| `docs/miniapps/precision-speed/product-and-node-plan.md:17` | **取消成绩自动上传开关。** | **不设用户侧的成绩上传开关。** 是否接收由部署配置 `settings.products.precision_speed.results.reporting_enabled` 决定，用户无权关闭；… |
| `docs/miniapps/precision-speed/product-and-node-plan.md:30` | 不新增客户端或部署侧的功能开关 | 不新增客户端开关；是否接收新轮次由部署配置 `settings.products.precision_speed.results.reporting_enabled` 决定（D-01）且用户无权关闭 |
| `docs/miniapps/precision-speed/t16-design-reconcile-report.md:6` | （新增引用块） | 「**已被取代：** 本节记录的『用户可在设置关闭的上报开关』已由决策记录 D-01 推翻：上报开关是部署配置…，用户无权关闭，用户级开关路由已删除。本页其余内容保持当时的对账记录。」 |

> `dispatch-plan.md` 与 `product-and-node-plan.md` 本来就是 `design-conflicts-audit.md` 的 C-05（`:55`、`:58-59`）点名要改的两处；我给 `t16` 加了「已被取代」标注，避免读者把它当成现行合同。`design-conflicts-audit.md` 本身的 C-05 条目仍保留原样，作为当时发现冲突的记录。

### 冲突 B：举报与维护「仍在原微信云开发」

| 文件:行 | 原文 | 改为 |
| --- | --- | --- |
| `docs/wiki/precision-speed.md:5` | 登录、社区媒体、举报与维护仍在原微信云开发，前端去云是待交付项… | 登录、历史、话题与社区文字已按受信门控接到 Hub（门控默认关闭）；社区媒体前端仍走原微信云开发；举报与维护 Hub 已实现 4 个端点（`/reports`、`/reports/{reportId}`、`/reports/{reportId}/resolution`），前端尚未接入。前端去云是待交付项… |
| `api-integration-audit.md:11` | 受信门控开启时历史、话题、社区文字/作者与登录会话切到 Hub R7，媒体、举报与维护仍走旧云 | …切到 Hub R7；媒体前端仍走旧云；举报与维护 Hub 已实现 4 个标准操作（`/precision-speed/community/reports**`）、前端未接 |
| `api-integration-audit.md:55` | 媒体、举报与维护仍走 `cloudRuntime`（…） | 媒体与举报维护的页面仍走 `cloudRuntime`（…），其中举报与维护 Hub 侧已有标准路由、缺的只是前端接线 |
| `api-integration-audit.md:67` | 前端举报与维护页仍走旧云：… | Hub 侧已实现这 4 个标准操作（见第一节），缺的只是前端接线：举报与维护页仍走旧云（…） |

依据：`src/controllers/miniapps/precision_speed_community.rs:45-53` 注册了 `POST /reports`、`GET /reports`、`GET /reports/{reportId}`、`POST /reports/{reportId}/resolution`；前端 `features/moderation/runtime.ts:4`、`pages/moderation/detail.vue:20` 仍走 `cloudRuntime`。

顺带修正 `api-integration-audit.md:67` 的表格列数（该行原来只有 3 列，表头 4 列，markdownlint MD056），补上第四列「对得上的旧云端点」：`precision_business` 的 `moderation` 模块。

### 冲突 C：社区能力描述

`api-integration-audit.md:99` 原「社区配图、附件、客服回复、反馈、订阅未交付」改为：

> 话题已交付：`POST .../posts` 与修订都收 `topics`（最多 5 条），没有独立话题写接口，话题页与聚合读的页面接线以第三节为准；社区配图与帖子内测速附件**能力未交付**（提交携带 `imageIds` 或 `scoreReport` 会收到 `422 not_implemented`，并在 `details.issues[]` 回显 `unsupported`），客服回复、反馈、订阅也未交付

依据：`src/dtos/precision_speed_community/input.rs:255,315,377` 收 `topics`；`:256,260,274` 对 `image_ids`／`score_report` 一律 `not_implemented`。

**未采纳任务里的「前端 T33 已打通」说法**：仓内 `.tmp/t36-community-media-report.md:220-222` 把 T33 记为「前端配图上传任务」（结论是它与 Hub 存储模型不兼容、另派任务改前端），不是话题接线。为避免引用错任务，我写成「话题页与聚合读的页面接线以第三节为准」，不绑定任务号。

### 冲突 D：节点暴露（D-06）

`docs/wiki/precision-speed.md:120`（原 `:96`）原文把节点信息写进了匿名榜单响应：

> `items` 只含 `publicationId`、**节点 ID 与标签**、方法 ID、原始 bit/s 读数、时延…

核对代码：HEAD `b85d68c fix: 榜单停止投影测速节点` 已删掉投影里的 `nodeId`/`nodeLabel`，现行 `PublicItem`（`src/miniapps/precision_speed/results/public_projection.rs:58`）只有 `publication_id`、`method_id`、`completed_at_ms`、`download_bps`、`upload_bps`、`latency_ms`、`published_at_ms`、`expires_at_ms`、`source`。改为：

> `items` 只含 `publicationId`、方法 ID、下载／上传原始 bit/s 读数、时延、完成／发布时间和固定 168 小时截止，`source` 固定为 `userShare`；不投影测速节点（没有节点 ID、标签、运营商或地区），也不含轮次、主体或设备字段。

其余「地区 · 节点 · 用户分享」只出现在 `decisions-2026-12-02.md:77`，是 D-06 的裁定记录本身（「采信两行版，第三行不引入」），已经是不暴露节点的表述，不改。

### 冲突 E：公网出口 IP（D-07）

`docs/wiki/precision-speed.md` 全文没有「需要用户点按查询」这类描述：「自查本次连接的公网出口」一节讲的是 Hub 端点（默认 `503`、开关、限额），与「小程序是否默认展示出口 IP」无关；`:32` 的「点按」是讲候选请求时机，也不是出口 IP。因此 wiki 不改。

在 `api-integration-audit.md:69` 的小程序现状列补了 D-07 的结论，免得读者以为还要先点一下：

> 默认关闭。小程序网络详情默认展示出口 IP（D-07 裁定），不需要用户先点按查询；它改用可配置的第三方源（…），不经过 Hub。

### 额外：`integration-status.md` 的过期诊断

`integration-status.md:48-52` 把候选 `503` 归因为「没有『已批准 + 当前健康』的节点；需要…**节点准入**…」。现行链路没有节点准入（旧准入任务已退役，见 wiki「新版选站与采集桥接」），真实原因是证据过期。改为按 T35 的口径记录（四个作业 `run_on_start: false`、无人启动调度、最后一轮健康证据过期 250–358 分钟），并链到新增的「本机联调前的证据准备」；`:69` 的 P0 行「目录采集 + 节点准入 + 健康作业」改为「目录采集 + 桥接 + 健康作业（证据准备）」。

### 额外：API 计数漂移（`api-integration-audit.md` 内部自相矛盾）

`scripts/check-api-docs-counts.py` 在 HEAD 上就失败（`docs/api/README.md:17` 声明 41 条路径、55 个操作）。脚本遇到第一个失败就抛错，把 `api-integration-audit.md` 里同一类的错误挡住了；我修了报告里在可写范围内的三处：

| 位置 | 原文 | 实际（生成物） | 改为 |
| --- | --- | --- | --- |
| `api-integration-audit.md:99` | 成绩榜单标签 10 条路径、14 个操作 | 9 条路径、12 个操作 | 9 条路径、12 个操作 |
| `api-integration-audit.md:103` | 客户端册 40 路径/53 操作 | 客户端册 39/51（40/53 是两册合计） | 客户端册 39 路径/51 操作 |
| `api-integration-audit.md:109` | 静态枚举 `openapi.json` 得到 40 路径 / 53 操作 | 39 路径 / 51 操作 | 39 路径 / 51 操作 |

验证：把 `docs/api/README.md:17` 的那一个数字在 `/tmp` 副本里改对后，`python3 -B scripts/check-api-docs-counts.py --repo-root /tmp/cc` 全绿通过（`API 文档的路径与操作计数与生成物一致。`），证明修完这三处后报告侧不再有待修计数。

## 三、核实后判定「原文正确、不改」的

| 位置 | 说明 |
| --- | --- |
| `docs/wiki/precision-speed.md:125` | 「**用户无权关闭**…用户开关路由 `GET/PUT /me/results/reporting` 与旧 `/me/results/reporting-consent` 都已删除，均返回 `404`」——`用户开关` 指的是已删除的旧路由，表述正确。 |
| `docs/api/README.md:128,131` | 同上，用「用户开关」描述被删除的 `/me/results/reporting` 与作废的 `reporting` 动作，正确（且不在可写范围）。 |
| `docs/miniapps/precision-speed/decisions-2026-12-02.md:5,11,16,20` | D-01 裁定记录本身，必须保留「用户开关」字样才能说明推翻的是什么。 |
| `docs/miniapps/precision-speed/api-integration-audit.md:68` | 「话题搜索与话题聚合读…话题页与发布页话题选择器仍走旧云」——这是**前端页面**现状，与「Hub 已交付话题写/读」不冲突；只在 `:99` 补了 Hub 侧交付事实。 |
| `api-integration-audit.md:80`（社区配图）、`:82`（帖子内测速附件） | 「能力未交付」正确，与 `input.rs` 的 `422 not_implemented` 一致，保留。 |
| `api-integration-audit.md:17,18,28,94` | 39/51、1/2、社区 14/18、成绩榜单等计数经核对与生成物一致，保留（我仅改了 `:99,103,109`）。 |
| `api-integration-audit.md:101,102` | 记录「基线已更新到 `Hub dev@b17444b`」「`stage-handoff.md` 第三节是冻结快照」——历史记录，保留。 |
| `docs/miniapps/precision-speed/t21-doc-fixes-report.md:18` | T21 的历史改动记录（当时的表述），不改。 |
| `docs/miniapps/precision-speed/design-conflicts-audit.md` | 冲突清单本身，C-05 已由本次修改在文档侧落实；保留原条目作为发现记录。 |
| `docs/archive/precision-speed/**` | 归档目录，不在可写范围，也不该改。 |

## 四、发现的其它冲突（本次未改，超出可写范围或应另立任务）

1. **`docs/architecture.md:14`**：「…但会持久化**经用户开关**上报的私有成绩并提供匿名榜单。」——直接违反 D-01（用户无权关闭、用户级开关已删）。**这是可写范围外唯一还活着的 D-01 反例**，建议改成「持久化上报的私有成绩」。
2. **`docs/api/README.md:17`**：「两册…合计 **41 条路径、55 个操作**」，生成物是 40/53（客户端册 39/51 + 服务间册 1/2）。这一条让 `python3 -B scripts/check-api-docs-counts.py`（`make check` 与 CI 都跑）在 HEAD 上就失败；改一个数字即可。我在 `/tmp` 副本里验证过：只改这一处，整个计数检查全绿。
3. **`docs/miniapps/precision-speed/catalog.md:80`** 仍描述「按批次 ID 返回…核对稳定节点 ID、用途、源引用、散列」的 D5 目录审计候选（`precision_speed_catalog_batch` 未注册），与 wiki「目录调度与发现通知候选」的「不属于现行 `dev`」是同一类冻结候选描述。是否需要统一打上「不属于现行包」标记，建议另立任务。
4. **`docs/miniapps/precision-speed/README.md:9`**（社区读写与维护行）：「R7 文字与作者、B2 话题已通过隔离装配与双仓回环，**未合入或开放**」——与 `docs/wiki/status.md:41`「文字社区 14 条路径 18 个操作已在标准注册」、`api-integration-audit.md:37`「举报与维护已进入标准装配」冲突。这属于「交付状态」类冲突（design-conflicts-audit C-06 的同类），范围比 T40 大，我没改。
5. **`docs/miniapps/precision-speed/README.md:12`**「网络详情…默认展示出口 IP」没有对应描述（我在 audit 里补了 D-07，README 未补）——若要求 D-07 在需求页也出现，可作为后续小改。
6. **`config/scheduler.yaml` 注释与 cron 不符**：「采集、桥接…错开一分钟」写成 1 分钟，实际是 `0 */30` 与 `30 */30`，即错开 **30 秒**。这是代码仓配置注释（不在可写范围），且它解释了「等约 1 分钟」的口语依据，我在文档里写成「等这一轮采集跑完（通常不到 1 分钟）」以回避这个不精确的说法。

## 五、验证

```sh
rg -n "用户开关|但受用户.*约束" docs/          # 仅剩：architecture.md:14（范围外）、wiki:125 与 api/README 的「已删除路由」描述、D-01 裁定记录、t16 历史记录
rg -n "举报.*旧云" docs/                        # 仅剩：audit:11/67（已同时写明 Hub 已实现）、dispatch-plan:275（C4 计划）、t21 历史记录、archive
rg -n "地区 · 节点|节点 · 用户分享" docs/       # 仅剩 decisions-2026-12-02.md:77（不暴露节点的裁定本身）
```

- 相对链接：新增/修改文件的全部 `](…)` 目标文件都存在；新增锚点 `#本机联调前的证据准备`、`#匿名选站`、`#微信双栏同步作业` 均命中。检查器对 `#L219` 这类 GitHub 行锚报「missing anchor」，属仓内既有写法，不是断链。
- `python3 -B scripts/check-api-docs-counts.py`：仍因 `docs/api/README.md:17`（范围外）失败；在补上该数字的副本上全绿。
- 未运行 cargo 相关门禁：本次只改文档，未触及源码、OpenAPI 生成物或测试。
