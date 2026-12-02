# T66 配置项审计报告

**审计基线：** 本工作树 `t66-config-audit`（Hub 仓）。跨仓部分读 `precision-speed` 工作树 `t58-s0-cloud` 的 `env.d.ts` 与 `.env.example`。
**性质：** 只读审计，第一步不改任何代码与配置。产出本报告与 `config/configuration-reference.yaml`。
**方法：** 逐个配置键回读消费点，附 `文件:行`；对无法静态证实的结论标注「待实测」。未启动服务、未连数据库、未运行测试。

---

## 一、结论摘要

### 1.1 分层总体成立，但有两处明确越界

`config/*.yaml` 的键分布**基本符合** `docs/architecture.md`「通用能力与小程序业务」的分界：

- 通用能力（应用登记、微信兑换预算、私有文件、Redis、遥测）全部落在 `settings.platform` / `settings.telemetry`，未发现 PS 业务配置混入 `platform` 段。
- 17 个 `PS_*` 环境键全部只出现在 `settings.products.precision_speed` 下（`config/development.yaml:45-67`、`config/production.yaml:47-69`），没有一处落在 `platform`。

越界只在**命名**上，不在结构上：

| 越界 | 位置 | 性质 |
| --- | --- | --- |
| 两个 PS 业务秘密用了平台前缀 `MINIAPP_` | `.env.example:19`、`:22`；`docs/wiki/configuration.md:33-34` | 产品业务秘密（社区游标键、成绩部署秘密）由 `settings.products.precision_speed.{community_cursor_key_env,results_deployment_env}` 引用（`src/miniapps/precision_speed/startup.rs:117-121`），却起名 `MINIAPP_*`。同一前缀还被 `MINIAPP_OTLP_TRACES_ENDPOINT`（平台遥测）使用，两个层共用一个前缀，无法从名字判断归属。 |
| 平台级东西被当作「每个小程序一份」的措辞 | `docs/wiki/local.md:120` 等仅在 PS 语境介绍 `MINIAPP_REDIS_URI` | Redis 是平台能力（`src/platform/settings.rs:63,85-120`），文档只在精准测速页出现，容易被读成产品配置。结构没错，属文档归属问题。 |

**没有发现**「产品块里塞了平台通用项」的反向越界：`capacity/timeout/限体` 这类换小程序仍要用的键都在 `platform`。

### 1.2 最值得改的五项（按收益排序）

| # | 问题 | 收益 | 详见 |
| --- | --- | --- | --- |
| 1 | `PS_RESULTS_GUEST_TTL_MS` 与 `PS_RESULTS_CLAIM_TTL_MS` **没有消费方**，只在启动校验里被读一次 | 删掉 2 个可调键，减少「调了没用」的误导 | §四 R-1 |
| 2 | `catalog` / `health` 的**取值范围**只在调度进程校验，`config-check --target start` 与 HTTP 启动都放过 | 让预检真的能挡住非法值，否则 `PS_HEALTH_MAX_NODES=99` 在 HTTP 预检通过、调度任务运行时才失败 | §四 R-4 |
| 3 | `leaderboard_enabled` 只 gate 发布，**不 gate 榜单读取**；`comparison_enabled` 却 gate 读取 | 两个「公开投影」开关语义不对称，运维无法用 `PS_RESULTS_LEADERBOARD=false` 真正关掉榜单 | §四 R-3 |
| 4 | `PS_HEALTH_TTL_MS` 上限（1800000 = 30 分钟）**恰好等于**健康作业周期，且默认 `max_nodes=3` | 目录节点数 > 3 时，单节点刷新间隔 `ceil(N/3)×30min` 超过 TTL，候选数量会周期性抖动；运维无法靠调大 TTL 解决 | §四 R-5 |
| 5 | `.env.example` 缺 `HOST`、`PORT`，却列了只影响 Compose 的 `APP_PORT` | 照模板部署生产会在模板渲染阶段失败（`HOST` 无默认值），而 `APP_PORT` 改了不改监听端口 | §七 |

### 1.3 结论一句话

结构分层正确、不需要重排；需要做的是**删两个死键、补两处校验、对齐一个开关语义、修 `.env.example` 的缺口**，外加把 `MINIAPP_*` 里的两个产品秘密改名。

---

## 二、完整配置清单

判定取值：**保留** / **改默认值** / **合并** / **删除** / **改为字面量**（去掉 env 旋钮、保留 yaml 值）。「层」列：框架 = Loco 自身契约；平台 = 换小程序仍要用的通用能力；PS = 只对精准测速有意义。

### 2.1 框架层（`config/<env>.yaml` 顶层）

| 键 | 层 | 默认（dev / prod / test） | 代码使用 | 判定 |
| --- | --- | --- | --- | --- |
| `logger.enable` | 框架 | true / true / false | Loco logger | 保留 |
| `logger.pretty_backtrace` | 框架 | true / false / — | Loco logger | 保留 |
| `logger.level` ← `LOG_LEVEL` | 框架 | info / info / info | `src/telemetry/tracing.rs:64-66` | 保留 |
| `logger.format` | 框架 | compact / json / json | `src/telemetry/tracing.rs:63` | 保留 |
| `server.port` ← `PORT` | 框架 | 5150 / 5150 / 5150 | Loco server | 保留 |
| `server.binding` ← `BINDING` | 框架 | 127.0.0.1 / 0.0.0.0 / 127.0.0.1 | Loco server | 保留 |
| `server.host` ← `HOST` | 平台 | 默认 http://127.0.0.1:5150 / **必填** / 字面量 | `src/app.rs:94-114`（候选来源核对要求 https） | 保留；缺省即候选永不登记来源 |
| `server.middlewares.request_id.enable` | 框架 | true | Loco | 保留 |
| `server.middlewares.catch_panic.enable` | 框架 | true | Loco | 保留 |
| `server.middlewares.timeout_request.enable` | 框架 | true | 被 `src/platform/settings.rs:452-456` 读取做互校 | 保留 |
| `server.middlewares.timeout_request.timeout` ← `REQUEST_TIMEOUT_MS` | 平台 | 5000 | 同上 + Loco | 保留（与 `WECHAT_TIMEOUT_MS` 的严格小于关系是有效门禁） |
| `server.middlewares.limit_payload.body_limit` ← `REQUEST_BODY_LIMIT` | 平台 | 2mb | Loco | 保留 |
| `server.middlewares.secure_headers.*` | 框架 | 仅 prod | Loco | 保留 |
| `server.middlewares.fallback.enable` | 框架 | false | Loco | 保留 |
| `workers.mode` | 框架 | BackgroundAsync / BackgroundAsync / ForegroundBlocking | Loco | 保留 |
| `database.uri` ← `DATABASE_URL` | 框架 | dev 有默认；prod **必填**；test 故意不可连 | Loco | 保留 |
| `database.enable_logging` ← `DB_LOGGING` | 框架 | false | Loco `db/connect.rs` 的 `sqlx_logging` | **待裁定**（见 R-6：本项目日志层过滤 `sqlx`/`sea_orm` 目标） |
| `database.connect_timeout` ← `DB_CONNECT_TIMEOUT` | 框架 | 3000 / 5000 / 3000 | Loco | **改为字面量**（env 从未被覆盖） |
| `database.idle_timeout` ← `DB_IDLE_TIMEOUT` | 框架 | 60000 | Loco | **改为字面量** |
| `database.min_connections` ← `DB_MIN_CONNECTIONS` | 框架 | 1 | Loco | **改为字面量** |
| `database.max_connections` ← `DB_MAX_CONNECTIONS` | 框架 | 5 / 10 / 5 | Loco | 保留（真实容量旋钮：池大小 vs PG `max_connections`） |
| `database.auto_migrate` | 框架 | true / false / false | `tests/production_deployment_config.rs:19-21` 断言 prod=false | 保留 |
| `database.dangerously_truncate` / `dangerously_recreate` | 框架 | false | 同上断言 | 保留 |
| `storage.kind` / `storage.path` | 平台 | 模板中**缺失** | `src/integrations/storage/local.rs:125-143` | 保留为「仅在 `platform.private_files.enabled: true` 时必填」 |

