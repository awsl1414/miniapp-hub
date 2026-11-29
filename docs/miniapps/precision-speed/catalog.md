# Precision Speed 节点目录持久化

目录只接受 `speedtest-cn/CN.csv`。`miniapps::precision_speed::catalog::Catalog` 是目录读写入口；任务和控制器不直接访问表。不随代码发布节点、授权或健康种子。现有应用登记 UUID 由调用方传入，应用键解析、能力开关和候选排序不在本模块。

## H2b：固定源导入、同步和回退

1. 开始这次同步时调用 `Catalog::head(db)`，得到 `CatalogHead { revision, version, last_synced_at }`。保留此 `Revision` 直至发布，不要在下载完成后重新取出版号再提交旧内容。
2. 在事务外取得并限制固定上游文件的大小，校验必需列，解析每行得到 `(String, CatalogNode)`。键是精确的源节点 ID，不转数字（保留前导零）；`CatalogNode` 包含 `country_code`、可空的 `province/city/operator` 以及 `EndpointUrls { ping_url, download_url, upload_url }`。保留不符合协议但可解析的行，供维护者查验；候选过滤不会下发这些行。无需经纬度。同步器负责确认文件确来自固定上游、引用可追溯、下载和解析符合边界；目录端口不访问上游。
3. 调用 `SyncSnapshot::new(source_ref: String, source_bytes: &[u8], synced_at, nodes)`。散列按原始文件字节计算 SHA-256，空内容、空目录、空/无效 ID 或重复 ID 返回错误，不进入发布。`synced_at` 是本次取得并成功校验数据的时间。时间参数统一为 `sea_orm::prelude::DateTimeWithTimeZone`。
4. `Catalog::publish(db, expected: Revision, input: SyncSnapshot) -> Result<CatalogHead, CatalogError>` 比较出版号后发布。同源同散列复用仍保留的内容版本；若传入同一散列但节点数据不同，返回 `DigestMismatch`。`SnapshotInfo` 保留首次入库的 `source_ref`、`content_sha256`、`synced_at`。成功同步推进 `last_synced_at`（不倒退），即使内容未变；失败或冲突不写成功时间。收到 `Conflict` 应放弃这次发布或从取 head 开始重新同步，不直接重试旧输入。
5. `Catalog::rollback(db, expected: Revision, version: SnapshotVersion) -> Result<CatalogHead, CatalogError>` 只切指针，不更新同步时间、不还原批准或健康。`SnapshotVersion` 实现 `Display` / `FromStr`；运营上应记录成功发布的内容版本。版本不在保留窗口时返回 `UnknownVersion`，可经固定源重新导入原构件，重新导入不授予准入。回退手动命令由后续任务接入。

## H2c：批准、停用和健康

- 在已核验资料后，调用 `Catalog::approve(db, app: AppId, node_id: &str, urls: &EndpointUrls, evidence: ApprovalEvidence, now) -> Result<(), CatalogError>`。证据引用分别对应大陆出口、运营者免费授权与使用范围、微信登记、真机签收；`max_probes_per_hour` 必须大于零，还须给出 `valid_until`。证据引用应指向实际记录，不传凭据。仅允许当前目录中完全相同且符合协议的端点。URL 必须是域名形式的同源 HTTPS，路径精确为 `/hello`、`/download`、`/upload`，无用户信息、查询或片段。此处只查本地结构和证据完整性，不证明域名备案、DNS 公网可达或许可真实性。没有真实证据不能批准。
- `Catalog::suspend(db, app, node_id, urls, Suspension::{Disabled, Revoked}) -> Result<bool, CatalogError>` 对应指纹的记录存在时返回 `true`，即使它已不在当前目录。停用和撤销立即生效。批准改变或重新批准时清空该指纹的健康状态；对同一现行批准重复提交相同证据不清空。
- `Catalog::probe_targets(db, app, now) -> Result<Vec<ProbeTarget>, CatalogError>` 对本应用给出当前批准且未到期的目标，包含尚未通过首次检查、已失效但可恢复的节点。使用 `node_id()`、`urls()`、`max_probes_per_hour()` 和 `last_observed_at()`；任务须落实实际网络安全、频率、并发、超时与载荷约束，必要时还要避免多副本重复发起探测。端口不生成或执行网络请求。
- `Catalog::record_probe(db, &target, observed_at, now, ProbeResult::{Success { latency_ms }, Failure}) -> Result<Observation, CatalogError>` 消费同一次读取取得的目标（只读借用，可用于同目录与同准入版本的后续观测）。`observed_at` 是实际完成时间，`now` 是写入时的时钟，不能提交未来结果。出版号、批准版本、批准状态或结果顺序不再有效时返回 `Observation::Stale`，不会改变健康；按 PostgreSQL 微秒精度判断重复结果。新批准必须有有效成功结果才可作为候选；连续三次失败或最近成功超过 30 分钟时退出，摘除后连续两次新鲜成功恢复。最近 12 次已接受结果用于计算成功率，最新成功耗时供排序；不保留逐次探测日志。

