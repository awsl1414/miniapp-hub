# Precision Speed 设计冲突审计（T18）

**审计基线：** Hub `975754c`（分支 `awsl1414/t18-conflict-audit`）、小程序仓 `/home/logan/Desktop/workspaces/WeChatProjects/precision-speed` `ff1fac4`。只读审计，未修改任何源码、配置或既有文档；本文件是唯一产出。

**方法与边界：** 逐项对照文档、OpenSpec 主规格/活动变更、Hub 代码与配置、小程序仓活动规格与消费端实现。结论附文件:行号或命令输出。区分「真冲突」（互斥或可观察行为不一致）与「表述差异」；已标注退役/作废/冻结的历史段落、未实施的提案、测试替身与生产实现的差异不计为冲突，见文末「已核查但不计为冲突」。未运行真机、生产、外部微信或节点请求。

## 冲突清单（按互斥性与影响面排序）

### C-01 成绩“保存写入口”在标准路由中不存在，文档却描述为“缺登记返回 503”

- **冲突类型**：文档 vs 代码
- **位置 A**：`docs/wiki/precision-speed.md:87`「成绩路由还要求部署在 `settings.products.precision_speed.results_deployment_env`…缺失时本人读写与榜单都返回 `503`。写入口、出版物预览与删除另要求该应用在…已批准的用途政策与节点登记」；`docs/wiki/precision-speed.md:98`「缺少已批准用途登记时，删除、公开预览、公开、撤回与匿名比较都返回 `503 service_unavailable`」；`docs/api/README.md:127`「保存、删除、公开与撤回依赖…已批准的用途政策；缺任一登记时写入口返回 `503 service_unavailable`」
- **位置 B**：`src/controllers/miniapps/precision_speed_results.rs:72-89` 的 `routes()` 只注册 `GET /me/results`、`GET /me/results/receipts/{action}/{key}`、`GET|DELETE /me/results/{resultId}`、`PUT /me/results/{resultId}/claim`、`POST /me/results/{resultId}/claim-previews`、`PUT|DELETE /me/results/{resultId}/publication`、`GET /me/results/{resultId}/publication-preview`、`GET /leaderboard`、`POST /leaderboard/comparisons`；`docs/api/openapi.json` 中 `precision-speed` 共 31 个操作，无任何保存操作（`PUT /results/{roundId}` 未导出）。`Results::save`（`src/miniapps/precision_speed/results/production/mod.rs:533-610`）在 `src/controllers/`、`tests/`、`examples/` 中均无调用方；`private_store/tests.rs` 调用的是内部 `LockedSubject::save`，不是 `Results::save`。
- **是否互斥**：是。二选一：要么存在“保存写入口且缺登记时 503”，要么根本无保存路由（实际为无路由）。
- **影响**：客户端上报成绩只能落空；任何按文档验证“保存 → 503 闭锁”的验收会直接得到 404/无路由，无法区分“缺登记”和“未实现”。新合同的 `PUT /results/{roundId}` 也尚未接线。
- **建议**：以代码为准，把这两处改为“标准路由尚未提供成绩保存入口；`Results::save` 仅在隔离测试可达”，并在 `tasks.md` 标记为未交付；新合同接线后再恢复描述。
- **证据**：`grep -n '\.add("' src/controllers/miniapps/precision_speed_results.rs` 输出 7 条 `.add(...)`；`python3` 枚举 `docs/api/openapi.json` 得 `precision-speed` 31 个操作、`PUT` 仅 `claim` 与 `publication`；`grep -rn '\.save(' src/controllers` 与 `tests` 均无命中（exit 1）。另注：`src/app.rs:284` 无条件注册成绩路由，因此“路由存在但缺保存操作”不影响 404 判定。

### C-02 吞吐传输协议：前端活动规格写“WSS 下载和上传”，实现与 T5 实测为 HTTPS