> 说明：`connect_timeout` / `idle_timeout` / `min_connections` / `max_connections` 在 Loco 1.3.1 的 `Database` 结构里**没有** `#[serde(default)]`（`cargo registry: loco-rs-1.3.1/src/config/database.rs:26-45`），所以 yaml 行不能删，只能把 `get_env(...)` 换成字面量。

### 2.2 `settings.telemetry`

| 键 | 层 | 默认 | 代码使用 | 判定 |
| --- | --- | --- | --- | --- |
| `telemetry.otlp_traces_endpoint` ← `MINIAPP_OTLP_TRACES_ENDPOINT` | 平台 | `""`（不导出） | `src/platform/settings.rs:37-54`、`src/telemetry/tracing.rs:62-95` | 保留 |

### 2.3 `settings.platform`

| 键 | 层 | 默认 | 代码使用 | 判定 |
| --- | --- | --- | --- | --- |
| `platform.apps[]` | 平台 | `[]` | `src/platform/settings.rs:247-259`、`:292-394` | 保留（见 §六 U-3：三份模板都是空清单） |
| `apps[].key` | 平台 | 必填 | `settings.rs:251-254`；`src/platform/applications/mod.rs` 唯一性 | 保留 |
| `apps[].id` | 平台 | 必填（UUID） | 同上 | 保留 |
| `apps[].enabled` | 平台 | **必填** | `settings.rs:328-339`（停用不得声明能力） | 保留 |
| `apps[].product` | 平台 | 缺省 = 无产品 | `settings.rs:135-141`、`src/platform/applications/products.rs:13-18`（唯一值 `precision-speed`） | 保留 |
| `apps[].wechat.app_id` | 平台 | 必填 | `settings.rs:253` | 保留 |
| `apps[].wechat.secret_env` | 平台 | 必填（大写引用） | `settings.rs:207-236`、`:300-307` | 保留 |
| `apps[].wechat.stable_token` | 平台 | false | `settings.rs:350`、`:379`（文本审核/手机号依赖） | 保留（有具体风险对应） |
| `apps[].wechat.callback.token_env` / `encoding_aes_key_env` | 平台 | 成对必填 | `settings.rs:356-364`（三者必须互不相同） | 保留 |
| `apps[].capabilities.text_safety` | 平台 | false | `settings.rs:350` | 保留 |
| `apps[].capabilities.media_review.origin` | 平台 | 无 | `settings.rs:340-349`、`src/integrations/wechat/media_safety/review_url.rs:19-35` | 保留 |
| `apps[].capabilities.customer_service_inbox` | 平台 | false | `settings.rs:353`、`:434-443` | 保留 |
| `apps[].capabilities.profile_privacy.{version,purposes[]}` | 平台 | 无 | `settings.rs:370-377`、`src/platform/users/privacy.rs:21-56` | 保留 |
| `apps[].capabilities.phone_verification.{claim_key_env,current_key_version,encryption_keys[]}` | 平台 | 无 | `src/platform/users/phone.rs:44-77` | 保留 |
| `apps[].capabilities.profile_avatar` | 平台 | false | `settings.rs:365-369` | 保留 |
| `platform.private_files.enabled` | 平台 | false | `settings.rs:271-275`、`:423-425`、`src/tasks/miniapp_private_file_reap.rs:16` | 保留 |
| `platform.redis.enabled` | 平台 | false | `settings.rs:104-120`、`src/platform/runtime.rs` 装配 | 保留 |
| `platform.redis.uri_env` | 平台 | 无 | `settings.rs:86-90`、`:104-120` | 保留（值由 `MINIAPP_REDIS_URI` 注入） |
| `platform.code_exchange_timeout_ms` ← `WECHAT_TIMEOUT_MS` | 平台 | 2000 | `settings.rs:64`、`:445-463` | 保留（>0 且 < 请求总超时是有效门禁） |

> 关于 `Capabilities`（手机号/头像/隐私/审核）：属**平台通用能力**，按应用开启、默认关闭。本审计不建议删除任何一项，只评估开关形态——结论见 §六 U-2。

### 2.4 `settings.products.precision_speed`

