# Tasks

## 1. 下行方式与计划

- [x] 1.1 `src/miniapps/precision_speed/catalog/publication_gate.rs`：`DownloadChannel` 改为 `Direct` / `Node`（令牌 `direct` / `node`），删除 `Tuna`、`Apple` 与 `MirrorSource`。
- [x] 1.2 `DownloadPlan::Mirror { url, source }` 改为 `DownloadPlan::Direct { url }`，`mirror(raw, source)` 改为 `direct(raw)`，校验规则不变（https、必须有路径、不带 query 与 fragment）。
- [x] 1.3 `candidate_limit()` 与投影按 `Direct` / `Node` 两个分支取值；`download.source` 与成绩令牌同源。
- [x] 1.4 回归：`direct` 计划投影出 `download.source == "direct"` 且 `download.url` 为配置值、候选出满上限；同一组坏地址（非 https、裸 origin、根路径、query、fragment）全部拒绝。

## 2. 配置与启动预检

- [x] 2.1 `CandidateSettings`：`download_source: Option<DownloadSource>`（`Direct` / `Node`）与 `download_url: Option<String>`，删除 `mirror_url` 与 `apple_mirror_url`。
- [x] 2.2 `download()`：`Direct` 要求 `download_url` 并走 `DownloadPlan::direct`；`Node` 不读但填写时仍校验。删除 `warn_mirror_risk` 与 `precision_speed_mirror_download_source_enabled` 事件。
- [x] 2.3 `config/development.yaml`、`config/production.yaml`：`PS_DOWNLOAD_SOURCE` 默认 `node`，两个地址键换成一行 `PS_DOWNLOAD_URL`，默认空。
- [x] 2.4 `.env.example`、`config/configuration-reference.yaml` 同步；`config/test.yaml` 不含该键，无需改动。
- [x] 2.5 回归：`direct` 缺地址拒启；坏地址拒启；`node` 填了坏地址同样拒启；`tuna`、`apple`、`direct`（大小写或尾随空格）、`mirror` 都不是合法取值。

## 3. 数据库迁移

- [x] 3.1 新增迁移 `m20261204_020000_precision_speed_download_source_kind`：撤旧 CHECK → 把 `tuna`、`apple` 归并为 `direct` → 按 `('direct','node')` 重建，保留自动生成的约束名。
- [x] 3.2 回退：先撤约束、把 `direct` 退回 `NULL`，再恢复 `('tuna','node','apple')`。
- [x] 3.3 保留 `m20261204_010000_precision_speed_apple_download_source`，新迁移叠在其上。
- [x] 3.4 回归：历史 `tuna` / `apple` 行升级后变成 `direct`，旧值写入被 23514 拒绝；回退后变为 `NULL` 且旧集合恢复。合成账本清单、私有库往返步数与 `private_store` 用例同步。

## 4. 文档与规格

- [x] 4.1 `docs/wiki/precision-speed.md`：「下行来源（直链或节点）」重写为两个取值、两种协议、各自配什么，并把九站封禁表与直链可达性实测表移入「历史调研」小节。
- [x] 4.2 `docs/api/README.md` 与 `docs/wiki/status.md` 同步 `download.source` 取值；`cargo api-docs` 重新生成 `docs/api/openapi.json`（`DownloadChannel` 枚举为 `direct` / `node`）。
- [x] 4.3 新增本 OpenSpec 变更并写规格增量；`hub-apple-cdn-download-source`、`hub-response-level-download-source`、`hub-download-source-default-node` 三个目录标注「已被取代」，只作为历史记录保留。
- [x] 4.4 `tests/bruno/live/precision-speed/candidates/get-candidates.bru` 的 `download.source` 断言改为 `direct` / `node`。

## 5. 验证

- [x] 5.1 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`。
- [x] 5.2 `cargo test --workspace --locked`（隔离专库，跳过 `postgres_public_migration_reversible_and_rejects_dirty_rows`）。
- [x] 5.3 `openspec validate --all --strict`。
- [x] 5.4 启动预检冒烟：`PS_DOWNLOAD_SOURCE=direct` + 带路径的 https `PS_DOWNLOAD_URL` 通过；不设 `PS_DOWNLOAD_URL` 时报「精准测速直链下载源需要 download_url」；默认（不设任何 PS 变量）为 `node` 并通过；`PS_DOWNLOAD_SOURCE=tuna` 与写回 `mirror_url` 均被拒。
- [ ] 5.5 前端（另一个仓）：`src/platform/speed-test/candidate-dto-v1.ts` 的 `DOWNLOAD_SOURCE_KINDS` 改为 `direct` / `node`，与本次部署同步上线。