- **状态**：已修复（2026-12-02）。口径采信 T2/T5 与两端实现：时延走 WSS，下载/上传走 HTTPS。前端仓提交 `841b602` 修订 `proposal.md`、`specs/network-speed-test/spec.md`、`design.md`，同时把 C-03 的同主机同端口约束补进设计 URL 规则。
- **冲突类型**：跨仓契约 / 规格 vs 代码
- **位置 A**：小程序仓 `openspec/changes/add-network-speed-test/proposal.md:10`「锁站后走获准 WSS 测下载和上传…不降级成 HTTP 吞吐」；`openspec/changes/add-network-speed-test/specs/network-speed-test/spec.md:63`「通过 wx.connectSocket 到锁定站点完成 WSS 下载和上传」
- **位置 B**：Hub `docs/wiki/precision-speed.md:58`「延迟走 `wss://…/ws`…下载走 `GET /download?size=N`，上传走 `POST /upload`」；`openspec/changes/extend-precision-speed-throughput-endpoints/specs/precision-speed-testing/spec.md:7` 要求 `downloadUrl`/`uploadUrl` 为 HTTPS；小程序实现 `src/platform/wechat/measurement-adapter.ts:5-17,290-297,424-431` 用 `wx.request` 走 `/download`、`/upload`，仅延迟用 WS。前端自己的 `transport-decision.md:54-58` 也已写 HTTP。
- **是否互斥**：是。同一测量不能既“WSS 承载吞吐”又“HTTPS 承载吞吐”。
- **影响**：按前端活动规格实现会拿不到吞吐数据，或与已实现的 V2 适配器冲突；两仓验收场景无法对齐。
- **建议**：采信 T2/T5 与两端实现的 HTTP 口径；修订前端 `proposal.md` 与 `network-speed-test/spec.md`，保留 `transport-decision.md` 的旧走法说明为历史。
- **证据**：`grep -n "WSS 下载和上传\|走获准 WSS"` 命中上述两行；`measurement-adapter.ts` 注释与 `request()` 调用，`transport.ts` 为旧 HTTP 三元组。

### C-03 端点契约：Hub 只要求“同主机”，客户端要求“同主机同端口”

- **状态**：已修复（T19，2026-12-02）。范围限定为 socket/download/upload；control 端口独立性为既有设计，保持不变。
- **冲突类型**：跨仓契约
- **位置 A**：Hub `openspec/changes/extend-precision-speed-throughput-endpoints/specs/precision-speed-testing/spec.md:7`「三类端点 MUST 同属一个完整多标签 DNS 主机」；`src/miniapps/precision_speed/catalog/publication_gate.rs:145-155` 的 `validated()` 只比较 `endpoint.host != socket.host`
- **位置 B**：小程序仓 `src/platform/wechat/measurement-adapter.ts:99-106` 的 `hasSameAuthority` 要求 `socket.effectivePort === download.effectivePort === upload.effectivePort`，且 `authorize` 在 543-547 行据此拒绝整条候选；前端活动设计 `openspec/changes/add-network-speed-test/design.md:53` 又写「端口可按真实用途不同」
- **是否互斥**：是。Hub 若下发同主机不同端口的节点，客户端会整条丢弃；而前端设计文本允许不同端口。
- **影响**：当前采集桥接经 `node.rs:42-47` 的 `same_authority` 恰好保证同端口，线上暂不触发；但一旦放宽采集或换来源，Hub 仍视为合格、客户端全部拒收，候选表面 200 实际不可用。
- **建议**：统一为“同主机同端口”，在 Hub 规格与 `validated()` 增加端口约束（或明确客户端放宽）；同步修订前端 `design.md:53`。T5 实测即为同端口 `51090`。
- **证据**：`grep -n "effectivePort === download"`；`grep -n "endpoint.host != socket.host"`；`grep -n "same_authority" src/miniapps/precision_speed/catalog/web_job/node.rs`。

### C-04 前端成绩规格仍要求“独立同意后私存”与 `consentRevision`，Hub 新合同为默认上报 + 开关

- **冲突类型**：跨仓契约 / 规格 vs 代码
- **位置 A**：小程序仓 `openspec/changes/add-mini-program-experience/specs/speed-test-history/spec.md:20`「起测前固定…有效同意代次和期限…只有该上下文持续有效…才自动私存」；`specs/mini-program-shell/spec.md:98`「独立同意后才向 Hub 私存」；`src/features/result-reporting/contracts.ts:37-40` `SaveBody` 含 `consentRevision`，`original-round.ts:263` 实际发送该字段
- **位置 B**：Hub `openspec/changes/add-precision-speed-result-reporting/design.md:7,62,78`「默认开启且不要求逐轮同意」「`SaveBody={summary}`」「关闭期间保存返回 `{outcome:"disabled"}`」；`docs/miniapps/precision-speed/dispatch-plan.md:16,21` 为用户最终决定
- **是否互斥**：是。前端规格要求“先同意才上报”，Hub 新合同要求“默认上报，仅公开上榜逐条确认”。
- **影响**：前端不更新就会在上报前要求同意，违背用户裁定；即使后端改造完成，前端仍会带已删除的 `consentRevision` 而被 422。
- **建议**：以 2026-12-02 用户决定为准，修订前端 `speed-test-history`、`mini-program-shell` 与 `result-reporting/contracts.ts`；Hub 侧代码改造按 `tasks.md` 1.1-1.4 另行推进。
- **证据**：Hub `README.md:11` 已注明“前端仓活动规格尚未随该修订更新”；`grep -rn "consentRevision"` 命中前端契约与发送路径。