| 键 | 层 | 默认 | 代码使用 | 判定 |
| --- | --- | --- | --- | --- |
| `community_cursor_key_env` | PS | 无 | `startup.rs:117-118`、`:153-169`、`:192-223` | 保留（启用 PS 应用时是启动硬依赖） |
| `results_deployment_env` | PS | 无 | `startup.rs:120-121`、`:170-178`、`:225-254` | 保留（缺失则成绩路由 503） |
| `candidates.requests_per_minute` | PS | 600 | `src/miniapps/precision_speed/candidates.rs:32,46` | 保留 |
| `candidates.query_timeout_ms` | PS | 1000（1–1500） | `candidates.rs:33,47,69` | 保留 |
| `candidates.ingress` | PS | `unknown` | `candidates.rs:34,48`、`src/miniapps/precision_speed/ingress.rs:9-14` | 保留（唯一来源配置，见 T18 C-08/C-09） |
| `candidates.trusted_proxies` | PS | `[]` | `candidates.rs:35,49`、`ingress.rs:30-40` | 保留 |
| `candidates.xdb_directory` | PS | 无 | `candidates.rs:36,50`、`src/miniapps/precision_speed/ip_region/` | 保留 |
| `candidates.adapters` | PS | `["speedtest-cn-v2"]` | `candidates.rs:39-40,58-60,75-91`（≤8 项、字符集） | 保留（白名单是准入，不是开关） |
| `public_egress.requests_per_minute` | PS | 60 | `src/miniapps/precision_speed/public_egress.rs:20,26` | 保留（`enabled` 已在 `remove-public-egress-switch` 删除，现状正确） |
| `catalog.timeout_ms` ← `PS_CATALOG_TIMEOUT_MS` | PS | 4000（1000–15000） | `catalog/web_job/mod.rs:31,38,52-53`；`src/tasks/precision_speed_web_job.rs:21` | 保留（范围校验缺口见 R-4） |
| `catalog.concurrency` ← `PS_CATALOG_CONCURRENCY` | PS | 3（1–8） | 同上 | 保留（同上） |
| `health.timeout_ms` ← `PS_HEALTH_TIMEOUT_MS` | PS | 4000（1000–15000） | `catalog/health.rs:54,62,76`；`src/tasks/precision_speed_health_measure.rs:38` | 保留（同上） |
| `health.max_nodes` ← `PS_HEALTH_MAX_NODES` | PS | 3（1–16） | `health.rs:55,63,77,214-215` | 保留（但见 R-5 与 TTL 的结构关系） |
| `health.ttl_ms` ← `PS_HEALTH_TTL_MS` | PS | 1800000（60000–1800000） | `health.rs:56,64,78,196,260-265`；读侧 `catalog/publication_gate.rs:574-585` | 保留；上限与周期耦合见 R-5 |
| `results.reporting_enabled` ← `PS_RESULTS_REPORTING` | PS | true | `results/production/mod.rs:576`（save 前置） | 保留（关闭→`disabled`，不落库） |
| `results.leaderboard_enabled` ← `PS_RESULTS_LEADERBOARD` | PS | true | 仅 `production/mod.rs:827`（preview）、`:873`（publish） | **待裁定**（R-3：读取未 gate） |
| `results.comparison_enabled` ← `PS_RESULTS_COMPARISON` | PS | true | `production/mod.rs:1173`（comparison 读取前置） | **待裁定**（R-3：与上一条不对称） |
| `results.retention_ms` ← `PS_RESULTS_RETENTION_MS` | PS | 2592000000（30 天） | `production/mod.rs:585` → `private_store.rs:622` → `records.rs:173` | 保留；需补「≥ PUBLIC_WINDOW_MS」说明（R-7） |
| `results.max_submit_age_ms` ← `PS_RESULTS_SUBMIT_AGE_MS` | PS | 3600000 | `private_store.rs:624` → `records.rs:156-161` | 保留 |
| `results.max_future_skew_ms` ← `PS_RESULTS_FUTURE_SKEW_MS` | PS | 300000 | `private_store.rs:623` → `records.rs:162` | 保留 |
| `results.receipt_ttl_ms` ← `PS_RESULTS_RECEIPT_TTL_MS` | PS | 604800000 | `production/mod.rs:592`、`:763`；`private_store.rs:505,566`；`claim.rs:475` | 保留 |
| `results.max_download_bps` ← `PS_RESULTS_MAX_DOWNLOAD_BPS` | PS | 1000000000 | `startup.rs:82` → `records.rs:168`、`public_read.rs:261-272` | 保留 |
| `results.max_upload_bps` ← `PS_RESULTS_MAX_UPLOAD_BPS` | PS | 1000000000 | `startup.rs:83` | 保留 |
| `results.max_latency_ms` ← `PS_RESULTS_MAX_LATENCY_MS` | PS | 6000 | `startup.rs:84` | 保留 |
| `results.guest_ttl_ms` ← `PS_RESULTS_GUEST_TTL_MS` | PS | 86400000 | **仅** `startup.rs:94-95` 校验 | **删除**（R-1） |
| `results.claim_ticket_ttl_ms` ← `PS_RESULTS_CLAIM_TTL_MS` | PS | 86400000 | **仅** `startup.rs:96-97` 校验 | **删除**（R-1） |

### 2.5 `config/scheduler.yaml`（独立调度文件，不随 `start` 加载）

| 键 | 层 | 值 | 代码使用 | 判定 |
| --- | --- | --- | --- | --- |
| `output` | 框架 | stdout | Loco scheduler | 保留 |
| `jobs.precision_speed_web_job.{run,schedule,run_on_start}` | PS | `0 */30 * * * *` / false | `src/tasks/precision_speed_web_job.rs` | 保留 |
| `jobs.precision_speed_catalog_bridge.*` | PS | `30 */30 * * * *` / false | `src/tasks/precision_speed_catalog_bridge.rs` | 保留 |
| `jobs.precision_speed_health_measure.*` | PS | `0 5,35 * * * *` / false | `src/tasks/precision_speed_health_measure.rs` | 保留（周期 = 30 分钟，见 R-5） |
| `jobs.precision_speed_domain_sync.*` | PS | `0 10,40 * * * *` / false | `src/tasks/precision_speed_domain_sync.rs` | 保留 |

### 2.6 仅存在于环境变量、不在任何 `config/*.yaml` 的键

| 键 | 层 | 谁读 | 判定 |
| --- | --- | --- | --- |
| `MINIAPP_REDIS_URI` | 平台 | 仅当 yaml 写 `redis.uri_env: MINIAPP_REDIS_URI` 时由 `SecretReader` 读（`src/integrations/wechat/mod.rs:51-58`） | 保留；`.env.example:15-16` 已注明「仅在 enabled 时」 |
| `MINIAPP_COMMUNITY_CURSOR_KEY` | PS | 仅当 yaml 写 `community_cursor_key_env` 时读（`startup.rs:203`） | 保留，**建议改名**（§五） |
| `MINIAPP_RESULTS_DEPLOYMENT_SECRET` | PS | 仅当 yaml 写 `results_deployment_env` 时读（`startup.rs:235`） | 保留，**建议改名**（§五） |
| `TEST_DATABASE_URL` | 测试 | `tests/common/db.rs:19,76` | 保留；模板值与护栏不符（§七） |
| `MINIAPP_TEST_REDIS_SERVER` / `_CERT` / `_KEY` | 测试 | `src/integrations/redis/tests.rs:298` 等 | 保留（测试专用，不进生产手册） |
| `PRECISION_SPEED_XDB_DIR` | 测试 | `src/miniapps/precision_speed/ip_region/tests.rs:308` | 保留（测试专用） |
| `R1_CONTROLLED_LOGIN_ADDR` / `_TOKEN_ADDR` | 测试 | `src/integrations/wechat/access_token/tests.rs:345-349` | 保留（受控验证专用） |
| `POSTGRES_PORT` / `APP_PORT` | Compose | `compose.yaml:9,27,32` | 保留（只影响宿主机映射，见 §七 T-2） |
| `LOCO_ENV` | 框架 | Loco 环境选择 | 保留 |
| `LOCO_CONFIG_FOLDER` | 框架 | Loco 配置目录 | 保留 |

### 2.7 跨仓：小程序构建期环境变量（`precision-speed`）

