# T2 候选链路贯通与契约扩展验收

本页记录 T2 工位在 Hub 仓交付的内容：候选从「生产装配为空」到「读发布事实、端点技术事实、健康与计量并投影」的完整链路，以及依据 T5 实测协议扩展的候选端点契约。证据用隔离 PostgreSQL 专库与标准路由复现，不代表真实节点已通过双向测量。

## 一、裁定结论

**候选 200 的最小正确路径是 B（受控合成证据）+ A 的协议契约扩展，生产保持闭锁。**

依据：

- 主规格 [`precision-speed-testing`](../../../openspec/specs/precision-speed-testing/spec.md) 与变更任务 1.6 已取消「批准/许可」语义，发布前提是：目录在册、微信双栏对账、当前双向健康、计量可用、截止有效。规格同时要求健康必须来自同轮有效下载字节与上传实收回执，`/hello`、WS 101 或八字节存活标记不能替代。
- 旧实现的根因不是「库里没有节点」，而是 `src/app.rs` 装配 `CandidateRuntime` 时传入 `None` 读取器，读取器层直接 503；即使手写数据也不会变 200。此外迁移中没有端点事实、健康与计量三张表，也没有生产 `EvidenceReader`。
- T5 实测（[`ws-protocol-research.md`](ws-protocol-research.md)）确认：延迟走 `wss://…/ws` 文本回显，吞吐走同主机 `GET /download?size=N` 与 `POST /upload`，上传回执为 `upload size:<N>`。原候选契约只有 `socketUrl` 与单一 `control`，客户端无从执行吞吐测量，`download_end` / `upload_end_receipt` 也无从产生。

因此交付分两层：

1. **产品链路骨架（本仓代码/迁移，可独立验收）**：装配真实发布读取器、新增三类证据表与生产读口、采集批次到发布事实的桥接、适配器白名单、健康/计量写口、目录桥接作业。
2. **真实测量证据（不在本仓伪造）**：健康与计量记录只能由真实测量适配器与健康作业写入；本工位不构造任何真实吞吐结论。生产装配在缺少这两类证据时仍按设计 `503`。

未采纳 C（放宽判定）：那会直接违反主规格「有 101 或送出但无实收」场景，等于把未验证协议下发为可测节点。

## 二、候选契约扩展

依据 T5 实测，`Candidate` 与 `Endpoints` 新增两个 HTTPS 吞吐端点，并纳入端点指纹与事实绑定：

| 字段 | 类型 | 说明 |
| --- | --- | --- |
| `socketUrl` | `wss://` | 延迟测量：文本帧 `PING <ts>` 回显 |
| `downloadUrl` | `https://` | 下载测量：`GET …?size=N&r=<rand>` |
| `uploadUrl` | `https://` | 上传测量：`POST …?r=<rand>`，回执 `upload size:<N>` |
| `control` | 标记联合 | `{"kind":"socket"}` 表示延迟由 WS 完成；`https-request` 仅表示控制用途 |
| `budget` | 对象 | 与之前一致，按产品上界裁剪 |

约束：

- 三个端点必须同属一个完整多标签 DNS 主机；`downloadUrl`/`uploadUrl` 的 `https` 与 `socketUrl` 的 `wss` 都走同一实际端口（当前节点为 51090）。
- `Endpoints::fingerprint()` 覆盖 `socketUrl`、`downloadUrl`、`uploadUrl` 与 `control`；`EndpointFacts` 的指纹必须与之相等，否则该节点没有当前证据。
- 微信 `requestdomain` 必须精确覆盖全部 HTTPS 端点（下载、上传，及可选的 `https-request` 控制入口），`wsrequestdomain` 覆盖 WS 主机；缺任一条即整节点不下发。
- 缺 `downloadUrl` 或 `uploadUrl` 任一端点的目录成员不得进入候选。

`adapterId` 登记为 `speedtest-cn-v2`（与 `ver=2`、`hello v3.5.5` 绑定），由 `settings.products.precision_speed.candidates.adapters` 控制，默认登记该协议族。白名单只决定「允许下发哪种协议族」，不等于「已有健康证据」：无健康/计量时仍 503。

客户端对接要点（供 T3/T1）：候选 JSON 使用 camelCase，四个端点为 `socketUrl`、`downloadUrl`、`uploadUrl`、`control`，预算键名不变。真实测量必须使用 `download_end.effective_bytes`（客户端实际读到的字节）与 `upload_end_receipt.server_received_bytes`（`upload size:<N>` 且等于发送字节）。

## 三、实现清单

### 迁移