### C-05 成绩上报开关：同一规划文档“不新增功能开关”与最终决定“用户可关闭”互斥

- **冲突类型**：文档 vs 文档
- **位置 A**：`docs/miniapps/precision-speed/product-and-node-plan.md:30`「成绩自动上传 | 不新增客户端或部署侧的功能开关；隐私告知和必要授权仍适用」；同页 `:17`「**取消成绩自动上传开关。**…都默认上传到 Hub」
- **位置 B**：`docs/miniapps/precision-speed/dispatch-plan.md:16`「设用户可关闭的成绩上报开关…用户可在设置关闭」；`docs/miniapps/precision-speed/README.md:19`「用户可在设置关闭上报」；`openspec/changes/add-precision-speed-result-reporting/design.md:7,78`
- **是否互斥**：是。同一产品不能既“不提供上报开关”又“必须提供用户可关闭开关”。
- **影响**：实现者按 `product-and-node-plan.md` 会省略设置页开关；验收按新合同又会判定缺失，直接决定客户端页面与接口范围。
- **建议**：`product-and-node-plan.md` 属 T16 未同步的旧结论，采信 `dispatch-plan.md`/用户决定；修订 `:17`、`:30` 两行并注明修订日期。
- **证据**：两行原文见上；`git log -1 -- docs/miniapps/precision-speed/dispatch-plan.md` 为 `975754c docs: 成绩上报改为默认上报与配置开关`，该提交未触及 `product-and-node-plan.md`。

### C-06 双栏读取与健康/计量写入口的“交付状态”在文档间互相矛盾

- **冲突类型**：文档 vs 文档 / 文档 vs 代码
- **位置 A**：`docs/wiki/status.md:37`「微信双栏读取仍未交付」；`docs/miniapps/precision-speed/README.md:9`「真实健康／计量写入口和微信双栏读取尚未交付」；`docs/miniapps/precision-speed/dispatch-plan.md:13` 同；`docs/miniapps/precision-speed/product-and-node-plan.md:7`「仍缺微信双栏自动读取、真实健康／计量写入」
- **位置 B**：`docs/wiki/precision-speed.md:5`「微信双栏读取的写入口 `precision_speed_domain_sync` 已接入但默认关闭、只在回环替身上验证…健康与计量的真实测量写入口已在 T8 交付但默认关闭」；同页 `:28,196,208`；代码 `src/app.rs:305-308` 已注册 `precision_speed_web_job`、`precision_speed_catalog_bridge`、`precision_speed_health_measure`、`precision_speed_domain_sync`；交付证据 `docs/miniapps/precision-speed/t9-domain-sync-verification.md`、`t8-health-writer-verification.md`
- **是否互斥**：是。同一能力不能同时“未交付”和“已交付、默认关闭、仅回环验证”。
- **影响**：状态页和需求页会把已具备的生产装配判为缺失，误导发布评估与用户手测计划；也会掩盖真正缺口（真实 AppID、真实节点未启用）。
- **建议**：统一为“写入口已交付、默认关闭、仅回环验证；真实 AppID/节点与生产调度未验收”。修订 `status.md:37`、`README.md:9`、`dispatch-plan.md:13`、`product-and-node-plan.md:7`。
- **证据**：`git log --oneline` 中 `d480e4b feat: 新增精准测速健康与计量写入作业`、`cb18b51 feat: 接入微信域名双栏读取与发布事实同步` 均早于当前 HEAD；`grep -n "PrecisionSpeedDomainSync\|PrecisionSpeedHealthMeasure" src/app.rs`。

### C-07 调度作业数：多处文档写“三个作业”，`scheduler.yaml` 实为四个（漏 `precision_speed_domain_sync`）