| 键 | 层 | 默认 | 消费 | 判定 |
| --- | --- | --- | --- | --- |
| `VITE_PRECISION_SPEED_HUB_TRUSTED` | 前端 PS | 空（闭锁） | `src/platform/wechat/speed-test-runtime.ts:25`（精确 `'1'`） | 保留（唯一总门，语义正确） |
| `VITE_PRECISION_SPEED_HUB_ORIGIN` | 前端 PS | 空 | `hub-runtime.ts:12`、`speed-test-runtime.ts:19` | 保留 |
| `VITE_PRECISION_SPEED_HUB_APP` | 前端 PS | 空 | 同上 | 保留 |
| `VITE_PRECISION_SPEED_HUB_ENVIRONMENT` | 前端 PS | 空 | `hub-runtime.ts:14` | 保留 |
| `VITE_PRECISION_SPEED_HUB_APP_ID` | 前端 PS | 空 | `hub-runtime.ts:15` | 保留 |
| `VITE_PRECISION_SPEED_HUB_CLOCK_SKEW_MS` | 前端 PS | 0（0–60000） | `hub-runtime.ts:16` | 保留 |

六个键在 `env.d.ts:2-9` 声明，默认全空即闭锁——总门 + 五项参数，没有可推导冗余。注意它是**构建期**变量（打进包），与 Hub 的运行期配置不同源，不能靠改 Hub env 打开。

---

## 三、分层问题

**结论：结构没问题，命名与校验有两处需要动。**

### 3.1 正确的部分（不要动）

1. `PS_CATALOG_*`、`PS_HEALTH_*`、`PS_RESULTS_*` 共 17 个 `get_env` 全部只在 `settings.products.precision_speed` 下渲染（`config/development.yaml:45-67`）。用 `rg get_env` 核对，无一条出现在 `settings.platform` 段。
2. `settings.platform` 的五个字段（`apps`、`private_files`、`redis`、`code_exchange_timeout_ms`，加 `telemetry` 同级）**不含任何 PS 专有概念**（`src/platform/settings.rs:58-65`）。
3. `catalog` / `health` 虽由调度进程使用，但归在 `products.precision_speed` 而不是 `platform`，符合「只对当前小程序有意义就留在产品块」；HTTP 启动只登记结构不消费，`#[allow(dead_code)]` 注释已说明理由（`startup.rs:124-129`）。

### 3.2 越界一：产品秘密的平台前缀（命名层）

`settings.products.precision_speed.community_cursor_key_env` 与 `results_deployment_env` 是产品业务秘密，示例值却叫 `MINIAPP_COMMUNITY_CURSOR_KEY`、`MINIAPP_RESULTS_DEPLOYMENT_SECRET`（`.env.example:19,22`、`docs/wiki/configuration.md:33-34`）。同前缀的 `MINIAPP_OTLP_TRACES_ENDPOINT` 是**平台**遥测（`startup.rs:37-39` 在 `settings.telemetry`）。两个层共用一个前缀的后果：运维看 `.env` 无法判断哪条是平台级、哪条只要启用 PS 才需要。修法见 §五。

### 3.3 越界二：平台能力的文档归属（文档层）

Redis 是 `settings.platform.redis`（`src/platform/settings.rs:63`），文档却主要在 PS 页面介绍（`docs/wiki/local.md:120`、`docs/platform-configuration.md:41-59` 用的是平台页，这点是对的）。风险：下一个小程序接入时，读者会以为 Redis 是 PS 的。建议在使用页与平台页各留一行交叉链接，不改结构。

### 3.4 顺带发现的文档缺陷（与配置审计直接相关）

| 文档 | 问题 | 证据 |
| --- | --- | --- |
| `docs/configuration-design.md:36` | 写「生产模板的 `DB_AUTO_MIGRATE` 默认开启」；实际生产模板 `auto_migrate: false`，且 `DB_AUTO_MIGRATE` 已被明确废弃（`docs/wiki/deployment.md` 已改口径，`tests/production_deployment_config.rs:26-45` 断言该键被忽略） | `config/production.yaml:39` |
| `docs/miniapps/precision-speed/design-conflicts-audit.md:168-176`（C-16） | 称 `configuration.md` 与 `.env.example` 完全没有 `community_cursor_key_env` / 成绩部署秘密；现状**已补**（`docs/wiki/configuration.md:79-103`、`.env.example:17-22`） | 已过时的历史结论，不应再被引用为现状 |
| `config/development.yaml:74-75`、`config/production.yaml:75-76` | `code_exchange_timeout_ms:` 用「换行 + 缩进模板」写法，与全文件 `key: <%= %>` 行内写法不一致。YAML 因折叠标量恰好能解析，但 `tests/config_files_parse.rs:66-93` 已用同类写法做过负例（多行裸标量被拒），说明这种写法脆弱 | 建议统一为行内 |

---

## 四、冗余清单（按可删收益排序）

判断标准：**这个键对应什么具体场景**。答不上具体场景的才删；能答出「关掉会出什么坏事」的一律保留。

### R-1 删除 `PS_RESULTS_GUEST_TTL_MS` 与 `PS_RESULTS_CLAIM_TTL_MS`（收益最高）

**证据（无消费方）：**

- `ResultsSettings` 的字段在 `src/miniapps/precision_speed/startup.rs:50-55` 声明；全仓对这两个字段的**点访问只有** `startup.rs:94-97` 的范围校验：
  ```text
  src/miniapps/precision_speed/startup.rs:94:            || self.guest_ttl_ms == 0
  src/miniapps/precision_speed/startup.rs:95:            || self.guest_ttl_ms > (1 << 53) - 1
  src/miniapps/precision_speed/startup.rs:96:            || self.claim_ticket_ttl_ms == 0
  src/miniapps/precision_speed/startup.rs:97:            || self.claim_ticket_ttl_ms > (1 << 53) - 1
  ```
  没有第三处。
- 唯一真正会写游客凭证的 `issue_guest`（`results/private_store/claim.rs:29-40`）**只有测试调用方**：
  ```text
  src/miniapps/precision_speed/results/private_store/claim.rs:29:pub(crate) async fn issue_guest(
  src/miniapps/precision_speed/results/private_store/claim_tests.rs:40
  src/miniapps/precision_speed/results/private_store/claim_tests.rs:359
  ```
  生产侧 `claim_preview` / `claim` 直接返回 `NotImplemented`（`results/production/mod.rs:984-1005`），HTTP 层把认领回执固定为 `unresolved`（`src/controllers/miniapps/precision_speed_results.rs:960-965`）。
- 测试里出现的 `guestTtlMs` / `claim_ticket_ttl_ms` 只是夹具 JSON 字段（`src/miniapps/precision_speed/results/fixture.json:39-46`、`tests/precision_speed_results_http.rs:93-94`），不驱动任何生产路径。