- `m20261202_010000_precision_speed_publication_evidence`：新增
  - `precision_speed_endpoint_facts`（`app_id` + `member_key` + `catalog_revision` + `evidence jsonb`）
  - `precision_speed_node_health`（`app_id` + `member_key` + `evidence jsonb`）
  - `precision_speed_node_metering`（`app_id` + `member_key` + `evidence jsonb`）
  - 三表均以外键引用 `miniapp_applications`，回退删除三表。

### 生产读口与装配

- `src/miniapps/precision_speed/catalog/publication_snapshot.rs` 新增 `DatabaseEvidence`：在 `with_current` 打开的同一只读 RepeatableRead 事务内读取三类证据；目录成员在同事务重读，用于重算端点指纹并核对事实表指纹。
- `src/app.rs` 装配 `SnapshotReader`，只为已启用且绑定 `precision-speed` 的应用登记 `TrustedSource`；`server.host` 不是 HTTPS 公网入口时不登记来源，读取器返回 `Ok(None)`，路由 503。
- 证据读口按 `member_key` 逐行解码：**单行**读不出来时只淘汰该节点并记 `precision_speed_evidence_row_unreadable`（表名、节点键、失败分类），不升级为整表错误——一条历史残留不能让全部候选一起不可用。**表级**故障（查询失败、列缺失、目录载荷本身损坏）仍然整次读取失败 → 候选 `503`，不退回空栏或旧证据。
- 残留行由写入侧清理：桥接拿到当前目录成员后调用 `prune_stale_evidence`，删掉不属于当前成员的证据行；空成员集合不清理，避免把「目录被撤销」误当成「所有节点都该删」。

### 采集桥接

- `src/miniapps/precision_speed/catalog/bridge.rs`：把 `web_job::store::current` 的完整批次映射为 `publication_facts::Member`（含 `downloadUrl`/`uploadUrl`），推进发布事实，并按当前目录代写入端点技术事实（含四端点指纹、端口、载荷边界）。
- `src/tasks/precision_speed_catalog_bridge.rs`：新增 `precision_speed_catalog_bridge` 任务；`config/scheduler.yaml` 增加同名作业，排在采集之后错开一分钟，`run_on_start: false`。
- 桥接不写健康与计量，因此单靠桥接不会让候选 200。

#### 幂等重跑补齐端点事实（T12 修复）

**缺陷。** 原实现先调 `advance()`，只要返回非 `Applied` 就立即 `Bridged::Unchanged`，端点事实写入整段被跳过。于是「目录头已推进到某代、端点事实没写成功」一旦发生（端点表迁移晚于桥接、写口曾失败），该代端点事实就永久缺失：重跑只得到 `Replay`，候选即使有真实健康也读不到节点。真实开发库复现为 `precision_speed_fact_heads.catalog=4`、`precision_speed_endpoint_facts` 0 行。

**修复。** 端点事实与目录推进解耦：`advance()` 只决定是否推进目录；随后无论 `Applied` 还是 `Unchanged`，都从**同一条已提交目录行**读取代次、修订号与成员（`publication_facts::current_catalog_snapshot`），逐成员执行 `write_endpoint_fact`。`write_endpoint_fact` 用 `ON CONFLICT (app_id, member_key) DO UPDATE`，同一成员重写不冲突，重跑行数不变。

- `NotReady` 早退保留：没有完整采集批次时既不推进目录，也不写端点事实。
- `Applied` 语义不变：仍返回 `Applied { generation, members }`，代次与成员数取自刚提交的目录行。
- 目录被撤销（当前载荷为空）时返回 `Unchanged`，不写事实：没有当前代就没有可登记的成员。

**`expires_at_ms` 结论：刷新。** 端点事实的截止取本轮桥接时间 + `CATALOG_TTL_MS`，而不是采集时刻。理由：该截止与目录代的有效期共同约束投影（`publication_gate` 取各截止最小值），目录未过期时补写就应产出可用窗口；若沿用采集时刻，补写出的行会在目录仍有效时立刻过期，等于没补。若目录已过期，`current_catalog_snapshot` 之外的读侧本来就不读该修订号，续期不会延长任何对外可见的可用期。补写不更改目录代次、修订号或成员，因此不会让旧代证据被继承。

### 本地最小操作序列

```sh
# 1. 迁移（开发库 auto_migrate 为 true，启动即迁移；也可显式执行）
cargo loco --environment development db migrate

# 2. 采集完整批次写入采集账本
cargo loco --environment development task precision_speed_web_job

# 3. 桥接为发布事实与端点技术事实
cargo loco --environment development task precision_speed_catalog_bridge

# 4. 仅当健康与计量证据已由真实测量写入后，候选才会 200
curl --noproxy '*' -i "http://127.0.0.1:5150/api/v1/apps/<app>/precision-speed/speed-tests/candidates"
```