- **冲突类型**：配置 / 文档 vs 代码
- **位置 A**：`docs/wiki/precision-speed.md:17`「`config/scheduler.yaml` 已登记三个作业，采集、桥接、健康测量依次错开」；`docs/miniapps/precision-speed/catalog.md:14`「登记三个作业」及 :16-20 表格只列三项；`docs/miniapps/precision-speed/verification.md:24`「核对三个作业的调度」；`docs/wiki/configuration.md:76`「登记了精准测速的网页采集、桥接与健康测量作业」；`docs/platform-configuration.md:3`「只登记…采集与桥接作业」；`docs/architecture.md:58`「登记了…网页采集与桥接作业」
- **位置 B**：`config/scheduler.yaml:5-28` 登记四项：`precision_speed_web_job`、`precision_speed_catalog_bridge`、`precision_speed_health_measure`、`precision_speed_domain_sync`
- **是否互斥**：是（数量与作业集合不一致，不是措辞）。
- **影响**：运维照文档核对调度会漏启 `domain_sync`，候选因双栏缺失持续 503；`tests/requests/precision_speed_candidates_cli.rs:80-96` 明确断言列表含该作业，文档与测试也冲突。
- **建议**：全部补为四项，并注明 `domain_sync` 是双栏事实的唯一写入口；`catalog.md` 表格补一行。
- **证据**：`grep -c run_on_start config/scheduler.yaml` → 4；`grep -n "precision_speed_domain_sync" config/scheduler.yaml` → 第 25-27 行。

### C-08 离线 IP 归属使用已删除的 `settings.platform.speed_test_candidates` 键

- **冲突类型**：配置
- **位置 A**：`docs/wiki/precision-speed.md:263-267` 的现行 YAML 示例：
  ```yaml
  settings:
    platform:
      speed_test_candidates:
        ingress: direct
        xdb_directory: /opt/miniapp/data/ip-example
  ```
- **位置 B**：`src/platform/settings.rs:57-68` 的 `PlatformSettings` 为 `deny_unknown_fields`，字段只有 `apps`、`private_files`、`notifications`、`redis`、`code_exchange_timeout_ms`（其中 `code_exchange_timeout_ms` 已在 T120 随网络超时统一删除）；`docs/miniapps/precision-speed/integration-status.md:23` 明确「删除 `settings.platform.speed_test_candidates`：这是旧平台字段」；现行键位于 `settings.products.precision_speed.candidates`（`src/miniapps/precision_speed/candidates.rs:29-41`、`docs/miniapps/precision-speed/ingress.md:7`）
- **是否互斥**：是。照抄会导致配置预检失败、进程拒启。
- **影响**：启用离线归属的运维步骤完全不可执行；也是“文档要求但代码不认”的配置键。
- **建议**：改为 `settings.products.precision_speed.candidates` 下的 `ingress`、`trusted_proxies`、`xdb_directory`；删除旧示例。
- **证据**：`deny_unknown_fields` 见 `settings.rs:58`；`integration-status.md:22-24` 记录同类旧键会让预检报“平台设置格式无效”。

### C-09 文档称顶层 `precision_speed_catalog` 承载采集参数，实际为 `settings.products.precision_speed.catalog`

- **冲突类型**：配置 / 文档 vs 代码
- **位置 A**：`docs/platform-configuration.md:3`「同层的 `telemetry` 配置遥测，`precision_speed_catalog` 现在只承载网页采集作业参数（`timeout_ms`、`concurrency`）」
- **位置 B**：`src/platform/settings.rs:26-34` 顶层 `Settings` 仅接受 `products`、`platform`、`telemetry`；采集参数由 `src/miniapps/precision_speed/catalog/mod.rs:35-51` 从 `settings.products.precision_speed` 读取；`config/development.yaml:43-48` 的实际键为 `settings.products.precision_speed.catalog`；`docs/miniapps/precision-speed/integration-status.md:22` 也记录写入顶层 `settings.precision_speed_catalog` 会被「平台设置格式无效」拒绝
- **是否互斥**：是（键位置二选一）。
- **影响**：部署按该页放置参数会直接拒启；与 `wiki/configuration.md:63` 的正确表述（`settings.products.precision_speed.catalog`）互相矛盾。
- **建议**：修订 `platform-configuration.md:3` 为产品命名空间下的 `catalog`。
- **证据**：`sed -n '26,34p' src/platform/settings.rs`；`sed -n '43,48p' config/development.yaml`。

### C-10 已归档主规格仍描述旧候选契约（CN.csv、`snapshot_version`、`network_type`、`/hello`）

