# Hub 测速候选契约重构：报告

基线 `dev@ae0742e`，分支 `awsl1414/hub-candidate-contract`。四件事全部实现：候选级 `downloadUrl`、地域与运营商排序、健康三档、TTL 与并发。门禁全绿（含 `cargo test --workspace`，见下文数据库说明）。

---

## 1. 候选级 `downloadUrl`（node 模式恢复多条候选）

| 文件:行 | 改动与理由 |
| --- | --- |
| `src/miniapps/precision_speed/catalog/publication_gate.rs:8` | `RegionHint` 以 `crate::` 路径引入。集成测试把本文件当顶层模块包含，`crate::miniapps` 在那边靠测试文件顶部的 `use miniapp_hub::{miniapps, platform}` 别名解析（与既有 `crate::platform` 同一手法）。 |
| `publication_gate.rs:9-30` | `MAX_PUBLISHED_CANDIDATES` 文档重写：两种方式都出满 6，顺序由读侧打分决定，不再是「目录原始顺序截断」。 |
| `publication_gate.rs:54-119` | `DownloadSource.url` 改为 `Option<String>` 并在 `None` 时整键省略；`permitted` 拆成 `direct(url, domains)`（按 requestdomain 核对）与 `node()`（只有标签）两个构造器，让「地址在响应级 / 地址在候选」各自只有一条代码路径。 |
| `publication_gate.rs:153-158` | 删除 `DownloadPlan::candidate_limit()`：两种方式都是 6，这个分叉已无意义；`node` 分支从 1 改 6 正是本次的核心。 |
| `publication_gate.rs:162-186` | `Candidate.download_url` 可选，`skip_serializing_if` 让 `direct` 模式整键不出现。 |
| `publication_gate.rs:726-780` | 投影改为「收集可下发候选 → 按 `Rank` 排序 → 取前 6」；`Eligible.destination` 用规范化后的 WSS 地址去重（大小写/默认端口写法不同视为同一目的地，与原实现同义）。 |
| `publication_gate.rs:782-845` | 新增 `eligible_candidate`：集中适配器白名单、端点形状、双栏、**节点模式下逐条核对候选 `downloadUrl` 的 requestdomain**、端点事实与健康。遇到未登记的下载地址只剔除该候选，不连坐整条响应。 |
| `publication_gate.rs:847-935` | `qualify` 返回 `(Candidate, HealthTier, completed_at_ms, expires_at_ms)`，把排序需要的事实一并带出，避免二次查证据。 |

响应级 `download.url` 在 `node` 模式不再存在；OpenAPI 中 `DownloadSource.required` 从 `["url","source"]` 变为 `["source"]`。

## 2. 地域与运营商排序

| 文件:行 | 改动与理由 |
| --- | --- |
| `src/miniapps/precision_speed/catalog/web_job/node.rs:14-33` | `Member` 增加 `lat`/`lon`。文档写明**不存 `distance`**：那是服务端相对它看到的请求来源算的距离，对具体用户无意义。 |
| `web_job/node.rs:107-118` | `Node::parse` 解析坐标；`coordinates()` 成对校验，任一缺失/越界/非数值就整对丢弃。 |
| `web_job/node.rs:196-212` | `coordinate(obj, key, bound)` 接受字符串（接口实际形状 `"38.020000"`）与数字，只收有限值且在范围内。 |
| `src/miniapps/precision_speed/catalog/publication_facts.rs:38-56` | 发布事实 `Member` 增加 `#[serde(default)] lat/lon`；缺省即 `None`，不影响准入。 |
| `src/miniapps/precision_speed/catalog/bridge.rs:47-62` | `fact_member` 透传坐标。 |
| `src/miniapps/precision_speed/catalog/publication_snapshot.rs:76-106` | `current()` 新增 `region: Option<&RegionHint>`，`assemble` 把它放进 `Snapshot.region`：地域提示与节点证据在同一读视图里，投影只读这一份快照。 |
| `publication_snapshot.rs:170-178` | `Node` 填入 `member.lat/lon`。 |
| `src/miniapps/precision_speed/catalog/publication_gate.rs:615-628` | `Snapshot.region` 字段与理由（没有提示时不把「查不到」当同城）。 |
| `src/miniapps/precision_speed/candidates.rs:186-215` | `SnapshotReader::current` 不再丢弃 `_hint`，把它交给 `publication_snapshot::current`。 |
| `src/miniapps/precision_speed/catalog/region_rank.rs`（新增） | 权重、`Rank::order`、`haversine_km`、`province_center`、`Position::new`。模块文档给出每个权重的理由与「运营商为什么必须是独立比较键」：其余项合计可达 1250 > 运营商项 1000，纯加法会让同城跨网节点压过同网异地节点。分数用 `total_cmp`，同分按候选 ID 字典序。 |

用户侧坐标来源：XDB 只给到省市与运营商，给不出经纬度，因此用 31 个省会坐标近似用户位置，同市/同省加分承担更细的地理信号（`region_rank.rs:175-215` 有完整表与理由）。

## 3. 健康三档