**判定：** 两个键都在描述「尚未接线的游客认领能力」的时限。按「没有当前调用方的接口不加抽象」，现在调它们**不会改变任何可观察行为**。接线认领时再按届时的真实需求加回，不要靠保留死键占位。

**删除范围：** `config/development.yaml:62-63`、`config/production.yaml:64-65`、`startup.rs:50-55`（两字段）+ `:94-97`（校验）+ `:71-72`（默认值）、`.env.example`（若加进去则不加）、`tests/precision_speed_results_http.rs:93-94`。

### R-2 `DB_CONNECT_TIMEOUT` / `DB_IDLE_TIMEOUT` / `DB_MIN_CONNECTIONS` 改为字面量

**证据：** 三者在 `.env.example` 中**不存在**（全文 25 行无命中），`compose.yaml:23-30` 也不传，全仓无任何文档要求覆盖它们。dev/prod 差异只有 `connect_timeout`（3000 vs 5000），而这一差异本来就是按环境写死的 yaml，不需要进程环境。

**判定：** 去掉 `get_env` 外壳，保留字面量。它们是 Loco 必填字段（无 `serde(default)`），删整行会让配置加载失败，所以只能「保留值、去掉旋钮」。

**不动的同类：** `DB_MAX_CONNECTIONS` 是真旋钮（池大小 vs 数据库 `max_connections`，多副本时要算），保留。

### R-3 `leaderboard_enabled` / `comparison_enabled` 的读取端不对称（需裁定，见 U-1）

**证据：**

| 动作 | 是否读开关 | 位置 |
| --- | --- | --- |
| 公开预览 | 是（`leaderboard_enabled`） | `results/production/mod.rs:827-829` |
| 确认发布 | 是（`leaderboard_enabled`） | `:873-875` |
| **匿名榜单读取** | **否** | `:1122-1145`（无任何 settings 判断） |
| 撤回 | **否（有意）** | `:885-891`，注释说明「关榜后仍须能撤回」 |
| 匿名比较读取 | 是（`comparison_enabled`） | `:1173-1175` |

后果：`PS_RESULTS_LEADERBOARD=false` 时，新发布被拒（403 `leaderboard_disabled`），**但 `GET /leaderboard` 照常返回已有公开条目**；`PS_RESULTS_COMPARISON=false` 时，比较读取直接 403 `comparison_disabled`。两个开关都自称「本部署当前的公开投影范围」（`production/mod.rs:3-5`），但一个管写、一个管读。

这不是「读取漏判」那么简单——撤回不受限、读取不受限，都能解释成「不追溯隐藏既有事实」。真正的问题是**两者不对称却共用一个文档口径**，运维无法预期 `PS_RESULTS_LEADERBOARD=false` 会把站点变成什么样。裁定项见 §六 U-1。

### R-4 `catalog` / `health` 的取值范围只在调度进程校验（校验缺口）

**证据：**

- HTTP 启动把两块登记为 `Object<...>`，只做结构反序列化（`startup.rs:124-129`），`Settings::validate` 里只调 `candidates` 与 `results` 的范围校验（`startup.rs:151-188`），**没有**给 `catalog`/`health` 调用 `.validated()`。
- 范围校验只出现在调度侧的 `catalog::settings`：`catalog/mod.rs:54-55` 调 `settings.catalog.validated()?` 与 `settings.health.validated()?`。
- 而 `config-check --target start` 走的是同一条 `start_settings`（`src/app.rs:53-88`），因此同样放过。

后果：`PS_HEALTH_MAX_NODES=99`、`PS_CATALOG_CONCURRENCY=0`、`PS_HEALTH_TTL_MS=1` 都能让 `config-check --target start` print「配置预检通过」，直到调度进程真正跑任务才报「精准测速健康作业配置超出允许范围」（`catalog/health.rs:80`）。这直接削弱了 `docs/wiki/configuration.md:69-77` 承诺的预检价值。

建议：在 `startup.rs` 的 `Settings::validate` 里对 `catalog` 与 `health` 各调一次 `.validated()`。字段已有 `#[allow(dead_code)]`，改成实际使用后可以一并去掉该属性。

### R-5 `PS_HEALTH_TTL_MS` 与作业周期、`max_nodes` 的结构关系

**三个事实：**

| 量 | 值 | 证据 |
| --- | --- | --- |
| 健康作业周期 | 30 分钟（`:05` 与 `:35` 各一次） | `config/scheduler.yaml:20`（`0 5,35 * * * *`） |
| `ttl_ms` 允许上限 | 1800000 = **30 分钟** | `catalog/health.rs:78`（`60_000..=1_800_000`） |
| `max_nodes` 默认 / 上限 | 3 / 16 | `catalog/health.rs:63`、`:77` |

**结构性后果：** 每轮最多测 `max_nodes` 个节点，且按「最久未尝试优先」轮换（`health.rs:145-152`、`:206-215`）。节点目录为 N 个时，单节点平均刷新间隔是 `ceil(N / max_nodes) × 30min`：

- N ≤ 3：每轮全测，间隔 30min = TTL，**恰好卡在边界**——本轮若晚几秒完成，上一轮证据在下轮写入前已过期。
- N = 4–6：间隔 60min > TTL 30min ⇒ 任何时刻都只有约一半节点持有有效证据，候选数量会随轮次抖动。
- N > 6：抖动更明显。

而读侧只认未过期的健康证据（`catalog/publication_gate.rs:574-585` 的 `active_deadline` 把 `health.expires_at_ms` 计入最早截止），过期节点直接不进候选。运维**无法靠调大 TTL 缓解**：上限 1800000 正好等于周期。

这不是要放宽 TTL 上限（T60/T63 已明确不做），而是**当前三份模板的组合只对 N ≤ 3 的目录成立**。建议：在 `configuration-reference.yaml` 与 wiki 里写明「`ttl_ms` 必须 ≥ `ceil(节点数 / max_nodes) × 调度周期`」，并在启用前核对目录规模；节点更多时应当缩短周期或提高 `max_nodes`，而不是只调 TTL。

### R-6 `DB_LOGGING` 在当前日志实现下没有可观察效果（待实测确认）

**证据：**

- 该键喂给 Loco 的 `database.enable_logging`（`config/development.yaml:32`），Loco 用它调 SeaORM 的 `.sqlx_logging(...)`（`loco-rs-1.3.1/src/db/connect.rs:108`），SQL 语句事件的目标是 `sqlx` / `sea_orm` 前缀。
- 本项目自定义 logger 的过滤器固定丢弃这些目标：`src/telemetry/tracing.rs:100-127` 的 `safe_log_target` 检查表含 `"sqlx"`、`"sea_orm"`，命中即不输出。

推论：即使 `DB_LOGGING=true`，语句日志也到不了 stdout。这个旋钮在当前实现下「调了看不到东西」。**标注待实测**：本审计未启动服务验证，建议本地打开一次确认后再决定删除或改为纯文档说明。若保留，必须在参考手册里写明「可能打印 SQL 与绑定值，生产不要开」——尽管当前过滤器会拦下。