第 4 步在缺少健康/计量时仍返回 `503 service_unavailable`，这是设计行为，不是缺表或查询失败。完整 200 的链路证据见下面的隔离测试。

### 验收命令

```sh
# 专用隔离库，随机 schema，逐用例迁移后清理
TEST_DATABASE_URL='postgres://miniapp_hub_test_runner:<密码>@127.0.0.1:5432/miniapp_hub_test' \
  cargo test --locked --lib catalog::chain_tests
TEST_DATABASE_URL='...' cargo test --locked --test precision_speed_candidate_chain
```

## 四、测试覆盖

| 用例 | 覆盖 |
| --- | --- |
| `empty_database_keeps_candidates_unavailable` | 空库 503 路径 |
| `catalog_and_evidence_chain_reaches_a_200_candidate` | 目录 → 证据 → 候选 200 |
| `candidate_runtime_reaches_200_through_the_production_reader` | 真实 `CandidateRuntime` + `SnapshotReader` + `DatabaseEvidence` 从空库走完并 200 |
| `standard_route_answers_200_for_a_complete_catalog_and_evidence_chain` | 标准 HTTP 路由：空库 503，写入后 200，断言 `downloadUrl`/`uploadUrl`/`control`/`budget` |
| `expired_or_invalid_evidence_is_excluded` | 端点过期、健康过期、计量耗尽、指纹不匹配 |
| `one_way_completion_never_publishes` | 单向完成（缺上传回执）不发布 |
| `revoked_domains_and_unregistered_adapter_close_the_candidate` | 双栏撤销后 503 |
| `unregistered_adapter_is_never_projected_even_with_full_evidence` | 白名单外适配器不放行；生产投影仍拒绝 |
| `n03_request_port_form_and_socket_port_are_independent` | 下载/上传/控制入口的 request 栏精确匹配与显式端口 |
| `n03_socket_control_does_not_require_node_in_request_and_query_is_exactly_bound` | `Socket` 控制仍要求两个吞吐端点；缺上传端点即拒绝 |
| `acquisition_batch_bridges_to_publication_facts_but_not_health` | 采集完整批次 → 发布事实 → 端点事实；双栏/健康缺失时仍 503 |
| `rerun_backfills_endpoint_facts_for_the_current_generation` | 目录已推进、端点事实缺失时重跑补齐当前代事实；修订号绑定当前代、截止按重跑时间续期、重复重跑不增行（T12） |
| `not_ready_batch_never_writes_endpoint_facts` | 无完整采集批次时 `NotReady` 早退，不写任何端点事实（T12） |

## 五、未完成项与依赖

- **真实健康测量作业未实现。** 需要真实测量适配器（T3）与健康写入口；当前只有写口与读口，没有生产写方。解锁条件：T3 按 T5 协议实现延迟 + 下载 + 上传测量，并在 Hub 侧接入健康作业写入 `HealthRecord` 与 `MeteringRecord`。
- **微信 `getDomainInfo` 读取器已由 T9 接入**（`precision_speed_domain_sync`，默认关闭）。它按目标 AppID 读取 `requestdomain`/`wsrequestdomain` 并写入发布事实的 domains 流；真实 AppID 读数与调度启用仍待用户验收，见 [T9 双栏同步验收](t9-domain-sync-verification.md)。
- **真实节点公网联调未做。** 本工位未访问节点；公网候选仍应为 503，直到健康证据存在。
- **端点事实补写后的候选仍为 503。** T12 只修复「当前代端点事实缺失」；`precision_speed_node_health` 与 `precision_speed_node_metering` 仍由真实测量作业写入，缺失时投影按设计关闭。
- **生产开关语义：** `adapters` 默认登记 `speedtest-cn-v2`，但缺少健康与计量证据时生产仍闭锁。目录桥接作业默认 `run_on_start: false`，需部署方显式启用调度。

## 六、对下游

- **T3**：候选 JSON 字段为 `socketUrl`、`downloadUrl`、`uploadUrl`、`control`、`budget`；测量须用实际读到字节与 `upload size:<N>`；`round` 由客户端生成并同时写入 `DownloadEnd.round` 与 `UploadReceipt.ack_round`。
- **T4**：已按本页对账 `docs/wiki/precision-speed.md`、`docs/wiki/status.md`、`docs/miniapps/precision-speed/catalog.md`、`product-and-node-plan.md`、`dispatch-plan.md`、`integration-status.md` 和 `docs/api/README.md`：旧「健康作业」「准入」「固定 CSV」「吞吐走 WebSocket」表述改为现行采集桥接与 T5 协议口径；OpenAPI 已随本提交更新 `docs/api/openapi.json`。
