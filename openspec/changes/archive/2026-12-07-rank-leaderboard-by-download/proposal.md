# Proposal

## Why

榜单当前按完成时间倒序：谁测得晚谁靠前，与「谁网速快」无关。用户裁定榜单要回答的是速率排名，因此排序主键改为下行速率，上行速率仍展示但不参与排序。既有语义里的时间倒序保留为下行相同时的次级比较，读侧行为变化最小。

## What Changes

- 榜单排序改为 `downloadBps DESC → completedAtMs DESC → publishedAtMs DESC → publicationId DESC`。不做 60/40 加权，不归一化，排序留在 Hub。
- `download_bps` 不是独立列，而是 `material.summary.downloadBps` 的派生值。新增 STORED 生成列并建立与之匹配的排序索引，键集分页沿索引读，不每批重排全表。
- 榜单游标键加一位下拉速率。旧口径令牌（缺 `downloadBps`）一律解码失败，路由映射为 `422 invalid_input` + `details.kind="cursor_invalid"`，客户端重拉第一页。不做旧游标迁移、不加 `serde(default)`。
- 本人列表 `GET /me/results` 的排序语义不变（按完成时间与结果 ID 倒序），文档中说明两者不同。
- 同节点同口径的对比样本查询（`cohort_query`）不变：它取「最近 N 条样本」用于百分位，不是榜单排序。
- 同步 `docs/api/openapi.json`、`docs/api/README.md`、`docs/wiki/precision-speed.md`、`docs/miniapps/precision-speed/README.md` 与 `openspec/changes/finalize-precision-speed-api/contract.md`。

## Capabilities

### Modified Capabilities

- `precision-speed-result-reporting`：榜单公开投影的排序口径从时间倒序改为下行速率优先，游标键随之变化且不兼容旧令牌。该能力的规格增量目前位于尚未归档的 `add-precision-speed-result-reporting` 变更中，两处对同一需求的表述必须一致。

## Impact

- Hub 代码：`src/miniapps/precision_speed/results/private_store/public_read.rs`（排序与游标过滤、行键）、`src/miniapps/precision_speed/results/public_projection.rs`（内存排序键）、`src/miniapps/precision_speed/results/production/mod.rs`（`LeaderboardCursor` 与边界还原）、`src/controllers/miniapps/precision_speed_results.rs`（接口描述）。
- 迁移：新增 `m20261203_010000_precision_speed_public_results_download_order`——生成列 `download_bps`、新的排序索引，并删除不再匹配排序键的旧索引。已应用的历史迁移不改。
- 客户端可观察变化：榜单前几页的成员顺序改变；手上旧游标翻页会得到 `422 cursor_invalid` 而不是错页，需要重拉第一页。排名与比较的页面接线在 T112 随一致性校验一起对齐。
