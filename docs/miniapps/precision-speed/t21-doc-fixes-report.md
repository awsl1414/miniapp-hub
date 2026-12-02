# T21 文档冲突修正报告

**基线：** Hub `dev@3446889`（T18 审计报告提交），小程序仓 `ff1fac4`（只读核对）。本工位只改文档与 `.env.example`，未改 `src/`、`migration/` 或前端仓。

**核对方式：** 逐条回到代码、配置与前端仓确认 T18 给出的位置与事实是否仍成立；行号或结论变化的按现状改写。修正分为三类：直接改、改为历史快照、报告给编排者另排。

## 一、逐条结论

| 条目 | 改动 | 位置 | 理由 |
| --- | --- | --- | --- |
| C-02 前端 WSS 吞吐 | **未改（前端仓不归本工位）**。已在下方给出具体行与建议措辞。 | 小程序仓 `openspec/changes/add-network-speed-test/proposal.md:10`、`specs/network-speed-test/spec.md:63` | 事实：`measurement-adapter.ts` 用 `wx.request` 走 `/download`、`/upload`，仅延迟用 WS；T5 实测同端口 HTTPS。 |
| C-01 成绩保存路由 | 改。「缺已批准用途登记返回 503」改为「依赖 `results_deployment_env` 部署秘密，缺失时 503」；删去「运行代码尚未跟进」提示，改为「旧同意合同已作废、代码已按新合同实现」。 | `docs/wiki/precision-speed.md:5,9,87,102`；`docs/api/README.md:128` | T17 后 `PUT /me/results/{resultId}` 已注册（`precision_speed_results.rs:82`），OpenAPI 导出 31 个 precision-speed 操作含保存；迁移 `m20261202_030000_...reporting_prefs` 已撤除四张登记表。 |
| C-06 双栏/健康写入口交付状态 | 改。统一为「写入口已交付、默认关闭、只经回环替身验证；真实 AppID/节点与生产调度未验收」。 | `docs/wiki/status.md:37`；`docs/miniapps/precision-speed/README.md:9`；`dispatch-plan.md:13`；`product-and-node-plan.md:7` | `src/app.rs:307-308` 注册 `precision_speed_health_measure`、`precision_speed_domain_sync`；T8/T9 验收记录存在。 |
| C-07 调度作业数 3→4 | 改。六处「三个作业」改为四个，并补 `precision_speed_domain_sync` 表格行与唯一写入口说明。 | `docs/wiki/precision-speed.md:17`；`docs/miniapps/precision-speed/catalog.md:14,16-21,34`；`verification.md:24`；`docs/wiki/configuration.md:调度行`；`docs/platform-configuration.md:3`；`docs/architecture.md:58` | `config/scheduler.yaml` 实为四项，测试 `tests/requests/precision_speed_candidates_cli.rs:66,86` 断言含 `precision_speed_domain_sync`。 |
| C-08 离线归属配置键 | 改。YAML 示例改为 `settings.products.precision_speed.candidates`，并注明旧键会被 `deny_unknown_fields` 拒绝。 | `docs/wiki/precision-speed.md:263-274` | `PlatformSettings` 只认四个平台字段；候选参数在 `candidates.rs:29-41`。 |
| C-09 顶层 `precision_speed_catalog` | 改。改为 `settings.products.precision_speed.catalog`，说明顶层只接受 `products`/`platform`/`telemetry`。 | `docs/platform-configuration.md:3` | `settings.rs:26-34`；`config/development.yaml:44-48`。 |
| C-12 本机历史口径 | 改 Hub 侧三处：区分「本机自动保留」与「Hub 远端不保存本机历史」。前端产品文档未改。 | `docs/wiki/precision-speed.md:81`；`docs/miniapps/precision-speed/README.md:12`；`api-integration-audit.md:45` | 前端 `speed-test-runtime.ts:41` 注入 `localSpeedHistory`，`home-v1.ts:63` 写本机历史；规格为最近 100 条。 |
| C-13 前端页面接线（顺带） | 改。报告第三、六节按「门控开启时历史/话题/社区文字与作者/登录走 Hub，媒体/举报/维护仍走旧云」重写，旧结论标注为历史快照。 | `api-integration-audit.md:11,45,53,56-60,77,110,113` | 前端 `app.vue:11`、`hub-runtime.ts:41-47`、`ranking/index.vue:14,32`、`community-author/sources.ts:42-60`。 |
| C-14 架构文档「不托管榜单/不保存成绩」 | 改。改为「不代理测速字节、不托管客户端本机历史；持久化私有成绩并提供匿名榜单」，调度行补两个作业。 | `docs/architecture.md:14,58`；`docs/wiki/precision-speed.md:58` | `src/app.rs:284` 注册成绩路由；`/leaderboard` 已在标准册。 |
| C-15 归属推荐入口 | 改。改为「归属默认关闭，当前构建恒传 `use_ip_hint=false`，前端无单轮入口；后续隐私设置可撤回」。 | `docs/wiki/precision-speed.md:81`；`api-integration-audit.md:45` | 前端 `speed-test-runtime.ts:42` `readIpHintConsent: () => false`；`v1-round.ts:403`。注意前端仍恒定发送 `use_ip_hint=false`（`candidate-source-v1.ts:80-81`），并非「不传」。 |
| C-16 必填秘密 | 改。新增「精准测速必填秘密」一节、本机配对示例、速查行；`.env.example` 补两个占位（注释形式，不放值）。 | `docs/wiki/configuration.md`；`.env.example:18-23` | `startup.rs:110-180`：社区游标键为启动硬依赖、成绩部署秘密决定路由装配；独立大写引用校验见 `settings.rs:424-425`。 |
| C-17 Hub 报告的前端通道结论 | 改。改为「已具备 GET/POST/PUT/DELETE 与 Bearer 通道、已发 DELETE；社区文字/作者门控走 Hub R7；媒体/举报/维护仍走 cloudRuntime」。 | `api-integration-audit.md:53,77,110,113` | 前端 `platform/hub/transport.ts:8,67-68`、`hub-results-client.ts:284,330`、`platform/hub/index.ts:52`、`community-author/sources.ts:42-60`。 |

