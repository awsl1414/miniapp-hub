# Precision Speed 节点目录持久化

目录只接受 `speedtest-cn/CN.csv`。`miniapps::precision_speed::catalog::Catalog` 是目录读写入口；任务和控制器不直接访问表。不随代码发布节点、授权或健康种子。现有应用登记 UUID 由调用方传入，应用键解析、能力开关和候选排序不在本模块。

## H2b：固定源导入、同步和回退

1. 开始这次同步时调用 `Catalog::head(db)`，得到 `CatalogHead { revision, version, last_synced_at }`。保留此 `Revision` 直至发布，不要在下载完成后重新取出版号再提交旧内容。
2. 在事务外取得并限制固定上游文件的大小，校验必需列，解析每行得到 `(String, CatalogNode)`。键是精确的源节点 ID，不转数字（保留前导零）；`CatalogNode` 包含 `country_code`、可空的 `province/city/operator` 以及 `EndpointUrls { ping_url, download_url, upload_url }`。保留不符合协议但可解析的行，供维护者查验；候选过滤不会下发这些行。无需经纬度。联网同步只请求固定上游；离线补导由维护者核对文件来源。目录持久化端口本身不访问上游。
3. 调用 `SyncSnapshot::new(source_ref: String, source_bytes: &[u8], synced_at, nodes)`。散列按原始文件字节计算 SHA-256，空内容、空目录、空/无效 ID 或重复 ID 返回错误，不进入发布。`synced_at` 是本次取得并成功校验数据的时间。时间参数统一为 `sea_orm::prelude::DateTimeWithTimeZone`。
4. `Catalog::publish(db, expected: Revision, input: SyncSnapshot) -> Result<CatalogHead, CatalogError>` 比较出版号后发布。同源同散列复用仍保留的内容版本；若传入同一散列但节点数据不同，返回 `DigestMismatch`。`SnapshotInfo` 保留首次入库的 `source_ref`、`content_sha256`、`synced_at`。成功同步推进 `last_synced_at`（不倒退），即使内容未变；失败或冲突不写成功时间。收到 `Conflict` 应放弃这次发布或从取 head 开始重新同步，不直接重试旧输入。
5. `Catalog::rollback(db, expected: Revision, version: SnapshotVersion) -> Result<CatalogHead, CatalogError>` 只切指针，不更新同步时间、不还原批准或健康。`SnapshotVersion` 实现 `Display` / `FromStr`；运营上应记录成功发布的内容版本。版本不在保留窗口时返回 `UnknownVersion`，可经固定源重新导入原构件，重新导入不授予准入。

### 任务和恢复

- `cargo loco --environment production task precision_speed_sync` 不接受参数。`settings.precision_speed_catalog.sync_enabled` 缺省和生产配置均为 `false`，此时任务跳过联网。启用后先从 `api.github.com/repos/spiritLHLS/speedtest.cn-CN-ID/git/ref/heads/main` 解析 `refs/heads/main` 对应的提交，再从 `raw.githubusercontent.com` 请求该完整提交下的 `CN.csv`。`main` 仅用于发现，不保存为来源引用；快照记录 `仓库@完整提交:CN.csv`。解析引用和下载 CSV（含重试）共用 8 秒预算，每次连接最多 2 秒，每个请求遇到 502、503、504 时最多重试一次。拒绝重定向，不重试限额响应。引用响应上限 8 KiB，CSV 上限 256 KiB、1,024 条记录、32 列、单字段 4 KiB。不请求目录中的测速地址。任务模式使用统一的严格设置解析，不启动平台运行态，也不要求 Redis 凭据。H2b 不注册调度、不批准节点、不检查测速协议；调度与真实健康由 H2c 接入，许可、协议、域名及真机验收仍是测速 V1 的发布门。
- 离线补导前，由受信维护者从该固定仓库的完整提交取得 `CN.csv`，核对仓库、路径和提交，记录来源与文件 SHA-256。用 `cargo loco --environment production task precision_speed_import file:"$CSV_PATH" source_ref:"$GIT_COMMIT_SHA"` 补导。仅接受非全零的 40 位小写提交 SHA；补导不联网校验文件来历，不能用其他 CSV、删改行、运营商子表或分支名代替。仅接受常规文件，使用相同的体积和格式限制，读取预算 5 秒。导入不会授予任何节点准入。
- 用 `cargo loco --environment production task precision_speed_rollback version:"$SNAPSHOT_VERSION"` 切回任务成功输出中的历史内容版本。需要阻止日后同步再次发布新内容时，先关闭同步开关并确认已启动的同步任务结束，再回退。遇到出版号冲突，检查当前版本，再决定是否重新执行，而不是直接重试旧提交。

