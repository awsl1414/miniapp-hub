# Precision Speed 目录合流验收交接

本页为 2026-12-01 冻结快照。候选路径经 `7bf820f` 迁入产品命名空间，后由 `5fc690f` 定名为 `/api/v1/apps/{app}/precision-speed/candidates`；正文保留原样，其中当时的 `/speed-test-candidates` 与 `speed-tests/candidates` 写法只代表当时事实，两者现均返回 `404`。

## 基线与合流范围

Hub `dev@f024ee4`；合流前 `git diff --full-index --binary HEAD` 的 SHA-256 为 `e9dfccf32632af5fd5efdba6ab0f8feb765fce80e525d762ab7ac59bc59a78bd`，对应 `task_75455e7a3f55` 的复核。交付后排除本轮文档和 `src/miniapps/precision_speed/catalog/sync_http_tests.rs` 后，同一跟踪补丁散列仍一致。冻结的运行时、配置模板、迁移均未修改。五个 A1 文件只叠跟踪差异并校正候选审计描述，保留 D4 增量及既有勾选；6.5 和 V1 未签收。

主树只读对照发现以下合流注意点，未覆盖主树任何文件：

- `design.md` 的「节点目录」频率行两边都替换了旧「默认每天」措辞，最终合并应保留现行基线默认关闭、合流候选按 03:00 UTC 运行的区分；保留主树开篇链接、同步失败及迁移计划调整。
- `dispatch-plan.md` 的候选新增工作包紧邻主树已改的 `Open Inputs`；保留新增 D1–D5 表与主树「待验收」段，不恢复已完成任务的旧派发口径。主树的冻结基线说明、H2、V0 改文仍由主编排保留。
- Hub 运行参考 `docs/server-notifications.md` 正从长手册缩为 Wiki 索引；主树还有 `docs/wiki/status.md` 的章节重组，以及目录技术页起段和 Wiki 现行用法修订。候选只增分节，合入时应把目录专路段留在主树选定的通知技术参考位置；不回填旧版手册，也不恢复已移除的库存页链接。其他新增段可移入对应章节。

## 两端合同对账

客户端仅只读 `dev@fc3b7d7`。`src/platform/speed-test/hub-candidates.ts` 请求现有匿名候选接口 `GET /api/v1/apps/{app}/speed-test-candidates`，校验 `snapshot_version`、候选字段及 `/hello`、`/download`、`/upload` 同源三元组后传给 `transport.ts`。探测、下载用 GET，上传用携带 `ArrayBuffer` 的 POST；三路均经 `http-request.ts` 走 `src/platform/wechat/request.ts` 的 `wx.request<ArrayBuffer>`。Hub 和节点都按 `request` 类别核对，但 Hub 域名单列；不要因为字段叫下载或上传改填 `downloadFile`、`uploadFile`。候选 URL 没被域名投影改写；告警按有效端口合并隐式端口和显式 `:443`，微信配置证据须按原始端口写法逐 URL 核对，不以告警或 `Accepted` 代替目标 AppID 合法域名、生效、准入或真机证据。OpenAPI 和 Bruno 请求契约不变，前端无文件改动。

## 执行过的最短安全闭环

按 [数据库护栏](../../../tests/README.md) 新建 PostgreSQL 17.12，回环 `127.0.0.1:55411`、PID 10928。管理员通过临时 socket 建独享库和最小权限 SCRAM 测试角色，撤公共库权限及 `public` schema 的 `CREATE`，测试角色非库 owner，只有专库 `CONNECT, CREATE`。清除开发连接、`PG*` 和 Redis 变量，仅显式注入一次性 `TEST_DATABASE_URL`，不输出连接字符串。