### R-7 `retention_ms` 的语义与「≥ 公开窗」约束（不是冗余，但缺说明）

**证据：**

- `retention_ms` 在保存时被**固化成行内值**：`records.rs:173` 算 `retained_until_ms = now + retention_ms`，写入 `precision_speed_results.retained_until_ms`（`private_store.rs:502-505`）。读取按行内值过滤（`production/registry.rs:85`、`private_store.rs:391`）。**因此改配置只影响此后新保存的行，不会缩短或延长已存行。**
- 全仓**没有**成绩清理任务（`src/tasks/` 只有 `miniapp_phone_purge`、`miniapp_privacy_purge`、`miniapp_private_file_purge/reap`、会话清理等，无 results 清理），所以 `retention_ms` 是**读侧时间视野**，不是存储回收策略。
- 公开投影另有硬编码窗口：`PUBLIC_WINDOW_MS = 168h`（`results/public_projection.rs:13`），读公开事实时取 `min(retained_until_ms, completed + PUBLIC_WINDOW_MS)`（`results/private_store/publication.rs:772`，另见 `public_projection.rs:110`）。

推论：若把 `retention_ms` 调到小于 7 天，公开条目会**早于** `PUBLIC_WINDOW_MS` 消失，而校验只检查「非零且 ≤ 2^53」（`startup.rs:89-109`）——不会报错。建议在参考手册写明「`retention_ms` 应 ≥ 7 天（`PUBLIC_WINDOW_MS`）」，或加一条校验。这属「需要用户裁定」的运营项（§六 U-4）。

### R-8 不动的项（明确保留理由）

| 键 | 为什么不能删 |
| --- | --- |
| `WECHAT_TIMEOUT_MS` | 与 `REQUEST_TIMEOUT_MS` 的「严格小于」关系是真实门禁（`settings.rs:450-461`）；删任一个都会失去互校 |
| `HOST` | 生产无默认值（`config/production.yaml:10`），且被候选来源核对读取（`src/app.rs:94-114`） |
| `apps[].wechat.stable_token` | 文本审核（`settings.rs:350`）与手机号（`:379`）的硬依赖 |
| `capabilities.*` 全部 | 平台通用能力，按应用开启；「当前没开」不是删除理由（`docs/architecture.md`） |
| `candidates.adapters` | 准入白名单，不是功能开关；空/非法会拒启（`candidates.rs:81-91`） |
| `public_egress.requests_per_minute` | `enabled` 已删，剩这一项是真实限额 |
| `receipt_ttl_ms` | 三处真实使用（`production/mod.rs:592,763`、`claim.rs:475`） |

---

## 五、命名方案

### 5.1 现有三套前缀的实际含义

| 前缀 | 现在用在哪 | 实际层 |
| --- | --- | --- |
| 无前缀（`BINDING`/`HOST`/`PORT`/`LOG_LEVEL`/`DATABASE_URL`/`DB_*`） | Loco 框架契约 | 框架 |
| 无前缀（`REQUEST_TIMEOUT_MS`/`REQUEST_BODY_LIMIT`） | 项目自建，喂 Loco 中间件 | 平台 |
| `MINIAPP_` | `MINIAPP_OTLP_TRACES_ENDPOINT`（平台遥测）、`MINIAPP_REDIS_URI`（平台依赖）、`MINIAPP_COMMUNITY_CURSOR_KEY` / `MINIAPP_RESULTS_DEPLOYMENT_SECRET`（**PS 业务秘密**） | 混用两**层** |
| `PS_` | 17 个 `get_env`，全在 `products.precision_speed` | PS |

问题不在「前缀太多」，而在 `MINIAPP_` 同时代表平台层和 PS 业务层。

### 5.2 建议规则（三层，与 `docs/architecture.md` 对齐）

1. **框架层**：沿用 Loco 文档里的键名，不加前缀。加前缀等于在 launcher 或 yaml 里造一层映射，收益为零。
2. **平台层**：`MINIAPP_`。它是「Hub 这套平台」的标识，不指向任何具体小程序——`MINIAPP_OTLP_TRACES_ENDPOINT`、`MINIAPP_REDIS_URI` 都符合。
3. **产品层**：`<PRODUCT>_`，精准测速即 `PS_`。**产品业务秘密必须用产品前缀**，不能借平台前缀。
4. `REQUEST_TIMEOUT_MS` / `REQUEST_BODY_LIMIT` 归平台层，但**保留现名**：它们的语义已由 Loco 中间件承载，改名没有降低任何风险，只制造两仓同步成本。

即：**不新增第四个前缀（如 `HUB_`）**——那会让同一个「平台层」有两种写法，违背「一个概念只在一处表达」。

### 5.3 具体改名结论

| 现值 | 建议 | 是否值得现在做 | 理由 |
| --- | --- | --- | --- |
| `MINIAPP_COMMUNITY_CURSOR_KEY` | `PS_COMMUNITY_CURSOR_KEY` | **是** | 真正的分层命名错误：平台前缀用在产品秘密上 |
| `MINIAPP_RESULTS_DEPLOYMENT_SECRET` | `PS_RESULTS_DEPLOYMENT_SECRET` | **是** | 同上；且与 `PS_RESULTS_*` 的 12 个部署键同族，运维更容易记住 |
| `MINIAPP_OTLP_TRACES_ENDPOINT` | 不改 | 否 | 平台层，前缀正确 |
| `MINIAPP_REDIS_URI` | 不改 | 否 | 平台层，前缀正确 |
| `BINDING`/`HOST`/`PORT`/`LOG_LEVEL`/`DATABASE_URL`/`DB_*` | 不改 | 否 | Loco 同名契约 |
| `REQUEST_TIMEOUT_MS`/`REQUEST_BODY_LIMIT` | 不改 | 否 | 见 5.2 第 4 条 |
| `PS_*` | 不改 | 否 | 已对齐产品块 |

改名成本（一次性，项目未发版、无兼容负担）：`.env.example:17-22`、`docs/wiki/configuration.md:29-44,83-103`、`docs/wiki/precision-speed.md`、`.tmp` 无关；**代码零改动**（yaml 里存的是引用名，改引用即可），但**任何已注入该秘密的部署必须同步改注入名**，否则 PS 应用启动即因缺社区游标键拒启（`startup.rs:162-169`）。建议与下一次部署窗口一起做，并在 `configuration-reference.yaml` 里同时给出新旧名一段时间——不，按本项目「不留兼容代码」的原则：**只写新名，一次性替换，不给别名**。


---

## 六、需要用户裁定的项

只列**涉及产品语义或运营口径**、不能由代码事实单方面决定的。

### U-1 `leaderboard_enabled` / `comparison_enabled` 要不要统一成「公开投影总门」