- **冲突类型**：规格 vs 代码
- **位置 A**：`openspec/specs/precision-speed-testing/spec.md:7`「响应字段是 `snapshot_version`，每个候选含 `ping_url`、`download_url`、`upload_url`，查询键含 `network_type`」；`:13`「首期候选目录 MUST 来自…`CN.csv`」；`:27` 健康任务只探测 `/hello`；`:65`「可选查询参数为 `network_type`、`has_system_proxy`、`use_ip_hint`」
- **位置 B**：实现为 `version`/`snapshotVersion`/`asOfMs`/`expiresAtMs` 与 `socketUrl`/`downloadUrl`/`uploadUrl`/`control`/`budget`（`src/miniapps/precision_speed/catalog/publication_gate.rs:13-53`）；查询键只接受 `has_system_proxy`、`use_ip_hint`，其他键 422（`src/controllers/miniapps/precision_speed.rs:40-45,57-90`）；目录来自 `nodes-api.speedtest.cn`（`src/miniapps/precision_speed/catalog/web_job/source.rs:20-31`）；健康测量为 WS 延迟 + HTTP 吞吐（`src/miniapps/precision_speed/catalog/health.rs:639-770`）
- **是否互斥**：是。字段名、查询键、来源与健康口径全部互斥。
- **影响**：主规格是“已交付行为”的正式记录，却与现行二进制不符；以主规格评审或归档任何变更都会得出错误结论（例如携带 `network_type` 应被接受）。
- **建议**：`add-precision-speed-testing` 与 `extend-precision-speed-throughput-endpoints` 收口归档时整体同步主规格；在归档前，主规格至少加“现行实现见活动变更”的醒目提示。
- **证据**：`grep -n "snapshot_version\|ping_url\|network_type\|CN.csv" openspec/specs/precision-speed-testing/spec.md`；`python3` 核对 `openapi.json` 中候选字段为 camelCase。

### C-11 已归档社区主规格称“标准启动不装配社区”，代码标准启动无条件挂载

- **冲突类型**：规格 vs 代码
- **位置 A**：`openspec/specs/precision-speed-community/spec.md:5`「在受控装配中支持…标准启动不装配社区」；`:11`「只对已登记、启用且受控装配已开放社区能力的 `{app}` 提供服务」
- **位置 B**：`src/app.rs:281` 无条件 `.add_route(precision_speed_community::routes(resolve_community))`；`src/app.rs:110-116` 按 `product: precision-speed` 解析绑定；`docs/miniapps/precision-speed/api-integration-audit.md:32,90` 明确“社区路由无条件注册，只对声明产品的应用生效”；`docs/api/README.md:87`
- **是否互斥**：是（受控装配 vs 标准装配）。
- **影响**：主规格与实际路由门不符，归档或审查会误判社区可用面；也影响“停用社区”的正确操作（应是解除产品绑定，不是撤掉受控注入）。
- **建议**：随 `add-precision-speed-community` 归档同步主规格；在此之前加“现行实现为标准装配”的提示。
- **证据**：`grep -n "precision_speed_community::routes" src/app.rs` → 281；`grep -n "标准启动不装配社区" openspec/specs/precision-speed-community/spec.md` → 5。

### C-12 前端产品文档称“结果不写入历史”，前端已保留 V1 本机历史（Hub 文档同步沿用旧口径）

- **冲突类型**：文档 vs 代码 / 跨仓
- **位置 A**：小程序仓 `docs/product/precision-speed.md:55`「结果不写入历史，不用于排行对比、公开或社区附件」；`:80`「Hub 当次结果不写入、不占容量」；Hub `docs/miniapps/precision-speed/api-integration-audit.md:45` 表格末列「现行版本只展示本轮结果，不上报、不写本机历史」；`docs/miniapps/precision-speed/README.md:12` 同
- **位置 B**：小程序仓 `src/platform/wechat/speed-test-runtime.ts:2,41` 注入 `localSpeedHistory`；`src/platform/speed-test/home-v1.ts:33-44` 在 `retainCompletion` 中写本机历史；前端活动规格 `openspec/changes/add-mini-program-experience/specs/speed-test-history/spec.md:11`「自动保留最近 100 条完整同站成功成绩」
- **是否互斥**：是（写/不写本机历史）。
- **影响**：产品文档与验收步骤会让用户/测试者认为本机历史不应增长；实际每轮完整 V1 成绩都会落本机，影响“零历史”断言与退云验收。
- **建议**：以代码与历史规格为准，修订前端产品文档与 Hub 两处状态描述；区分“Hub 远端不上报/不新增”与“本机自动保留”。
- **证据**：`grep -n "localSpeedHistory\|retainCompletion"`；Hub 文档原文见上。

### C-13 Hub 报告称前端“无页面接线”，前端代码已按门控接线排行/历史/社区