- 真实 CLI 用例从空临时目录创建开发配置，把 `sync_enabled` 保持 `false`，实际预建普通槽文件并配置绝对路径；子进程清空继承环境，仅加载隔离配置和独享 schema。`task precision_speed_sync` 打印未启用并成功退出，`task notifications_check` 在总门和独立门开启但缺专路时报 `ops-catalog-discovery missing-route invalid` 并失败；`scheduler --config … --list` 列出 `precision_speed_sync` 和 `0 0 3 * * *`，不启动调度或外送。
- UTC：只读已锁定 Loco 1.3.1 `scheduler.rs`，运行路径用 `cron.next_after(chrono::Utc::now())`，`run_on_start: false` 由配置给出。将同版 `scheduler/cron.rs` 原样复制到临时 Cargo 工程，以锁定的 `chrono 0.4.45` 离线执行 `TZ=Pacific/Honolulu cargo run --offline --quiet --manifest-path <临时目录>/Cargo.toml -- '0 0 3 * * *'`，再以 `TZ=Asia/Shanghai` 重复。两个环境均验证 `02:59:59Z` 的下一次为当日 `03:00:00Z`，恰在 `03:00:00Z` 的下一次为次日 `03:00:00Z`；同一前置时间以 `-10:00` 和 `+08:00` 表达结果相同。没有等待实际时点，也没有启动受管调度。
- 坏 CSV：以回环响应提供合法提交引用和 HTTP 200 的坏 `CN.csv`（缺必需表头），走正式 `fetch_main`／`publish_from` 接缝，得到 `InvalidCsv`，完整 head 与最近联网成功证据均不变。只替换回环 URL/时间，未调用真实 GitHub；与 CLI 默认关闭证据分开。
- 跨 UTC 日：独立连接先读已认领批次和逐路结果。在专库将该合成批次的 `claimed_at` 向前移 25 小时以释放当前 UTC 日资格，不改系统时钟或审计内容；以同内容再次发布，零派发、旧结果不变。再发布未见域名只认领、派发新的一个键，证明单日限额没有掩盖旧批次重放。使用 D4 模板与测试渠道替身，不请求真实接收端。

```sh
cargo test --offline --locked --lib download_failures_and_cas_preserve_last_valid_head -- --test-threads=1
cargo test --offline --locked --lib partial_route_keeps_deadline_skip_and_selected_success_in_one_audit -- --test-threads=1
cargo test --offline --locked --test precision_speed_catalog_alert_flow -- --test-threads=1
cargo fmt --all -- --check
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
OPENSPEC_TELEMETRY=0 openspec validate --all --strict --no-interactive
CARGO_NET_OFFLINE=true cargo api-docs --check
git diff --exit-code HEAD -- docs/api/openapi.json
git diff --check
```

三个命中用例通过。双仓各跑严格 OpenSpec：Hub 15 项，客户端同基线独立工位 6 项；格式、Clippy、OpenAPI 及差异检查通过；受影响的文档共核对 80 个本地链接和锚点，无缺失。专库退出前隔离 schema 和测试角色连接均为 0；停库后 `pg_isready` 无响应、`lsof` 无监听、`ps` 查不到原 PID，临时库目录已删除。未重跑原审查或整套回归。

## 停用、恢复及不能签收的事项

