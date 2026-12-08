# Precision Speed 节点目录持久化

> **本页描述的是已退役的固定 CSV 目录实现。** `cd1afba` 已用网页接口采集作业（`catalog/web_job/`）替代旧目录同步，来源键改为 `speedtest.cn/nodes-api`，四张旧表（`precision_speed_catalogs`、`_admissions`、`_snapshots`、`_probe_budgets`）由 `m20261201_121600_retire_precision_speed_catalog_legacy` 撤除。现行采集、桥接与排障见[新版选站与采集桥接](../../wiki/precision-speed.md#新版选站与采集桥接)与 `src/miniapps/precision_speed/catalog/web_job/`。本页其余内容保留为历史设计与微信域名配置参考。

## 微信域名配置参考

这两份文本取自上游 [固定 `CN.csv` 快照](https://github.com/spiritLHLS/speedtest.cn-CN-ID/blob/533ed7cfd38101d5865b50fac8ff5b4c9a23c6dc/CN.csv)，不是 Hub 当前下发清单，也不再是采集来源。

- [全部去重域名](speedtest-node-domains.txt)：54 个 DNS 主机，每行一个；不保留协议、端口或路径。包含 HTTP 域名，不含 IP 字面量。
- [微信输入格式](speedtest-request-origins.txt)：35 个符合端点格式的 HTTPS 地址，保留非默认端口，以英文分号分隔。未核节点授权、健康或微信登记；只把测试 Hub 实际会下发的获准节点与 Hub 外部地址填入 `request`。见[小程序配置](../../wiki/precision-speed.md#小程序发布配置)。

## 现行采集与桥接

现行实现已不再读取 `CN.csv`，也没有 `precision_speed_sync`、`precision_speed_import`、`precision_speed_rollback` 或 `precision_speed_catalog_batch` 任务。`config/scheduler.yaml` 登记五个作业，只在独立调度进程运行，HTTP 副本不启动调度。四个单环节作业由代码里的顺序约束组织，启动预热集中在一个带 `run_on_start` 的作业上：

| 作业 | 排程 | 作用 |
| --- | --- | --- |
| `precision_speed_evidence_chain` | `run_on_start: true`（cron 为年度占位） | 启动时按采集 → 桥接 → 双栏 → 健康的顺序调用四段实现，任一环节失败即停。 |
| `precision_speed_web_job` | `:00/:30` | 从 `nodes-api.speedtest.cn` 取并集，完整批次才推进当前目录。 |
| `precision_speed_catalog_bridge` | `:00:30/:30:30` | 把完整批次推进为发布事实与端点技术事实，不写健康或计量。 |
| `precision_speed_domain_sync` | `:01/:31` | 读取微信 `getDomainInfo` 双栏，推进候选的 domains 发布事实（双栏唯一写入口）。 |
| `precision_speed_health_measure` | `:02/:32` | 对当前目录节点做真实延迟与双向吞吐测量，写健康与计量证据。必须排在最后：健康证据绑定当前代目录与双栏版本，任一先推进都会把它作废。 |

采集参数集为 `domainType=2&https=1` 与 `domainType=2&https=1&limitNodePage=1`，两集并集去重；`https` 与 `domainType` 联合生效，缺 `domainType=2` 时接口只返回明文池，所以明文参数集不能与 HTTPS 池并集，否则同一节点 ID 的端点不一致会让整批判为冲突身份。作业参数为 `settings.products.precision_speed.catalog.timeout_ms`（1000–15000）和 `concurrency`（1–8）；健康测量参数为同产品块下的 `health.timeout_ms`（1000–15000）、`health.max_nodes`（1–16，默认 16）和 `health.ttl_ms`（60000–7200000，默认 3600000）；下发给客户端的测速预算为同产品块下的 `budget`（见[配置参考](../../../config/configuration-reference.yaml)）。旧的 `precision_speed_health` 名称已退役，不再注册也不再出现在调度列表。

### 健康结论的三档与并发

健康证据不再只有「通过 / 没有」两态，而是三档，因为「Hub 从单一出口测不到」不等于「用户也用不了」：

| 档 | 判据 | 处理 |
| --- | --- | --- |
| `healthy` | 延迟、下行、上行三段全部通过 | 写双向完成证据，正常入选候选 |
| `degraded` | TLS 能通，但 WS 升级／回显、下行或上行没通过 | **保留证据、降权下发** |
| `dead` | DNS／TCP／TLS 不通、写前自检不通过，或连续 `MAX_FAILED_ROUNDS`（3）轮仍只到降档 | 删该节点同代的健康与计量，只留一条 `dead` 标记，永不进候选 |

`dead` 标记不是可发布证据：读侧硬过滤，候选投影也不会放行。它存在的唯一理由是保住连续失败轮数——如果删证据同时把计数清零，同一个只到降档的节点下一轮又会回到候选。节点仍留在轮换里，一次真正成功的测量会写回 `healthy` 并把计数归零，所以退场不是永久的。

整轮按 `PROBE_CONCURRENCY`（4 路）并行：每个节点独立测量、独立写自己那两行，互不依赖；单节点最长可耗三个超时，`max_nodes` 提到 16 后串行一轮会超过 30 分钟的排程周期。并发不改变失败关闭语义：任一节点失败只影响它自己的证据。

`ttl_ms` 的约束是 `ttl_ms > 覆盖轮数 × 作业周期 + 续期余量`：覆盖轮数 = ⌈可测节点数 / `max_nodes`⌉，作业周期由 `HEALTH_PERIOD_MS`（30 分钟）给出，续期余量 `RENEWAL_MARGIN_MS` 取 10 分钟（要盖住一轮四段的最坏耗时加调度抖动，并让一次漏跑仍落在有效期内）。不满足时健康作业**拒绝运行**并在日志里给出要求的下限，不再静默沿用。当前目录的 HTTPS 池只有十几个成员，`max_nodes: 16` 让覆盖轮数为 1，下限因此是 30 + 10 = 40 分钟，默认取 60 分钟：上一轮证据在下一轮写新证据时仍然有效。旧默认 30 分钟等于周期时，任意时刻只有约 6 条节点有新鲜证据、每 30 分钟整体换一批——这正是 node 模式只发 1 条候选时随机撞上坏节点的原因。

`max_nodes` 必须盖住整份目录：名额不够时本轮**拒跑**，日志点名 `members`、`max_nodes` 与被排除的节点，不再把多出的节点静默计入 `skipped`。

### 候选排序：地域与运营商

候选命中上限前按分数排序，分数只用来决定「先给客户端哪些节点探测」，最终选站仍由客户端按实测延迟定稿（官方引擎也是服务端按距离下发、客户端实测选优，两者同构）。权重：同运营商优先于跨网（其余加分合计可达 1250，超过运营商项，所以同网与否是独立的第一比较键），其后同市 +500、同省 +300、到用户省份省会的距离 +max(0, 200 − km/10)、证据新鲜度 +50 × (1 − age/window)、健康档位 healthy +200 / degraded +0。

距离用 `web_job` 采集到的节点 `lat`/`lon` 自己算（haversine），不用接口同一行的 `distance`——那是服务端相对 **它看到的请求来源** 算出来的，对具体用户没有意义。用户侧只有 XDB 给出的省市与运营商，因此距离以省会坐标为近似；同市／同省加分承担更细的地理信号。坐标任一缺失或越界就整对丢弃（半对坐标算出的距离比没有距离更糟），缺坐标只是少一项加分，不影响准入。排序稳定：同分按候选 ID 字典序，同一 RegionHint 下响应顺序可复现。

### 健康测量的名额轮换

健康作业每轮只有 `max_nodes` 个名额（默认 16，可覆盖当前全部 HTTPS 池成员）。如果总是取目录里 ID 最小的节点，少数长期停摆的节点会一直占满名额，可用的节点永远轮不到；旧实现正是这样，15 个节点里反复测量同样的 3 个失败节点。

现行策略是「最久未尝试优先」：作业把每次测量或失败的节点与时间写入 `precision_speed_health_attempts`（键为 `app_id`、`member_key`，只存最近一次尝试），下一轮按最近尝试时间升序取名额，从未尝试的节点排在最前。失败的节点刚被尝试过，下一轮自动让位；但记录不删除，轮完全部可测节点后它仍会重新获得名额，所以一次失败不会让节点被永久排除。

尝试时间取本轮开始测量的时刻，绝不取测量结束时刻：失败可能恰好发生在健康截止之后，只要开始时间早于截止，下一轮就不会因为「最近尝试在未来」而把该节点错误地排到队尾。成功与失败都记账，因为成功的节点同样占用名额；若不轮换，少数好节点会反复被测，其余节点永远没有健康证据。

端点事实里的测速预算（`budget`，默认每方向 10 秒或流量上限，先到先停）只作为探测的上界：健康作业每方向只传 64 KiB 验证载荷，不按 10 GB 预算探测。读侧不再按产品上限收窄额度——越界值在启动预检就拒启。`precision_speed_health_attempts` 只是调度辅助状态，不进入候选投影，清空它只会让选择退回按节点 ID 的初始顺序。

生产候选需要微信双栏读取与真实健康／计量写入产生有效证据，默认关闭的作业未启用或未产出证据时保持 `503`；能拿到 `200` 的只有隔离 Rust 用例。操作与排障见[新版选站与采集桥接](../../wiki/precision-speed.md#新版选站与采集桥接)，链路证据见[T2 验收](t2-candidate-chain-verification.md)。

## H2b：固定源导入、同步和回退（已退役）

1. 开始这次同步时调用 `Catalog::head(db)`，得到 `CatalogHead { revision, version, last_synced_at }`。保留此 `Revision` 直至发布，不要在下载完成后重新取出版号再提交旧内容。
2. 在事务外取得并限制固定上游文件的大小，校验必需列，解析每行得到 `(String, CatalogNode)`。键是精确的源节点 ID，不转数字（保留前导零）；`CatalogNode` 包含 `country_code`、可空的 `province/city/operator` 以及 `EndpointUrls { ping_url, download_url, upload_url }`。保留不符合协议但可解析的行，供维护者查验；候选过滤不会下发这些行。无需经纬度。联网同步只请求固定上游；离线补导由维护者核对文件来源。目录持久化端口本身不访问上游。
3. 调用 `SyncSnapshot::new(source_ref: String, source_bytes: &[u8], synced_at, nodes)`。散列按原始文件字节计算 SHA-256，空内容、空目录、空/无效 ID 或重复 ID 返回错误，不进入发布。`synced_at` 是本次取得并成功校验数据的时间。时间参数统一为 `sea_orm::prelude::DateTimeWithTimeZone`。
4. `Catalog::publish(db, expected: Revision, input: SyncSnapshot) -> Result<CatalogHead, CatalogError>` 比较出版号后发布。同源同散列复用仍保留的内容版本；若传入同一散列但节点数据不同，返回 `DigestMismatch`。持久化快照保留首次入库的 `source_ref`、`content_sha256`、`synced_at`。成功同步推进 `last_synced_at`（不倒退），即使内容未变；失败或冲突不写成功时间。收到 `Conflict` 应放弃这次发布或从取 head 开始重新同步，不直接重试旧输入。
5. `Catalog::rollback(db, expected: Revision, version: SnapshotVersion) -> Result<CatalogHead, CatalogError>` 只切指针，不更新同步时间、不还原批准或健康。`SnapshotVersion` 实现 `Display` / `FromStr`；运营上应记录成功发布的内容版本。版本不在保留窗口时返回 `UnknownVersion`，可经固定源重新导入原构件，重新导入不授予准入。

### 任务和恢复（已退役）

- `cargo loco --environment production task precision_speed_sync` 不接受参数。`settings.precision_speed_catalog.sync_enabled` 缺省和生产配置均为 `false`，此时任务跳过联网。启用后先从 `api.github.com/repos/spiritLHLS/speedtest.cn-CN-ID/git/ref/heads/main` 解析 `refs/heads/main` 对应的提交，再从 `raw.githubusercontent.com` 请求该完整提交下的 `CN.csv`。`main` 仅用于发现，不保存为来源引用；快照记录 `仓库@完整提交:CN.csv`。解析引用和下载 CSV（含重试）共用 8 秒预算，每次连接最多 2 秒，每个请求遇到 502、503、504 时最多重试一次。拒绝重定向，不重试限额响应。引用响应上限 8 KiB，CSV 上限 256 KiB、1,024 条记录、32 列、单字段 4 KiB。不请求目录中的测速地址。任务模式使用统一的严格设置解析，不启动平台运行态，也不要求 Redis 凭据。目录同步不自动调度、不批准节点、不探测测速协议；独立的健康检查是下一节的 `precision_speed_health`，许可、协议、域名及真机验收仍是测速 V1 的发布门。
- 离线补导前，由受信维护者从该固定仓库的完整提交取得 `CN.csv`，核对仓库、路径和提交，记录来源与文件 SHA-256。用 `cargo loco --environment production task precision_speed_import file:"$CSV_PATH" source_ref:"$GIT_COMMIT_SHA"` 补导。仅接受非全零的 40 位小写提交 SHA；补导不联网校验文件来历，不能用其他 CSV、删改行、运营商子表或分支名代替。仅接受常规文件，使用相同的体积和格式限制，读取预算 5 秒。导入不会授予任何节点准入。
- 用 `cargo loco --environment production task precision_speed_rollback version:"$SNAPSHOT_VERSION"` 切回任务成功输出中的历史内容版本。需要阻止日后同步再次发布新内容时，先关闭同步开关并确认已启动的同步任务结束，再回退。遇到出版号冲突，检查当前版本，再决定是否重新执行，而不是直接重试旧提交。

## H2c：批准、停用和健康（已退役）

> 固定 CSV 目录、准入与健康任务已由 `m20261201_121600_retire_precision_speed_catalog_legacy` 撤除，`precision_speed_health` 不再注册。以下为历史设计说明。

`precision_speed_health` 无参数，`settings.precision_speed_catalog.health_enabled` 缺省和生产均为 `false`。任务只使用统一设置中已启用且声明候选能力的应用，不读取微信或 Redis 凭据。单独的 Loco scheduler 按 UTC 每 10 分钟触发，不补跑，不随服务副本启动。部署须指定单一主机上的专用实例和 `health_slot` 绝对路径：锁文件预先创建且不可在运行中替换；未配置、不能锁或已被占用时不得启动探测。确认旧进程完全退出后才切换主机。

每轮按规范 HTTPS `/hello` 去重。短事务依据当前快照和批准中最严的入口小时额度保留一次预算，跨应用、重启共享，失败或中止均不退还已保留额度。每个 UTC 十分钟槽至多保留一次，滚动 3603 秒内至多保留六次或当前同入口的更低批准次数；额外三秒用于覆盖请求预算及时间容差。作业不会补齐跳过的保留。仅接受本次 DNS 返回的公网地址，选一个地址固定连接并保留域名证书校验。请求不跳转、不用代理、不自动重试；两秒内完成且只接受 `200` 和 `hello\n`。结果仍由 `record_probe` 裁决。只探测 `health_endpoints` 中具有独立免费额度的入口；共享额度不能按域名拆分。运行、停止和恢复见[历史健康任务说明](../../wiki/precision-speed.md#节点健康检查)（该任务已退役）。真实启用前单独验收运营者额度、境内 DNS/出口、时钟、单实例槽位、子进程退出和真机 V1。

- 在已核验资料后，调用 `Catalog::approve(db, app: AppId, node_id: &str, urls: &EndpointUrls, evidence: ApprovalEvidence, now) -> Result<(), CatalogError>`。证据引用分别对应大陆出口、运营者免费授权与使用范围、微信登记、真机签收；`max_probes_per_hour` 必须大于零，还须给出 `valid_until`。证据引用应指向实际记录，不传凭据。仅允许当前目录中完全相同且符合协议的端点。URL 必须是域名形式的同源 HTTPS，路径精确为 `/hello`、`/download`、`/upload`，无用户信息、查询或片段。此处只查本地结构和证据完整性，不证明域名备案、DNS 公网可达或许可真实性。没有真实证据不能批准。
- `Catalog::suspend(db, app, node_id, urls, Suspension::{Disabled, Revoked}) -> Result<bool, CatalogError>` 对应指纹的记录存在时返回 `true`，即使它已不在当前目录。停用和撤销立即生效。批准改变或重新批准时清空该指纹的健康状态；对同一现行批准重复提交相同证据不清空。批准、停用和撤销都是内部端口，没有标准 CLI 或客户端 API。
- `Catalog::probe_targets(db, app, now) -> Result<Vec<ProbeTarget>, CatalogError>` 对本应用给出当前批准且未到期的目标，包含尚未通过首次检查、已失效但可恢复的节点。使用 `node_id()`、`urls()`、`max_probes_per_hour()` 和 `last_observed_at()`；任务须落实实际网络安全、频率、并发、超时与载荷约束，必要时还要避免多副本重复发起探测。端口不生成或执行网络请求。
- `Catalog::record_probe(db, &target, observed_at, now, ProbeResult::{Success { latency_ms }, Failure}) -> Result<Observation, CatalogError>` 消费同一次读取取得的目标（只读借用，可用于同目录与同准入版本的后续观测）。`observed_at` 是实际完成时间，`now` 是写入时的时钟，不能提交未来结果。出版号、批准版本、批准状态或结果顺序不再有效时返回 `Observation::Stale`，不会改变健康；按 PostgreSQL 微秒精度判断重复结果。新批准必须有有效成功结果才可作为候选；连续三次失败或最近成功超过 30 分钟时退出，摘除后连续两次新鲜成功恢复。最近 12 次已接受结果用于计算成功率，最新成功耗时供排序；不保留逐次探测日志。

## H3：只读候选（已退役接口）

> 上文 `read_candidates` 与 `CandidateSnapshot` 已由 `SnapshotReader` + `publication_snapshot::current` 取代：现行读侧在同一只读事务读取目录、双栏、端点事实、健康与计量，再按目录成员顺序投影合格候选（上限 6 条），见[新版选站与采集桥接](../../wiki/precision-speed.md#新版选站与采集桥接)。以下保留为历史设计说明。

`Catalog::read_candidates(db, app, now, hint: Option<&RegionHint>) -> Result<Option<CandidateSnapshot>, CatalogError>` 在同一只读一致性视图中读取当前目录及对应应用的准入和健康；调用方须先解析已启用的应用和候选能力。端口只返回最终入选的 1–3 条公开候选和不透明版本。尚无已发布快照或没有合格节点均返回 `None`，没有兜底地址；传入归属提示与否只影响排序，不影响准入。完整目录与健康排序字段留在内部，内部指纹、证据和源引用不进入候选 JSON。

## 数据所有权和并发

- 内容快照由固定来源拥有，跨应用共享同一份目录，不共享准入或健康。内容表最小键为 `(source, id)`，`(source, content_sha256)` 唯一；节点以源 ID 作为小型 JSONB 对象的键。同快照 ID 唯一由构造器在序列化前检查，存储对象每个 ID 只能有一个值。故意不把源文件的每一行作为独立 CRUD 资源。只保留最新 10 个内容版本和当前版本（回退到更老的保留版本时仍保护当前指针）。
- 指针行以 `source` 唯一，复合外键防止指向其他来源的内容。发布、去重、切指针、清理在同一短事务内完成。源行加写锁后做 CAS，出版号单调递增，即使内容版本经过回退再次相同也会拒绝旧发布。读取用 `REPEATABLE READ READ ONLY`，不会读到一半的新旧目录，也不阻塞发布。已开始的读取可以看到变更前的一致状态，下一次读取看到新状态。
- 准入及健康共享同一个 `(app_id, source, node_id, fingerprint)` 键，`app_id` 外键引用 `miniapp_applications`。指纹对三条原始 URL 按探测、下载、上传顺序分别加八字节大端长度后做 SHA-256，任何拼写变化需要独立批准和健康。审批与结果写入通过源行共享锁防止在切版期间激活不相符端点，结果再锁对应准入行。有相同指纹的已存结果可随回退重新满足资格，前提是**当前**批准和健康仍有效；回退不能让已停用、撤销或过期记录复活。目录删除不删除这些批准记录，以便回退仍能核对当前状态；删除应用会级联删除对应记录。

## 目录发现与审计候选

此段记录未合入、未启用的实现候选。首次确认联网发布建立静默基线；后续按 ASCII 全主机及有效端口累计已见。补导、回退不更新联网成功证据、不触发告警。相同有效端口的隐式与显式 `:443` 不重报，但投影保留端口写法。探测、下载和上传实际均用客户端 `wx.request`，逐 URL 按 `request` 类别核对；Hub 候选域名另计。不能用告警键代替目标 AppID 下全主机、显式端口形态和准入证据。

专用路由可用且本轮发布确认后，按来源及 UTC 日原子认领。内部只读 `Catalog::discovery_batch` 按批次 ID 返回完整键，按 `first_revision` 以 `Catalog::online_evidence` 核对稳定节点 ID、用途、源引用、散列及端口形态；比较相邻联网证据使用 `previous_revision`，不使用当前 head 推断差异。

`Catalog::discovery_delivery_audit` 读取持久逐路分类：历史无渠道证据、认领时的 `Unknown/Skipped`、结果事务记录后的真实分类须区分；`Accepted` 不证明送达。受管任务 `precision_speed_catalog_batch batch_id:<正 i64>` 合并两次读取到同一个 PostgreSQL `REPEATABLE READ READ ONLY` 快照。不开放 HTTP，不查源版本和原始 URL，不做认领或发送。日志只提供定位，不能代替审计。结果提交失败不改目录、不重置资格、不重发。

为该命令使用独立 `LOCO_CONFIG_FOLDER`，以已迁移数据库为前置；作业配置关闭自动迁移、重建和清表，不设置 `database.run_on_start`，使用 `BackgroundAsync`，不配置外部缓存、通知、Redis 或遥测端点。Loco 在进入任务前就连接数据库，也会执行已配置的连接初始化 SQL；任务体的只读事务不约束这段启动流程。CLI 对返回错误只输出固定分类，不打印连接串或依赖错误链。只读角色仅需数据库 `CONNECT`、实际目录 schema 的 `USAGE`，以及下列列的 `SELECT`；无需迁移表、序列、联网证据或写权限。将搜索路径限定为实际目录 schema；不要把共享写凭据提供给可调用此命令的人。列授权不能限制查询次数或只允许某个批次，受管宿主应限制命令执行、凭据读取和结果访问。

| 表 | 最小可读列 |
| --- | --- |
| `precision_speed_catalog_discovery_batches` | `source, id, claim_revision, claimed_at, utc_day` |
| `precision_speed_catalog_discovery_seen` | `source, batch_id, host, effective_port, first_revision` |
| `precision_speed_catalog_delivery_audit` | `source, batch_id, channel, status, recorded_at` |

详见[按批次核对](../../wiki/precision-speed.md#按批次核对发现清单)与[合流验收](d5-integration-verification.md#值守只读入口追加验收)。

## 隔离验证

按 [R0 验证环境](../../../tests/README.md) 准备独立回环 PostgreSQL 实例和角色，显式注入 `TEST_DATABASE_URL`。测试护栏验证专库和角色，创建并清理随机 schema。验证使用 `.invalid` 节点与合成证据，不访问真实供应商；候选端口只返回实际对外的安全投影。链路见 `tests/precision_speed_candidate_chain.rs`，领域内证据见 `tests/precision_speed_publication_facts.rs`、`tests/precision_speed_publication_snapshot.rs` 与 `tests/precision_speed_domain_missing.rs`。

旧的 `precision_speed_catalog_sync` 集成测试与三个固定源任务已退役。现行相关命令：

```sh
cargo fmt --all -- --check
cargo test --locked --lib miniapps::precision_speed::catalog
cargo test --locked --test precision_speed_candidate_chain --test precision_speed_publication_facts --test precision_speed_publication_snapshot --test precision_speed_domain_missing
cargo api-docs --check
cargo clippy --workspace --all-targets --locked -- -D warnings
openspec validate add-precision-speed-testing --type change --strict --no-interactive
git diff --check
```