- **冲突类型**：跨仓文档 vs 代码
- **位置 A**：`docs/miniapps/precision-speed/integration-status.md:35-44`「客户端消费层代码齐全，但没有任何页面把它们绑定到 Hub」；表内「排行…`composeAnonymousRankingPage` 未传 `trusted`」「历史…无 `bindHubHistoryResults()` 调用」「社区…页面仍走 `cloudRuntime`」；`:58`「`V1MeasurementAdapter` 在生产代码中没有实现，只有测试替身」
- **位置 B**：小程序仓 `src/app.vue:11` 调用 `ensureHubTrustedRuntime()`，`src/platform/wechat/hub-runtime.ts:41-47` 在门控开启时 `bindResults()`/`bindTopics()`；`src/pages/ranking/index.vue:14,32` 传入 `hubTrustedRankingPorts`；`src/features/community-author/sources.ts:42-60` 门控开启走 Hub R7；`src/platform/wechat/measurement-adapter.ts` 为生产测量适配器（提交 `fd899f3 feat: 实现微信测速测量适配器`，晚于该报告基线 `48d0e41` 4 个提交）
- **是否互斥**：是（“未接线”与“已门控接线”不能同时成立）。
- **影响**：集成状态被低估，排期会重复实现已有接线；也会误判“默认构建零请求”的边界（门控关闭时确实闭锁，但代码路径存在）。
- **建议**：以当前前端 HEAD 更新该节，明确“已接线、默认门控关闭、未真机验收”；若需保留旧基线，标注“截至 48d0e41”。
- **证据**：`git -C .../precision-speed log --oneline 48d0e41..HEAD` 含 `e611c9f`、`fd899f3`；`grep -n ensureHubTrustedRuntime src/app.vue`；`grep -n hubTrustedRankingPorts src/pages/ranking/index.vue`。

### C-14 架构文档称 Hub“不托管榜单/不保存成绩”，成绩与榜单已是标准路由

- **冲突类型**：文档 vs 代码
- **位置 A**：`docs/architecture.md:14`「客户端直连获准节点；Hub 不代理测速字节，不托管本机历史或榜单」；`docs/wiki/precision-speed.md:58`「Hub 不代理传输，也不保存成绩或授予报送资格」
- **位置 B**：`src/app.rs:284` 注册 `precision_speed_results::routes()`；`src/controllers/miniapps/precision_speed_results.rs:88-89` 注册 `/leaderboard` 与 `/leaderboard/comparisons`；私有成绩存储见 `src/miniapps/precision_speed/results/private_store.rs` 与 `docs/api/README.md:115-129`
- **是否互斥**：是。Hub 现已保存私有成绩并提供匿名榜单。
- **影响**：架构阅读者会误判数据归属与隐私边界；与“成绩私存/上榜”的规格、OpenAPI 冲突。
- **建议**：修订为“Hub 不代理测速字节、不托管客户端本机历史；私有成绩与公开榜单由 Hub 持久化”。
- **证据**：`grep -n "precision_speed_results::routes" src/app.rs`；`python3` 枚举 `openapi.json` 得 `/leaderboard` 操作。

### C-15 归属推荐入口：文档描述单轮归属选择，前端已固定关闭且目标合同删除该入口

- **冲突类型**：文档 vs 代码 / 跨仓
- **位置 A**：`docs/wiki/precision-speed.md:81`「只有用户选择归属推荐时才传归属同意」；`docs/miniapps/precision-speed/api-integration-audit.md:45`「『按出口归属推荐并测速』才传 `use_ip_hint=true`」；小程序仓 `docs/product/precision-speed.md:58`「选择按出口归属推荐时…」
- **位置 B**：小程序仓 `src/platform/wechat/speed-test-runtime.ts:42` `readIpHintConsent: () => false`，无归属选择入口；Hub 目标合同 `docs/miniapps/precision-speed/dispatch-plan.md:14`「首页只保留开始测速，归属改为隐私设置内默认关闭的可撤回授权…不提供手选节点」
- **是否互斥**：否（属可观察行为与文档描述不一致；不是两套互斥设计，而是文档未随实现更新）。
- **影响**：验收“归属同意”步骤在前端无入口可走；测试会误以为存在单轮推荐按钮。
- **建议**：修订文档为“归属默认关闭，当前构建恒不传 `use_ip_hint`；后续在隐私设置提供可撤回授权”。
- **证据**：`grep -n "readIpHintConsent" src/platform/wechat/speed-test-runtime.ts` 与前端页面无归属按钮。

### C-16 配置文档缺必填秘密：`community_cursor_key_env` 与 `results_deployment_env`