**现状（事实）：** 两个开关语义不对称（§四 R-3）：`leaderboard_enabled` 只挡发布，`comparison_enabled` 挡读取。

**三个可选口径，互斥：**

| 方案 | `LEADERBOARD=false` 时 | `COMPARISON=false` 时 | 代价 |
| --- | --- | --- | --- |
| A. 只挡写入（现状） | 不能新发布，旧条目仍可读 | 不能比较 | 两个开关含义不同，文档必须逐条说清；运维易误判 |
| B. 挡读取 + 写入（与 comparison 对齐） | 榜单 403，旧条目一并隐藏 | 不能比较 | 与 `production/mod.rs:3-5`「不表达功能是否存在」的立场冲突；等于给了「关功能」的旋钮 |
| C. 合并为一个 `public_projection_enabled` | 榜单与比较一起 403 | 同左 | 少一个键，但产品上「能看榜但不能比较」的场景消失 |

**建议：** 选 **A + 文档对齐**，不改代码。理由：D-10 明确这两个是「产品直接功能」，把读取也关掉等于允许部署方悄悄下架产品功能；而撤回不受限的注释（`production/mod.rs:885-891`）已经确立了「不追溯处置既有公开事实」的先例，榜单读取同样不受限是自洽的。需要做的只是让 `comparison_enabled` 也说清它是「读取端受理范围」——它目前确实只挡读取，与「不追溯隐藏」不冲突（比较无既有事实可隐藏）。

**若你选 B 或 C，我会按方案改代码：** B 需在 `leaderboard()`（`production/mod.rs:1122`）加一次 `if !self.settings.leaderboard_enabled`；C 需改 `ResultsSettings` 结构、三份配置模板、`.env.example` 与 3 个测试夹具。

### U-2 `Capabilities` 的开关形态

**不改删除，只评形态。** 现状六个能力位（`settings.rs:167-179`）：

| 形态 | 能力位 | 评价 |
| --- | --- | --- |
| 布尔 | `text_safety`、`customer_service_inbox`、`profile_avatar` | 合理：关掉即不注册该路由 |
| 带必填子结构 | `media_review{origin}`、`profile_privacy{version,purposes}`、`phone_verification{claim_key_env,current_key_version,encryption_keys}` | 合理：能力存在即必须带声明内容，避免「开了但没配」的中间态 |

依赖关系已由校验强制（`settings.rs:340-386`）：图片审核依赖私有文件 + 稳定凭证 + 安全回调；头像依赖图片审核 + 隐私声明；手机号依赖稳定凭证 + 隐私声明。**每个开关都能回答「关掉会出什么具体坏事」**（对应路由不注册、审核不外呼），符合项目理念。

唯一可议之处：`profile_avatar` 是布尔，但其依赖（`media_review` + `profile_privacy`）是带内容的。若希望「开启即必然可用」的形态更强，可以把 `profile_avatar` 也变成可选子结构。**但当前形态已经过校验，不存在半开状态**，建议保持——不做改动。

### U-3 三份模板都是空应用清单，部署如何登记应用

`config/development.yaml:72`、`config/production.yaml:74`、`config/test.yaml:43` 全部 `apps: []`。这是刻意的（`docs/architecture.md`「默认应用清单为空」），但意味着**一个刚部署的 Hub 默认不服务任何小程序**，且 `settings.platform.apps` 无法用环境变量表达（必须写 yaml）。

这需要运营确认：「生产首次上线由谁、按什么清单写入 `production.local.yaml` 的 `apps`」。审计无法替你决定应用 UUID 与 AppID。**建议在参考手册里把这条列成「部署前置」，并说明空清单下所有 `/api/v1/apps/{app}/...` 返回 404，不是故障。**

### U-4 `retention_ms` 与 7 天公开窗的关系

见 §四 R-7。三个选项：

1. 保持现状，只在手册写明「应 ≥ 7 天」（零代码改动）。
2. 在 `ResultsSettings::validate` 加一条 `retention_ms >= PUBLIC_WINDOW_MS`，配错即拒启（强约束，但把产品常量耦合进配置校验）。
3. 把 `PUBLIC_WINDOW_MS` 也做成配置键（多一个旋钮，多一个「关掉会出什么坏事」说不清的地方）。

**建议选 1。** `PUBLIC_WINDOW_MS` 是产品口径（「榜单展示最近 7 天」），不属部署可调项；把它做成环境键会让产品规则变成运维参数。

### U-5 `PS_HEALTH_TTL_MS` 上限要不要随目录规模放宽

见 §四 R-5。T60/T63 已判定「不放宽 `ttl_ms` 上限」，本审计**沿用该结论**，不建议现在动。但需要你确认一个运营前提：**正式启用时预期目录节点数是否 ≤ 3**。若预期更多，就必须在启用前调整调度周期或 `max_nodes`，否则会出现「候选数量随轮次抖动」这种难以归因的现象——它看起来像节点故障，实际是配置组合的必然结果。

### U-6 `DB_LOGGING` 保留还是删除

见 §四 R-6。需先本地实测一次：`DB_LOGGING=true LOG_LEVEL=debug ./scripts/dev`，看是否出现 SQL 语句。若确认无输出，建议删除该键（`config/development.yaml:32`、`config/production.yaml:34`），因为一个「调了没反应」的开关比没有开关更糟。

---

## 七、`.env.example` 缺口

现状 `.env.example` 共 25 行，实际生效的键 9 个：`POSTGRES_PORT`、`APP_PORT`、`DATABASE_URL`、`LOG_LEVEL`、`MINIAPP_OTLP_TRACES_ENDPOINT`、`REQUEST_TIMEOUT_MS`、`REQUEST_BODY_LIMIT`、`WECHAT_TIMEOUT_MS`、`MINIAPP_REDIS_URI`（另有 4 个注释占位：`TEST_DATABASE_URL`、`MINIAPP_COMMUNITY_CURSOR_KEY`、`MINIAPP_RESULTS_DEPLOYMENT_SECRET`、`PS_RESULTS_REPORTING`）。

### G-1 应加入（会直接导致失败或误解）

| 键 | 为什么必须加 | 证据 |
| --- | --- | --- |
| `HOST` | 生产模板**无默认值**，缺失即在模板渲染阶段报错，连 `config-check` 都过不了；而 `.env.example` 完全没有它 | `config/production.yaml:10` `<%= get_env(name="HOST") %>`（无 default）；`docs/configuration-design.md:12` 已说明「基础生产模板缺少 HOST 或 DATABASE_URL 时会在渲染阶段报错」 |
| `PORT` | 进程监听端口。模板只有 `APP_PORT`（Compose 宿主映射），两者不是一回事；新人改 `APP_PORT` 以为改了服务端口 | `config/development.yaml:8` ← `PORT`；`compose.yaml:27,32`（`APP_PORT` 只做 `host:5150` 映射）；`docs/wiki/local.md:33` 已提示「模板中的 APP_PORT 不会改变主机服务监听端口」——但模板本身没有 `PORT` 行，这条提示无处落地 |