| 文件:行 | 改动与理由 |
| --- | --- |
| `publication_gate.rs:461-476` | `Completion` 去掉 `binding`/`completed_at_ms`：它只描述「这一轮的双向测量」。归属上移到 `Health`，因为降档证据没有本轮测量但仍需同一套归属校验。 |
| `publication_gate.rs:491-510` | `Completion::is_valid(round, budget)`：只判双向证据自洽与额度。 |
| `publication_gate.rs:512-533` | `HealthTier`（healthy/degraded/dead）与 `token()`。 |
| `publication_gate.rs:535-559` | `HealthEvidence`：`Healthy { completion }` / `Degraded` / `Dead`，serde tag `tier`，落库与日志共用同一组令牌。 |
| `publication_gate.rs:549-595` | `Health { binding, completed_at_ms, expires_at_ms, current_round, failure_streak, evidence }` 与 `tier()`、`valid_for()`。`valid_for` 是唯一读侧判定：`Dead` 永远 false，`Degraded` 只查归属与窗口，`Healthy` 额外要 completion 自洽。 |
| `publication_snapshot.rs:220-268` | `HealthRecord` 新形状（`completedAtMs`、`failureStreak`、`evidence`），`into_health`/`From<&Health>` 同步。`failure_streak` 有 `serde(default)`：缺字段按 0 处理。 |
| `publication_snapshot.rs:150-160` | `assemble` 排除 `tier: dead`（退场标记永不成为候选），`health.completed_at_ms` 取代 `health.completion.completed_at_ms`。 |
| `src/miniapps/precision_speed/catalog/health.rs:443-453` | `PROBE_CONCURRENCY = 4`、`MAX_FAILED_ROUNDS = 3`，各自写明取值的理由。 |
| `health.rs:456-497` | `execute` 改为有界并发（`stream::iter(probes).buffer_unordered`），先把每节点的 future 建好再交队列以避免生命周期推断问题。`Counts` 保持三字段不变（任务层不接收新字段）：`measured` 计写入可发布证据（healthy+degraded），`failed` 计退场。 |
| `health.rs:499-596` | `measure_node`：全段通过 → `healthy` 且 streak 归零；`Attempt::Failed` 时按 `is_hard_failure` 与 `streak+1 >= MAX_FAILED_ROUNDS` 决定 `dead` 还是 `degraded`；写前自检不过直接退场。任何路径都不碰其它节点的证据。 |
| `health.rs:598-621` | `publish`：健康行 + 计量行（healthy 与 degraded 共用，降档也保留额度声明）。 |
| `health.rs:624-650` | `retire`：先 `clear_node_evidence`（失败关闭：删同代健康与计量），再写一条 `tier: dead` 标记。标记不是可发布证据，只保住连续失败轮数——否则「连续 3 轮」会因删证据清零而失效，节点以 2/3 节奏反弹回候选。 |
| `health.rs:652-657` | `is_hard_failure`：只有 `latency-tls`（连 TLS 都没建立）与 `budget`（本地预算不自洽）算硬失败；其余阶段失败都可能是本机出口或跨网策略，判 `degraded`。写前自检不过以 `evidence-invalid` 退场。 |
| `health.rs:359-388` | `health_streaks`：读上一轮健康行的 `failure_streak`；损坏或缺失按 0（调度辅助输入，不阻断整轮）。 |
| `health.rs:135-140`、`health.rs:184-262` | `NodePlan.failure_streak` 与 `plan()` 接线。 |

## 4. TTL 与并发配置

| 文件:行 | 改动与理由 |
| --- | --- |
| `health.rs:70-113` | `Settings` 默认 `max_nodes: 16`、`ttl_ms: 60 分钟`；`validated` 的 ttl 上界 1800000 → 7200000。文档写明「TTL ≥ 2 × 覆盖周期」及当前取值来源，并说明为何不把 30 分钟排程周期写进运行期校验（cron 在 `scheduler.yaml`，硬编码会把同一件事写在两处）。 |
| `config/development.yaml:50-52`、`config/production.yaml:52-54` | `PS_HEALTH_MAX_NODES` 默认 16、`PS_HEALTH_TTL_MS` 默认 3600000。排程本就是 `:02`/`:32`，未改。 |
| `config/configuration-reference.yaml:529-560` | 两个键的默认值、范围与结构约束整段重写（含「TTL 等于周期是只发一条候选时随机撞坏节点的直接原因」）。 |

## 5. 测试

新增/重写用例（都在 `catalog/**` 的可连带维护范围内）：