## H3：只读候选

`Catalog::read_candidates(db, app, now) -> Result<Option<CandidateSnapshot>, CatalogError>` 在同一只读一致性视图中读取当前完整 `CatalogSnapshot { info, nodes }` 和 `eligible: Vec<EligibleNode>`。`None` 表示尚无已发布快照；`Some` 且 `eligible` 为空表示无合格节点；两者都没有兜底地址。只从 `eligible` 构造响应，绝不能下发完整快照。`EligibleNode` 含源 ID、目录元数据、`last_success_at`、`latency_ms`、最近窗口的 `successful_probes / total_probes`；使用 `candidate_id()` 构造稳定的来源与 ID，使用 `snapshot.info.version.to_string()` 作为不透明版本。H3 用 H1 的归属规范化函数比较地域和运营商，再去重、排序和截取。对外候选只使用 OpenSpec 已定义字段，内部指纹、证据、运行指标和源引用不进入候选 JSON。

## 数据所有权和并发

- 内容快照由固定来源拥有，跨应用共享同一份目录，不共享准入或健康。内容表最小键为 `(source, id)`，`(source, content_sha256)` 唯一；节点以源 ID 作为小型 JSONB 对象的键。同快照 ID 唯一由构造器在序列化前检查，存储对象每个 ID 只能有一个值。故意不把源文件的每一行作为独立 CRUD 资源。只保留最新 10 个内容版本和当前版本（回退到更老的保留版本时仍保护当前指针）。
- 指针行以 `source` 唯一，复合外键防止指向其他来源的内容。发布、去重、切指针、清理在同一短事务内完成。源行加写锁后做 CAS，出版号单调递增，即使内容版本经过回退再次相同也会拒绝旧发布。读取用 `REPEATABLE READ READ ONLY`，不会读到一半的新旧目录，也不阻塞发布。已开始的读取可以看到变更前的一致状态，下一次读取看到新状态。
- 准入及健康共享同一个 `(app_id, source, node_id, fingerprint)` 键，`app_id` 外键引用 `miniapp_applications`。指纹对三条原始 URL 按探测、下载、上传顺序分别加八字节大端长度后做 SHA-256，任何拼写变化需要独立批准和健康。审批与结果写入通过源行共享锁防止在切版期间激活不相符端点，结果再锁对应准入行。有相同指纹的已存结果可随回退重新满足资格，前提是**当前**批准和健康仍有效；回退不能让已停用、撤销或过期记录复活。目录删除不删除这些批准记录，以便回退仍能核对当前状态；删除应用会级联删除对应记录。

## 隔离验证

显式提供 `TEST_DATABASE_URL`，指向独享的 `miniapp_hub_precision_catalog_test`，或工作区回归使用的 `miniapp_hub_test`。测试核对实际库名和声明一致，只在本次新建的 schema 迁移至目录准入版本，再清理该 schema；后续无关迁移不影响目录的回退验证。没有变量时直接失败。样本用 `.invalid` 保留域名和测试专用证据，只做持久化验证，不访问真实节点。

```sh
cargo fmt --all -- --check
cargo test --locked --lib miniapps::precision_speed::catalog
cargo test --locked --test precision_speed_catalog
cargo clippy --workspace --all-targets --locked -- -D warnings
openspec validate add-precision-speed-testing --type change --strict --no-interactive
git diff --check
```