现行用法与候选见[目录 Wiki](../../wiki/precision-speed.md#目录调度与发现通知候选)（通知子系统已随通知能力退役，不再有独立 Wiki 页）。关闭目录告警独立门，等在途结束再撤凭据；目录本身可继续同步，待发留给之后符合条件的轮次。停同步需同时停触发、关联网门并确认无在途作业；恢复不补跑错过时点或重发旧批次。未运行真实供应商、目录外网正常路径、实际 UTC 调度、设备、DevTools 或目标 AppID。没有复现服务端提交成功但客户端断线未获确认的物理故障；已验数据库明确拒绝不能替代它。

现有批次诊断是后端内部只读方法，不是值守可运行的命令。最小后续方案是独立审查按单批次 ID 的无网络内部管理命令（或经授权的只读运维视图），复用现有读取，按部署授最小只读权限，只显示来源、批次、UTC 日、计数和脱敏分类，区分历史无证据、初始未知与已记录结果；不授认领或写权限，不开放 HTTP，不使未知变成重试指令。在前一轮合流时此能力尚未实现，后续增量见下节。真实启用、权限、外部监控、双仓正式签收仍由主编排另行处理。

## 值守只读入口追加验收

新增 `precision_speed_catalog_batch`，仅复用两个现有目录读端口；不改变认领、结果写回、迁移或配置模板。两次查询使用同一个 PostgreSQL `REPEATABLE READ READ ONLY` 快照，读成功后才输出。任务从已授权的受管环境取得数据库读凭据，命令参数只选批次，不代表操作者身份。真实 Loco `task` 在专用干净配置和最小读角色下可正常启动，无需给予迁移表、序列或任何写权限；不启动应用服务或调度。

### 隔离复现

1. 按 [专库护栏](../../../tests/README.md) 启动新回环 PostgreSQL，注入 `TEST_DATABASE_URL`，清除继承的开发连接、`PG*`、Redis 及遥测配置。专库管理员在同一实例另建 `miniapp_hub_catalog_reader`，启用 `LOGIN`，不用超管、建库、建角色、复制、绕过行安全或角色成员权限；使用 `openssl rand -hex 24` 生成一次性密码并走本机受保护的注入路径，不记录 URI 或密码。只授专库 `CONNECT`；由夹具的 schema 所有者在每轮迁移后授予[最小列读权限](catalog.md#目录发现与审计候选)。不改共享库或真实账号。
2. 注入 `TEST_CATALOG_READER_PASSWORD` 后运行下列定向命令。夹具会从空 schema 迁移、发布合成目录，生成现有批次、初始／最终状态及历史无证据，并用 `env_clear` 调用真实二进制，只注入只读 `DATABASE_URL` 与 `LOCO_CONFIG_FOLDER`。读角色不参与播种。

   ```sh
   cargo test --offline --locked --test mod catalog_batch_cli_reads_full_snapshot_without_write_privileges -- --ignored --test-threads=1
   cargo test --offline --locked --test precision_speed_catalog_discovery -- --test-threads=1
   ```

3. 单次人工执行时，使用独立配置目录里的 `development.yaml`，由受管环境注入只读 URL（含目录 schema 搜索路径）。下面是受控用例使用的配置，不复制联网任务配置，不配置任何外部依赖：

   ```yaml
   logger: {enable: false, level: error, format: compact}
   server: {port: 5150, binding: '127.0.0.1', host: 'http://127.0.0.1:5150'}
   workers: {mode: BackgroundAsync}
   database:
     uri: '<%= get_env(name="DATABASE_URL") %>'
     enable_logging: false
     connect_timeout: 3000
     idle_timeout: 60000
     min_connections: 1
     max_connections: 1
     auto_migrate: false
     dangerously_truncate: false
     dangerously_recreate: false
   ```

   以上配置由自动用例在夹具仍存在时加载；用例退出即清理临时配置与 schema。若管理员另行保留受控夹具，可运行 `miniapp_hub-cli --environment development task precision_speed_catalog_batch batch_id:1` 查合成首批；`batch_id:0`、省略参数或重复传参均报「需要且仅接受」，有效但不存在的 ID 报「目录发现批次不存在」。正常返回全量规范键及分类，不输出原始 URL 或渠道详情。验收结束先退出命令、停用受管执行及撤销凭据，然后销毁专库；恢复仅重新授予独立读取权限并查已知批次，不开启告警、不补发。

### 结果与边界

真实 CLI 读取了 171 个键，覆盖告警最多 170 项的边界；区分历史无渠道证据、初始 `unknown/skipped` 和写回后仍 `unknown`，并提示 `accepted` 不代表送达。负例验证正 `i64` 上界的未知 ID、溢出、零、负数、错误键、空值与重复参数。读角色无法调用认领，也不能写批次、待发键、渠道结果或推进认领序列；有效及无效查询前后的批次（含 UTC 日限额）、待发项、审计及序列均相同。

追加验收共 6 项通过（1 个真实 CLI 用例、5 个目录发现回归）。最终专库 `127.0.0.1:64908`／PID `35922` 退出前残留隔离 schema 和两个测试角色连接均为 0；停库后 `pg_isready` 无响应、无监听、旧 PID 不存在，临时目录已删除。`cargo fmt --all -- --check`、`cargo clippy --offline --workspace --all-targets --locked -- -D warnings`、OpenSpec strict（15 项）、`cargo api-docs --check`、OpenAPI 零差异与 `git diff --check` 均通过，40 个本地链接及锚点无缺失。

这不是查询 API、身份系统或泛化监控；未验真实宿主执行限制、数据库部署权限、真实监控、调度、上游或渠道。6.5 和 V1 保持未勾选。

## CLI 启动失败脱敏复验

真实二进制使用无法解析的合成数据库 URI：连接器在解析时失败，没有打开连接。修复前回归命中 URI 出现在输出中的断言，未回显原错误；修复后退出码仍为 1，标准输出为空，标准错误只有「无法连接数据库，请检查数据库配置与访问权限」。共同入口只将返回的错误映射到固定诊断和非零退出，不输出 `Debug`、`Display` 或错误链。保留了已核对的任务文案、通知结构化摘要，以及 Redis 配置、超时与认证分类；`doctor` 仍使用独立脱敏路径。

用 `cargo test --offline --locked --test diagnostic_cli` 复现无连接回归和帮助检查。按上节准备专库，重跑单批用例；夹具在成功读取后撤销审计表 `recorded_at` 的列读权限，再查同一个存在批次，确认退出非零、无部分清单、标准错误只有固定读取失败。缺参、未知批次沿用各自固定消息。相邻回归使用 `precision_speed_catalog_alert_flow`、`notifications_ops` 与 `platform_runtime_cli` 中的平台登记、Redis 分类用例；Redis 仅使用现有独享回环替身。

最终定向回归 8 项通过：无连接诊断 3 项、批次查询、目录通知、原会话通知、平台登记和 Redis 各 1 项。`fmt`、Clippy、OpenSpec strict（15 项）、OpenAPI 同步及零差异、差异检查和 9 个本地链接与锚点检查通过。最终 PostgreSQL `127.0.0.1:52889`／PID `51570` 退出前隔离 schema 和测试角色连接均为 0；停库后无响应、无监听、旧 PID 不存在，临时目录已删除，回环 Redis 子进程已退出。

专用配置不得设置 `database.run_on_start`，并关闭自动迁移、重建、清表和数据库语句日志。Loco 会在执行任务前创建上下文，且能在连接阶段执行配置好的 `database.run_on_start`；任务体的只读事务不能限制启动 SQL。边界固定的是返回给 CLI 的错误，不接管其他命令的运行时日志；源码另见 Loco `boot.rs` 的调度器和 worker 错误日志会格式化错误，未在本轮触发或修改。未验证生产日志、真实凭据、部署权限或外部服务。

## CLI 固定诊断分类复验

只恢复应用登记冲突、未知目录版本、发布版本冲突，以及同步限流（HTTP 429）、获取超时、CSV 格式无效的固定诊断。应用登记失败在 `persist` 中从模型错误转成 Loco `Error::Message`，因此只精确匹配已核对的静态文案；回退和同步使用 `Error::Any` 内的具体领域类型，不查看错误链。其他 HTTP 状态、底层 I/O 超时、存储错误和带动态文本的消息不会误报为这些分类或回显原始内容。

真 CLI 的应用登记冲突和未知快照用例修前均因缺少固定诊断而失败；修后退出码为 1，返回对应诊断，应用登记计数与目录 head 不变。隔离环回上游用例验证 429、下载超时、坏 CSV 和过期发布序号的原有结果；独立类型映射用例覆盖这些结果与未知错误的通用回退。没有用 CLI 触发真实固定上游。`doctor`、帮助及无连接启动失败脱敏用原回归验证。

定向回归 8 项通过（真 CLI 2 项、受控上游 2 项、类型映射 1 项、无连接诊断 3 项）。`fmt`、全目标 Clippy、OpenSpec strict（15 项）、OpenAPI 同步和零差异、差异检查及交接页下 5 个本地链接与锚点检查通过。红、绿各使用新专库，分别为 `127.0.0.1:56844`／PID `60564` 和 `127.0.0.1:57170`／PID `62728`；退出前隔离 schema 和测试角色连接均为 0，停库后无响应、无监听、无旧 PID，临时目录已删除。未验实际部署、正式上游或生产日志；6.5 和 V1 未勾选。

范围外：目录技术页要求离线补导使用完整非全零的小写提交 SHA 和常规文件；当前 `precision_speed_import` 将 `SyncError::InvalidSourceRef`／`InvalidFile` 包为 `Error::Any`，仍落通用固定失败。应用配置解析生成的其他具体错误也不在本轮白名单内；没有扩大范围或恢复原始错误透传。