- `publication_gate_tests.rs`：`n03_node_plan_publishes_every_candidate_with_its_own_download`（node 6 条各带自己的 `/download`、响应级无 `url`；direct 6 条都不带该字段、响应级有 `url`）、`n03_node_download_must_be_permitted_by_the_request_column`（未登记剔除该候选；全剔除才 503；direct 不看节点 `/download`）、`n07_candidates_are_ordered_by_region_and_the_order_is_reproducible`（同城 > 同省 > 外省，重复投影同序，无提示时按 ID）、`n07_degraded_candidates_stay_published_and_dead_ones_never_do`。
- `region_rank.rs` 内联测试：运营商优先（构造跨网节点总分更高仍排在后面）、同城/同省层级、距离衰减到 0、缺坐标不加分、haversine 对已知城市对、新鲜度线性衰减、31 个省会坐标齐全。
- `health_tests.rs`：`download_failure_keeps_degraded_evidence_and_replaces_stale_rows`、`upload_receipt_mismatch_never_constructs_completion`（都改为断言降档证据）、`tls_failure_retires_the_node`、`repeated_degradation_retires_the_node`（streak 到 3 退场、下一轮仍 dead）、`a_single_degraded_round_stays_publishable`。
- `web_job/tests.rs`：`coordinates_are_kept_for_ranking_and_never_gate_the_directory`（真实夹具 15 条全部带字符串坐标；越界/非数值整对丢弃；数字形式接受；不落 `distance`）。

同步更新了集成测试里的夹具（`tests/precision_speed_*.rs`，机械改动：`Member` 增 `lat/lon`、`current()` 增 `region` 参数、`HealthRecord` 新形状）与 `tests/bruno/live/precision-speed/candidates/get-candidates.bru`（按 `download.source` 分派断言候选是否带 `downloadUrl`）。

## 6. 门禁输出

`cargo fmt --all -- --check`

```text
fmt exit=0
```

`cargo clippy --workspace --all-targets --locked -- -D warnings`

```text
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.25s
clippy exit=0
```

`cargo api-docs --check`

```text
docs/api/openapi.json 已同步。
docs/api/openapi-service.json 已同步。
api exit=0
```

`python3 -B scripts/check-api-docs-counts.py` → `API 文档的路径与操作计数与生成物一致。`
`OPENSPEC_TELEMETRY=0 openspec validate --all --strict --no-interactive` → `Totals: 38 passed, 0 failed (38 items)`

`cargo test --workspace --locked`（`TEST_DATABASE_URL` 指向本轮本机一次性回环专库）

```text
failed bins: 0
total passing: 749
```

尾部（doc-tests）：

```text
   Doc-tests miniapp_hub
running 0 tests
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

**数据库说明。** 本机原本没有可用的 `TEST_DATABASE_URL`（主工作树 `.env` 里的那条指向 `192.168.255.155`，非回环，测试护栏会直接拒绝）。为让门禁真正跑通，本轮按 `tests/README.md` 的隔离约定起了一次性实例：`initdb` 到 `$TMPDIR/ps-verify-hub/data`，只监听 `127.0.0.1:65432`，建 `miniapp_hub_test_runner` 登录角色与 `miniapp_hub_test` 库（库属主 `postgres`）、撤回 `public` 上的 `CREATE`、只授予该库 `CONNECT/CREATE/TEMPORARY`，未触碰开发库与其他实例。跑完后该实例仍在本机运行，可按需 `pg_ctl -D /tmp/ps-verify-hub/data stop` 回收。

## 7. 未完成项

1. **前端仓 `precision-speed` 的候选 DTO 未改**（本任务明确只做 Hub）。现状：前端仍要求响应级 `download.url` 必填、候选无 `downloadUrl`，因此前端不改，node 模式会整批拒掉新响应。需要的 DTO 规则：候选 `downloadUrl` 在 `source: node` 时必填、`direct` 时禁止；响应级 `download.url` 在 `node` 时允许缺失。Hub 侧的 OpenAPI（`DownloadSource.required = ["source"]`、`Candidate.downloadUrl` 可空）与 `docs/api/README.md` 已按新契约更新，可直接作为那一次交付的依据。
2. **真实节点与真机验收未做**：微信合法域名、真实 `requestdomain` 下的 14 个 `node-*.speedtest.cn` 候选、真实公网测速与 iOS/Android 真机均未验证。本轮只用受控夹具与隔离专库。
3. **`health.max_nodes: 16` 的前提是「目录可测节点数 ≤ 16」**：当前采集作业不带 `limitNodePage=999`，HTTPS 池只有十几个成员。若将来把采集扩到研究仓实测的 118 条，覆盖周期会变成 ⌈118/16⌉ × 30 分钟 ≈ 4 小时，`ttl_ms` 需要跟着提到 ≥ 8 小时（`validated` 的上界 7200000 届时也要放宽）。这一点写在 `configuration-reference.yaml` 与 `catalog.md` 的约束说明里，但没有做运行期校验。
4. **`Counts` 没有单独统计降档数**：`src/tasks/precision_speed_health_measure.rs` 不在本任务的可写路径内，`Counts` 只能沿用 `measured`/`failed`/`skipped` 三字段，降档计入 `measured`（写入可发布证据）。逐节点的 `tier` 与 `failure_streak` 在 `precision_speed_health_degraded` 日志里，汇总日志里看不到降档条数。
5. **超出可写路径但必须同步的文件**：`tests/precision_speed_*.rs`（5 个）、`tests/bruno/live/precision-speed/candidates/get-candidates.bru`、`docs/api/README.md` 与 `docs/api/openapi.json`。前两类不改则 workspace 编不过或断言旧契约，后两者是 AGENTS.md 要求的接口文档同步与 `cargo api-docs --check` 的前提。`src/**` 的公共接口与平台层未动。
