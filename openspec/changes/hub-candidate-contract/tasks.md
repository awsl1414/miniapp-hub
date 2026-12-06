# Tasks

## 1. 候选级 `downloadUrl`

- [x] 1.1 `Candidate` 增加可选 `downloadUrl`：`node` 模式必带该节点自己的 `/download`，`direct` 模式序列化时整键省略。
- [x] 1.2 `DownloadSource.url` 改为可选：`direct` 构造时写入并按 requestdomain 核对，`node` 构造时不带地址。
- [x] 1.3 删除 `DownloadPlan::candidate_limit()`，两种方式的候选上限都取 `MAX_PUBLISHED_CANDIDATES`（6），常量文档说明为何不再区分。
- [x] 1.4 节点模式下逐条按应用 `requestdomain` 核对候选下载地址；未登记的候选不下发。
- [x] 1.5 单元测试：`node` 模式 6 条候选每条自带自己的下载地址、响应级无 `url`；`direct` 模式 6 条候选都不带该字段、响应级有 `url`；未登记的下载地址剔除该候选而不是整条 503。

## 2. 地域与运营商排序

- [x] 2.1 `web_job::node::Member` 与发布事实 `Member` 增加 `lat`/`lon`；采集层解析字符串坐标（数字同样接受），成对校验，丢弃接口的 `distance`。
- [x] 2.2 `bridge` 把坐标透传到发布事实，`publication_snapshot::assemble` 填进 `Node`。
- [x] 2.3 新增 `catalog/region_rank.rs`：权重、haversine、省份省会坐标表、`Rank`/`order`（运营商为第一比较键，分数用 `total_cmp`，同分按候选 ID）。
- [x] 2.4 `RegionHint` 接线：`SnapshotReader::current` 把提示传进 `publication_snapshot::current`，`Snapshot.region` 参与投影。
- [x] 2.5 `project_with` 在 `take(MAX_PUBLISHED_CANDIDATES)` 之前按 `Rank` 排序。
- [x] 2.6 单元测试：同运营商排在跨运营商之前（构造两个节点，跨网节点靠其余加分总分更高）、同城优先同省、距离衰减到 0、缺坐标不加分、haversine 与已知城市对相符、同一 `RegionHint` 下投影顺序可复现。

## 3. 健康三档

- [x] 3.1 `HealthTier`（healthy/degraded/dead）与 `HealthEvidence`（`Healthy { completion }` / `Degraded` / `Dead`）。
- [x] 3.2 `binding`、`completed_at_ms` 从 `Completion` 上移到 `Health`，`failure_streak` 落进健康记录。
- [x] 3.3 `Health::valid_for` 作为唯一读侧判定；`assemble` 先排除 `tier: dead`。
- [x] 3.4 健康作业按阶段分类：`latency-tls` 与 `budget` 判硬失败 → `dead`；`latency-upgrade`/`latency-accept`/`latency-echo`/`download`/`upload` 判 `degraded`（保留证据 + 计量，写 `failure_streak`）。
- [x] 3.5 连续 `MAX_FAILED_ROUNDS`（3）轮只到降档 → `dead`：先删同代健康与计量（失败关闭），再写 `tier: dead` 标记以保留连续轮数；`plan` 读回上一轮 streak。
- [x] 3.6 单元测试：降档证据保留且仍能投影成候选（带自己的 `downloadUrl`）、TLS 不通即退场并清计量、streak 到 3 退场且下一轮仍是 `dead`、单次降档可发布。

## 4. 并发与 TTL

- [x] 4.1 `execute` 改为 4 路有界并发（`PROBE_CONCURRENCY`），每节点独立测量与写库，失败关闭仍是逐节点的。
- [x] 4.2 `health.max_nodes` 默认 6 → 16，`health.ttl_ms` 默认 30 分钟 → 60 分钟，区间上界 1800000 → 7200000。
- [x] 4.3 同步 `config/development.yaml`、`config/production.yaml`、`config/configuration-reference.yaml`（含结构约束说明）。
- [x] 4.4 现有轮换/测量用例按新语义更新（降档也计 `measured`）。

## 5. 契约与文档

- [x] 5.1 `cargo api-docs` 重新生成 `docs/api/openapi.json` 与 `docs/api/openapi-service.json`：`downloadUrl` 进 `Candidate`，`DownloadSource.url` 变为非必填。
- [x] 5.2 `docs/api/README.md` 候选契约两段按新形状重写，并通过 `scripts/check-api-docs-counts.py`。
- [x] 5.3 `docs/wiki/precision-speed.md`：候选响应说明、健康作业三档/并发/配置、失败原因与档位、下行来源表。
- [x] 5.4 `docs/wiki/status.md`：下行来源条目改写，新增候选排序与健康三档条目。
- [x] 5.5 `docs/miniapps/precision-speed/catalog.md`：参数区间、新增「健康结论的三档与并发」与「候选排序」两节。

## 6. 门禁

- [x] 6.1 `cargo fmt --all -- --check`
- [x] 6.2 `cargo clippy --workspace --all-targets --locked -- -D warnings`
- [x] 6.3 `cargo api-docs --check`
- [x] 6.4 `cargo test --workspace --locked`（需要 `TEST_DATABASE_URL`；本轮在本机一次性回环专库上跑通）

## 7. 未完成

- [ ] 7.1 前端仓 `precision-speed` 的候选 DTO 同步（候选 `downloadUrl` 在 `node` 必填、`direct` 禁止；响应级 `download.url` 在 `node` 允许缺失）——本任务只做 Hub。
- [ ] 7.2 真实节点、微信合法域名与 V1 真机验收：本轮只用夹具与隔离专库。