- **冲突类型**：配置（代码要求但文档未写）
- **位置 A**：`docs/wiki/configuration.md`（全页无 `community_cursor_key_env` / `results_deployment_env` 记录）；`.env.example` 无 `MINIAPP_COMMUNITY_CURSOR_KEY` / 成绩部署秘密
- **位置 B**：`src/miniapps/precision_speed/startup.rs:68-84`——存在启用的 precision-speed 应用时，缺 `community_cursor_key_env` 直接拒启；`src/miniapps/precision_speed/startup.rs:76-84,128-150` 的 `results_deployment_env` 决定成绩路由是否装配（缺失返回 `Unavailable`）；`docs/miniapps/precision-speed/integration-status.md:26-27` 与 `docs/wiki/precision-speed.md:87,284` 有零散说明
- **是否互斥**：否（文档缺项，不涉及二选一）。
- **影响**：按 `configuration.md` 配好应用后启动，会因缺游标秘密拒启；成绩与榜单会静默 503。
- **建议**：在 `configuration.md`「本机配对示例」与常用项速查补这两项，写入 `.env.example` 占位并说明生成要求（独立、Base64、解码 ≥32 字节）。
- **证据**：`grep -n "community_cursor_key_env\|results_deployment_env" docs/wiki/configuration.md .env.example` 无命中；`sed -n '68,84p' src/miniapps/precision_speed/startup.rs`。

### C-17 Hub 接入报告称“客户端无 Hub Bearer/PATCH/DELETE 通道、社区页面仍走 cloudRuntime”，前端已具备这些通道

- **冲突类型**：跨仓文档 vs 代码
- **位置 A**：`docs/miniapps/precision-speed/api-integration-audit.md:113`「现有 Hub 传输通道…只支持 `GET` 和带二进制体的 `POST`…标准册里的 `PATCH`、`DELETE` 操作和 Bearer 会话在客户端尚无可用通道」；`:110`「无 `VITE_*HUB*` 之外的 Hub 配置、无 Hub Bearer/JSON 客户端」；`:53`「现有页面继续走 `wx.cloud.callFunction…`」
- **位置 B**：小程序仓 `src/platform/hub/transport.ts:8` 的 `HubHttpRequest['method']` 为 `GET|POST|PUT|DELETE`，`:67-68` 调用 `/me` 与 `/sessions/current`；`src/features/history/hub-results-client.ts:284,330` 已发 `DELETE`；`src/platform/hub/index.ts:52` 的 `createHubSessionClient` 持有 Bearer；`src/features/community-author/sources.ts:42-60` 门控开启时社区读写走 Hub R7
- **是否互斥**：是（“无通道”与“已有通道并使用”互斥）。
- **影响**：该报告是双仓接线的权威输入；据此会低估前端能力、重复实现，并沿用“换地址不足以迁移”的旧结论。
- **建议**：按前端当前 HEAD 更新第 110、113 行；第 53 行改为“社区文字/作者已门控切 Hub，媒体、举报与维护仍走 cloudRuntime”（`src/features/moderation/runtime.ts:4`、`src/features/community-media/read-runtime.ts:7` 仍引用 `cloudRuntime`）。
- **证据**：`grep -n "method:" src/platform/hub/transport.ts` 与 `grep -n "method: 'DELETE'" src/features/history/hub-results-client.ts`。

## 已核查但不计为冲突

| 对象 | 结论与依据 |
| --- | --- |
| `docs/wiki/precision-speed.md:129-256`（“目录更新与回退（已退役）”“目录调度与发现通知候选”“历史节点健康检查”） | 段落已显式标注“已退役/不属于现行 dev/仅历史参考”，其中的 `sync_enabled`、`health_enabled`、`precision_speed_catalog` 属历史操作，不报为现行冲突。 |
| `docs/api/multi-miniapp-design.md:24-25` 的 `PUT /precision-speed/me/results/{roundId}` 与独立同意 | 页面首行明确“设计建议，未实施…不是客户端契约”，属未实施提案，不算冲突（C-01 的现行路由缺失另计）。 |
| `docs/miniapps/precision-speed/r7-runtime-verification.md:13` 的 `capabilities.precision_speed_community` 键、`r7-b2-runtime-verification.md:14` 的“缺配置时不注册社区” | 这是基于 `f024ee4` 的冻结候选证据快照，非现行装配说明；现行代码使用 `settings.products.precision_speed.community_cursor_key_env`（`startup.rs:26-41`）并无该能力键。建议引用时加“历史快照”前缀，但不作为现行冲突。 |
| 小程序仓 `openspec/changes/add-network-speed-test/transport-decision.md:57`（上传接受 `201 + size=<N>`）、`:25-26` 旧 `snapshot_version` 样例 | 该页与 `design.md:5` 均声明“只记录旧冻结走法，不作现行实施或验收指令”；现行实现为 200 + `upload size:<N>`（`measurement-adapter.ts:506-514`），差异属有意保留的历史证据。 |
| `src/miniapps/precision_speed/community/media/**` 未挂进模块树 | `community/mod.rs:1-6` 无 `mod media`，与 `api-integration-audit.md:78` 的“没有挂进模块树”一致；属未交付代码，不是文档冲突。四笔媒体表已由 `cdce305` 登记进 `migration/src/lib.rs:92-95`，而 `b3-media-lifecycle-verification.md:22,37` 仍写“临时注册/正式装配不注册”，属历史验收时点，不报为现行冲突。 |
| Hub 已作废的 consent 合同（`consent_required`、`consentRevision`、四张登记表） | 文档 `design.md:92-101`、`wiki:101` 已标注“已作废/代码待改”；属已记录的在途改造，不重复报为冲突（其前端残留见 C-04）。 |
| 测试替身预算 `DEFAULT_BUDGET=65,536`（`catalog/bridge.rs:110-118`）与前端示例预算一致 | 文档、前端解析与 Hub 投影同一量级；不冲突。生产预算取端点事实并经产品上限收窄（`publication_gate.rs:85-103`），与文档口径一致。 |
| `add-precision-speed-community/tasks.md` 全部未勾，而社区路由已标准注册 | 已登记的 14 路径/18 操作与 OpenAPI 计数一致（`python3` 核对），任务未勾反映“本阶段整体验收未完成”（真实维护、清扫、前端 C2 未签），不是路由与文档的互斥冲突；`status.md:41` 与 `api-integration-audit.md:37` 已记录实际状态。 |