## 二、未改及原因

- **C-02**：小程序仓不归本工位。建议改法见第三节。
- **C-03、C-04、C-05、C-10、C-11**：属产品/安全取舍或 OpenSpec 归档同步，不在 T21 文档修正范围；C-05 的 `product-and-node-plan.md:17,30` 与 C-04 前端规格交由编排者安排。
- **C-13 单列**：本任务清单未列，但 C-17 的同一节需要修正，故一并按前端现状改写，未额外扩大范围。
- **`openspec/changes/add-precision-speed-result-reporting/**`**：按任务约束未改。核对后未发现需要在本变更内改写的过时事实（设计已记录四表作废）。
- **`openspec/changes/add-precision-speed-testing`、`extend-precision-speed-throughput-endpoints`**：核对无「三个作业/健康与双栏未交付」类过时表述，未改。
- **`product-and-node-plan.md:17,30`**（C-05）：属于「不新增开关」与「用户可关闭」互斥，任务未列，保留给编排者决定。
- **`docs/miniapps/precision-speed/integration-status.md`**：为 2026-12-01 冻结联调快照，首行已声明基线；未改其「503 因为无合格节点」描述。
- **`stage-handoff.md`**：冻结交接快照，仅 T18 已加作废提示；未改。

## 三、C-02 建议措辞（前端仓，待另行安排）

`proposal.md:10` 现文：

> 用轻量验证决定同一站点，锁站后走获准 WSS 测下载和上传，按事实显示时延与读数；不猜帧，不降级成 HTTP 吞吐，失败、取消、切网、离页或后台停止。

建议：

> 用轻量验证决定同一站点；锁站后延迟走获准 WSS 文本回显，下载与上传走同主机 HTTPS `GET /download?size=N`、`POST /upload` 并以实收回执核对，按事实显示时延与读数；不猜帧，不把 HTTP 吞吐降级为握手或存活标记，失败、取消、切网、离页或后台停止。

`specs/network-speed-test/spec.md:63` 现文要求「通过 wx.connectSocket 到锁定站点完成 WSS 下载和上传」。建议：

> 客户端 SHALL 仅依已获准且已实现的适配器：延迟经 `wx.connectSocket` 到锁定站点的 WSS 文本回显完成，下载与上传经同主机、同端口的 HTTPS `GET /download?size=N` 与 `POST /upload` 完成，以实收字节回执判定；不能靠握手、send 回调、帧猜测或单向成功判定。TLS、正式地址及微信双栏按设计的 HTTP Contract；不带 Hub 身份，不跳转，不尝试未知适配键或另一个站补测。

## 四、验证

- `openspec validate --all --strict`：20 项通过，0 失败。
- 相对链接检查：`docs/**` 非归档文件全部可解析；同时修正了 `node-source-research.md` 一处把行号写进链接目标的坏链。
- `python3 scripts/check-api-docs-counts.py`：路径/操作计数与生成物一致。
- `git diff --check`、`cargo fmt --all -- --check`：通过。