## H2c：批准、停用和健康

`precision_speed_health` 无参数，`settings.precision_speed_catalog.health_enabled` 缺省和生产均为 `false`。任务只使用统一设置中已启用且声明候选能力的应用，不读取微信或 Redis 凭据。单独的 Loco scheduler 按 UTC 每 10 分钟触发，不补跑，不随服务副本启动。部署须指定单一主机上的专用实例和 `health_slot` 绝对路径：锁文件预先创建且不可在运行中替换；未配置、不能锁或已被占用时不得启动探测。确认旧进程完全退出后才切换主机。

每轮按规范 HTTPS `/hello` 去重。短事务依据当前快照和批准中最严的入口小时额度保留一次预算，跨应用、重启共享，失败或中止均不退还已保留额度。每个 UTC 十分钟槽至多保留一次，滚动 3603 秒内至多保留六次或当前同入口的更低批准次数；额外三秒用于覆盖请求预算及时间容差。作业不会补齐跳过的保留。仅接受本次 DNS 返回的公网地址，选一个地址固定连接并保留域名证书校验。请求不跳转、不用代理、不自动重试；两秒内完成且只接受 `200` 和 `hello\n`。结果仍由 `record_probe` 裁决。只探测 `health_endpoints` 中具有独立免费额度的入口；共享额度不能按域名拆分。运行、停止和恢复见[节点健康检查使用指南](../../wiki/precision-speed.md#节点健康检查)。真实启用前单独验收运营者额度、境内 DNS/出口、时钟、单实例槽位、子进程退出和真机 V1。

- 在已核验资料后，调用 `Catalog::approve(db, app: AppId, node_id: &str, urls: &EndpointUrls, evidence: ApprovalEvidence, now) -> Result<(), CatalogError>`。证据引用分别对应大陆出口、运营者免费授权与使用范围、微信登记、真机签收；`max_probes_per_hour` 必须大于零，还须给出 `valid_until`。证据引用应指向实际记录，不传凭据。仅允许当前目录中完全相同且符合协议的端点。URL 必须是域名形式的同源 HTTPS，路径精确为 `/hello`、`/download`、`/upload`，无用户信息、查询或片段。此处只查本地结构和证据完整性，不证明域名备案、DNS 公网可达或许可真实性。没有真实证据不能批准。
- `Catalog::suspend(db, app, node_id, urls, Suspension::{Disabled, Revoked}) -> Result<bool, CatalogError>` 对应指纹的记录存在时返回 `true`，即使它已不在当前目录。停用和撤销立即生效。批准改变或重新批准时清空该指纹的健康状态；对同一现行批准重复提交相同证据不清空。
- `Catalog::probe_targets(db, app, now) -> Result<Vec<ProbeTarget>, CatalogError>` 对本应用给出当前批准且未到期的目标，包含尚未通过首次检查、已失效但可恢复的节点。使用 `node_id()`、`urls()`、`max_probes_per_hour()` 和 `last_observed_at()`；任务须落实实际网络安全、频率、并发、超时与载荷约束，必要时还要避免多副本重复发起探测。端口不生成或执行网络请求。
- `Catalog::record_probe(db, &target, observed_at, now, ProbeResult::{Success { latency_ms }, Failure}) -> Result<Observation, CatalogError>` 消费同一次读取取得的目标（只读借用，可用于同目录与同准入版本的后续观测）。`observed_at` 是实际完成时间，`now` 是写入时的时钟，不能提交未来结果。出版号、批准版本、批准状态或结果顺序不再有效时返回 `Observation::Stale`，不会改变健康；按 PostgreSQL 微秒精度判断重复结果。新批准必须有有效成功结果才可作为候选；连续三次失败或最近成功超过 30 分钟时退出，摘除后连续两次新鲜成功恢复。最近 12 次已接受结果用于计算成功率，最新成功耗时供排序；不保留逐次探测日志。

## H3：只读候选

`Catalog::read_candidates(db, app, now, hint: Option<&RegionHint>) -> Result<Option<CandidateSnapshot>, CatalogError>` 在同一只读一致性视图中读取当前目录及对应应用的准入和健康；调用方须先解析已启用的应用和候选能力。端口只返回最终入选的 1–3 条公开候选和不透明版本。尚无已发布快照或没有合格节点均返回 `None`，没有兜底地址；传入归属提示与否只影响排序，不影响准入。完整目录与健康排序字段留在内部，内部指纹、证据和源引用不进入候选 JSON。

## 数据所有权和并发

- 内容快照由固定来源拥有，跨应用共享同一份目录，不共享准入或健康。内容表最小键为 `(source, id)`，`(source, content_sha256)` 唯一；节点以源 ID 作为小型 JSONB 对象的键。同快照 ID 唯一由构造器在序列化前检查，存储对象每个 ID 只能有一个值。故意不把源文件的每一行作为独立 CRUD 资源。只保留最新 10 个内容版本和当前版本（回退到更老的保留版本时仍保护当前指针）。
- 指针行以 `source` 唯一，复合外键防止指向其他来源的内容。发布、去重、切指针、清理在同一短事务内完成。源行加写锁后做 CAS，出版号单调递增，即使内容版本经过回退再次相同也会拒绝旧发布。读取用 `REPEATABLE READ READ ONLY`，不会读到一半的新旧目录，也不阻塞发布。已开始的读取可以看到变更前的一致状态，下一次读取看到新状态。
- 准入及健康共享同一个 `(app_id, source, node_id, fingerprint)` 键，`app_id` 外键引用 `miniapp_applications`。指纹对三条原始 URL 按探测、下载、上传顺序分别加八字节大端长度后做 SHA-256，任何拼写变化需要独立批准和健康。审批与结果写入通过源行共享锁防止在切版期间激活不相符端点，结果再锁对应准入行。有相同指纹的已存结果可随回退重新满足资格，前提是**当前**批准和健康仍有效；回退不能让已停用、撤销或过期记录复活。目录删除不删除这些批准记录，以便回退仍能核对当前状态；删除应用会级联删除对应记录。

## 隔离验证

按 [R0 验证环境](../../../tests/README.md) 准备独立回环 PostgreSQL 实例和角色，显式注入 `TEST_DATABASE_URL`。测试护栏验证专库和角色，创建并清理随机 schema；H2a 迁移往返仍截至目录准入版本。验证使用 `.invalid` 节点、合成准入证据及回环 HTTP 替身，不访问真实供应商。候选端口只返回实际对外的安全投影。

`precision_speed_catalog_sync` 集成测试在护栏创建的 schema 中运行真实 Loco CLI：`task` 列出三个任务，`task precision_speed_sync` 默认跳过联网，`task precision_speed_import file:… source_ref:…` 补导两份合成文件，`task precision_speed_rollback version:…` 使用首次输出的版本回退。夹具生成临时配置并关闭自动迁移；直接对仓库 `config/test.yaml` 执行 Loco 任务不会进入 R0 护栏。

```sh
cargo fmt --all -- --check
cargo test --locked --lib miniapps::precision_speed::catalog
cargo test --locked --test precision_speed_catalog --test precision_speed_catalog_sync
cargo api-docs --check
cargo clippy --workspace --all-targets --locked -- -D warnings
openspec validate add-precision-speed-testing --type change --strict --no-interactive
git diff --check
```
