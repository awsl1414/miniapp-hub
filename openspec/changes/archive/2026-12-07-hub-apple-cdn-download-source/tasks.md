# Tasks

## 1. 下行来源与计划

- [x] 1.1 `src/miniapps/precision_speed/catalog/publication_gate.rs`：`DownloadChannel` 增加 `Apple`（令牌 `apple`），`DownloadPlan` 的取值集合变为 `tuna` / `node` / `apple`。
- [x] 1.2 `DownloadPlan::Mirror` 改为携带 `MirrorSource`（`Tuna` / `Apple`）：`apple` 与 `tuna` MUST 走同一分支，不新增第二套测量逻辑。
- [x] 1.3 `DownloadPlan::mirror(raw, source)` 作为两份镜像地址的唯一校验入口；`candidate_limit()` 中 `apple` 与 `tuna` 同为 `MAX_PUBLISHED_CANDIDATES`。
- [x] 1.4 回归：`apple` 计划投影出 `download.source == "apple"`、`download.url` 为 Apple 地址、候选出满上限；两个来源对同一组坏地址（裸 origin、根路径、query、非 https、fragment）全部拒绝。

## 2. 配置与启动预检

- [x] 2.1 `CandidateSettings` 增加 `apple_mirror_url`（`PS_APPLE_MIRROR_URL`）；`download_source` 接受 `tuna` / `apple` / `node`，仍无代码缺省值。
- [x] 2.2 `config/development.yaml`、`config/production.yaml` 增加 `PS_APPLE_MIRROR_URL` 与实测可用的默认 IPSW；`PS_DOWNLOAD_SOURCE` 说明扩展为三选一，默认仍为 `node`。
- [x] 2.3 `.env.example`、`config/configuration-reference.yaml` 同步新键、默认值与三选一说明。
- [x] 2.4 回归：`download_source: apple` 时必须给 `apple_mirror_url`，只给 `mirror_url` 拒启；`node` 模式下两份地址填了都校验。

## 3. 启动警告

- [x] 3.1 `warn_mirror_risk` 只对 `MirrorSource::Tuna` 触发，事件名保持 `precision_speed_mirror_download_source_enabled`，字段 `source` 标明来源。
- [x] 3.2 回归：`tuna` 产生带封禁风险文案的 warn；`apple` 不产生任何 warn（实测不按 `Referer` 封，没有需要先验证的运行期风险）。

## 4. 数据库

- [x] 4.1 新增迁移 `m20261204_010000_precision_speed_apple_download_source`，把 `precision_speed_private_rounds.download_source` 的 CHECK 从 `('tuna','node')` 放宽到 `('tuna','node','apple')`，沿用 PostgreSQL 自动生成的约束名。
- [x] 4.2 回退：先把 `apple` 读数退回 `NULL`，再收回窄集合；MUST NOT 改写成 `tuna`。
- [x] 4.3 回归：迁移前 `apple` 被 23514 拒绝、迁移后可写、未知取值仍拒绝；回退后 `apple` 再次被拒且原行变为 `NULL`。

## 5. 文档与规格

- [x] 5.1 `docs/wiki/precision-speed.md` 的「下行来源（镜像或节点）」改为「下行来源（镜像、节点或 Apple CDN）」，写入 Apple 实测表（时间、条件、数据）与配置步骤、预期结果、失败判断、停用与恢复；同步更新引用该锚点的链接。
- [x] 5.2 `docs/api/README.md` 的 `download.source` 取值说明加入 `apple`；`docs/wiki/status.md` 同步。
- [x] 5.3 `config/configuration-reference.yaml` 增加 `apple_mirror_url` 与三选一说明。
- [x] 5.4 `cargo api-docs` 重新生成 `docs/api/openapi.json`，`DownloadChannel` 枚举包含 `apple`。
- [x] 5.5 新增本 OpenSpec 变更并写规格增量；与 `hub-response-level-download-source`、`hub-download-source-default-node` 对同一条需求的表述保持一致。

## 6. 验证

- [x] 6.1 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`。
- [x] 6.2 `cargo test --workspace --locked`（隔离测试库，跳过 `postgres_public_migration_reversible_and_rejects_dirty_rows`）。
- [x] 6.3 启动验证（本机 development 实例，合成应用登记）：`PS_DOWNLOAD_SOURCE=apple` + `PS_APPLE_MIRROR_URL` 为实测地址时启动成功、日志无镜像 warn；同一实例候选按设计 `503`（没有健康/计量证据，生产链路未接入）。地址非法（`https://updates.cdn-apple.com`）时启动被拒并报「精准测速镜像地址无效」；`PS_DOWNLOAD_SOURCE=tuna` 时仍打出带 `source="tuna"` 的 warn。
- [x] 6.4 候选正文的 `download.source == "apple"` 由投影回归 `n03_apple_plan_publishes_apple_source_over_the_mirror_path` 与配置解析回归 `apple_source_resolves_to_the_mirror_plan_with_its_own_label` 断言；事实链路由 `hub-response-level-download-source` 的同一投影测试覆盖，路由层与来源无关。
- [x] 6.5 Bruno 合成候选套件 `python3 tests/bruno/run.py candidates` 13/13；`live-candidates` 的 `download.source` 断言已扩为 `tuna` / `apple` / `node`。
- [ ] 6.6 前端（另一个仓）：`src/platform/speed-test/candidate-dto-v1.ts` 的 `DOWNLOAD_SOURCE_KINDS` 加入 `apple`，与本次部署同步上线。