## 建议处理顺序

### 必须用户决策的（产品/合规取舍）

1. **C-03 同端口约束**：已于 T19（2026-12-02）采信“Hub 保证 socket/download/upload 同主机同端口”，`validated()` 与活动规格已收紧；control 入口保持同主机、端口由 requestdomain 精确登记。前端 `design.md:53` 的同步另行派发。
2. **C-04 / C-05 上报开关与同意模型的前端落地**：确认前端设置页开关的文案、默认值与“关闭后不补传”的用户告知；这决定前端规格与页面范围。
3. **C-13 前端接线状态口径**：确认是否以“已门控接线、默认闭锁、未真机”作为对外状态，避免与“未接线”二选一继续漂移。

### 可直接修正的文档错误

1. C-01 保存写入口不存在（`wiki:87,98`、`docs/api/README.md:127`）。
2. C-02 前端活动规格的 WSS 吞吐表述 —— 已修复（前端 `841b602`）。
3. C-06 双栏/健康写入口的交付状态（`status.md:37`、`README.md:9`、`dispatch-plan.md:13`、`product-and-node-plan.md:7`）。
4. C-07 调度作业数 3→4 及 `domain_sync` 行（六处文档）。
5. C-08 离线归属配置键（`wiki:263-267`）。
6. C-09 顶层 `precision_speed_catalog`（`platform-configuration.md:3`）。
7. C-12 本机历史口径（前端产品文档与 Hub 状态页）。
8. C-14 架构文档“不托管榜单/不保存成绩”。
9. C-15 归属推荐入口描述。
10. C-16 配置文档补两项必填秘密与 `.env.example` 占位。
11. C-17 接入报告的前端通道与社区接线现状（第 53、110、113 行）。

### 需要代码改造的

1. **C-01 成绩保存入口**：按新合同实现 `PUT /results/{roundId}`（或明确不做并改文档），同时删除 `consentRevision` 依赖。
2. **C-03 端口校验**：已修复（T19，2026-12-02），在 `publication_gate::Endpoints::validated()` 对 download/upload 增加与 socket 的端口一致约束；control 入口维持同主机、端口由 requestdomain 精确登记。
3. **C-04 前端上报改造**：`SaveBody` 去掉 `consentRevision`，新增 `GET/PUT /me/results/reporting`，处理 `{outcome:"disabled"}`。
4. **C-10 / C-11 主规格同步**：随对应变更归档更新 `openspec/specs/precision-speed-testing/spec.md` 与 `precision-speed-community/spec.md`；归档前加提示。
5. **C-16 启动前置校验的文档化**：若希望缺 `community_cursor_key_env` 时给出可操作错误，可在启动错误信息中指向配置页（现为固定错误串）。

---

**未覆盖与限制：** 未实际启动 Hub、未连接数据库/微信/节点，未运行真机或 Bruno；结论来自静态代码、配置与文档核对。C-03 的线上影响以“当前采集桥接仍强制同端口”为前提；C-13 以小程序仓 `ff1fac4` 为基线，若以 `48d0e41` 复核则该报告描述成立。