建议写法（与现有风格一致，带注释）：

```sh
# 服务对外 URL。生产必填（无默认值）；开发可省略，默认 http://127.0.0.1:5150。
# 候选来源核对要求 https 公网入口，本机 http 地址不会登记为候选来源。
HOST=http://127.0.0.1:5150
# 进程监听端口。Compose 的 APP_PORT 只改宿主机映射，不改这里。
PORT=5150
```

### G-2 应加入（调度运维必需，默认注释掉）

`PS_CATALOG_*` 与 `PS_HEALTH_*` 共 5 个键当前**完全不在** `.env.example` 里，只在 `config/*.yaml` 的注释与 wiki 里零散出现。调度进程的运维者只看 `.env.example` 不会知道它们存在。

建议加一个注释块（全部注释掉，附默认值与范围），因为改动它们需要重启调度进程，而非常规部署动作：

```sh
# ── 独立调度进程（config/scheduler.yaml）专用，HTTP 进程不读 ──
# 采集作业：超时 1000-15000ms，并发 1-8。运行周期见 scheduler.yaml（每 30 分钟）。
# PS_CATALOG_TIMEOUT_MS=4000
# PS_CATALOG_CONCURRENCY=3
# 健康测量：超时 1000-15000ms，每轮最多 1-16 个节点，证据有效期 60000-1800000ms。
# 注意 ttl_ms 必须 ≥ ceil(节点数 / max_nodes) × 调度周期（30 分钟），否则候选数量会抖动。
# PS_HEALTH_TIMEOUT_MS=4000
# PS_HEALTH_MAX_NODES=3
# PS_HEALTH_TTL_MS=1800000
```

### G-3 不应加入

| 键 | 理由 |
| --- | --- |
| `DB_MIN_CONNECTIONS`、`DB_IDLE_TIMEOUT`、`DB_CONNECT_TIMEOUT` | 按 R-2 改为字面量，不再有旋钮 |
| `DB_LOGGING` | 按 R-6 待删除；若保留也不该出现在「照抄即用」的模板里 |
| `PS_RESULTS_GUEST_TTL_MS`、`PS_RESULTS_CLAIM_TTL_MS` | 按 R-1 删除 |
| `PS_RESULTS_RETENTION_MS` 等其余 9 个 `PS_RESULTS_*` | 有安全默认值，且改动影响面大（涉及已存数据视野），不宜放进「复制就能跑」的模板；写进参考手册即可。`PS_RESULTS_REPORTING` 已有注释占位，保留 |

### G-4 现有内容的两处修正

| 位置 | 问题 | 修正 |
| --- | --- | --- |
| `.env.example:7` | `TEST_DATABASE_URL` 注释示例用的是 Compose 开发账号（`miniapp_hub_test_runner` 之外的库名/端口组合），照抄无法通过测试角色护栏 | `docs/configuration-design.md:37` 已列为待改项，建议直接改成 `<专库占位，见 tests/README.md>`，不给具体 URI |
| `.env.example:5` | `DATABASE_URL` 给的是 `loco:loco`（Compose 初始账号），与「生产不要复用 Compose 账号」（`docs/wiki/local.md:62`）并存，容易被照搬 | 保留开发默认值但强化注释「仅本机 Compose；生产由服务管理器注入」 |

### G-5 无法放进 `.env.example` 的配置（需在参考手册标明）

`settings.platform.apps`（应用登记）、`settings.platform.private_files.enabled` + `storage`（私有盘根）、`settings.platform.redis.enabled` + `uri_env`、以及 `settings.products.precision_speed.candidates/public_egress/community_cursor_key_env/results_deployment_env` 这四块**只能写 yaml**，没有环境变量通道。`.env.example` 里已有的 `MINIAPP_REDIS_URI`、`MINIAPP_COMMUNITY_CURSOR_KEY`、`MINIAPP_RESULTS_DEPLOYMENT_SECRET` 只是**被引用的秘密名**，本身不启用任何东西——这一点必须在参考手册里说清，否则运维会以为设了 URI 就打开了 Redis。

---

## 八、实施顺序建议（等确认后执行）

| 阶段 | 内容 | 触及文件 | 可独立验收 |
| --- | --- | --- | --- |
| P1 | 删 R-1 两个死键 | `config/{development,production}.yaml`、`startup.rs`、`tests/precision_speed_results_http.rs` | `cargo test --workspace` + `cargo loco config-check -e development` |
| P2 | 补 R-4 范围校验 | `startup.rs`（调用已有的 `.validated()`） | 新增负例：`PS_HEALTH_MAX_NODES=99` 应被 `config-check --target start` 拒绝 |
| P3 | `.env.example` 补 `HOST`/`PORT` + 调度键注释块 + G-4 两处修正 | `.env.example` | 从干净副本起 `production` 模板可渲染（提供 HOST/DATABASE_URL 后） |
| P4 | R-2 三个 DB 键改字面量 | 两份 yaml | `tests/config_files_parse.rs` 通过 |
| P5 | §五 两个秘密改名 | `.env.example`、`docs/wiki/configuration.md`、`docs/wiki/precision-speed.md` | grep 全仓无旧名残留；PS 应用启动仍需新名 |
| P6 | 新增 `config/configuration-reference.yaml` 并接进文档索引 | 新文件 + `docs/wiki/configuration.md` | 文档链接检查 |
| P7 | 文档缺陷（§三 3.4）：`configuration-design.md:36` 的 `DB_AUTO_MIGRATE` 口径、C-16 的过时结论 | 两处 md | 人工核对 |

U-1 / U-3 / U-4 / U-5 / U-6 需先裁定再决定是否进 P 序列。

---

## 九、未覆盖与限制

1. **未运行**：本审计未启动 Hub、未连 PostgreSQL/Redis/微信/节点、未跑 `cargo test`、未跑 Bruno。全部结论来自静态代码与配置核对。
2. **R-6（`DB_LOGGING` 无效）属静态推论**，需一次本地实测确认；若实测有输出，该条降级为「保留并加风险说明」。
3. **R-5 的抖动量化**基于「读侧只认未过期证据 + 每轮最多 `max_nodes` 个」两点，未在真实目录上观察轮次；节点数 ≤ 3 时无抖动。
4. **跨仓部分**只读了 `precision-speed` 工作树 `t58-s0-cloud` 的 `env.d.ts`、`.env.example` 与 `hub-runtime.ts`；未核对该仓 `weapp-vite.config.ts` 是否另有 env 注入点。
5. 应用 UUID、真实 AppID、秘密值无法审计（不在仓库内，也不该在）。
6. 本报告与 `config/configuration-reference.yaml` 是唯一产出；未修改任何代码、yaml 或既有文档。
