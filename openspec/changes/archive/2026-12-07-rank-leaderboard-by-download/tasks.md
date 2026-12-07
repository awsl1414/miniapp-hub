# Tasks

## 1. 迁移

- [x] 1.1 新增 `m20261203_010000_precision_speed_public_results_download_order`：在 `precision_speed_public_results` 上加 `download_bps bigint GENERATED ALWAYS AS ((material #>> '{summary,downloadBps}')::bigint) STORED`，删除 `precision_speed_public_results_order`，新建 `precision_speed_public_results_download_order`（`deployment_id, app_id, download_bps DESC, completed_at_ms DESC, published_at_ms DESC, publication_id DESC`，`publication_id IS NOT NULL` 部分索引）。
- [x] 1.2 回退方向反向执行：删新索引、删生成列、按原定义重建旧索引。
- [x] 1.3 在已有行的表上实测补算：已公开行取到 `downloadBps`，已撤回行（`material IS NULL`）结果为 NULL 且不报错；回退后列与索引一起消失。见 `postgres_download_order_migration_backfills_existing_rows`。
- [x] 1.4 测试 schema 追加 `WithDownloadOrderSchema` 一层，迁移用例能在 `WithPublicationSchema` 造的既有行上单独施加这一步。

## 2. 排序与游标

- [x] 2.1 `public_read.rs`：键集过滤与 `ORDER BY` 改为四元键，`SELECT` 与 `row_key` 补 `download_bps`；`cohort_query` 不动。
- [x] 2.2 `public_projection.rs`：`PublicItem::order_key` 返回 `(download_bps, completed_at_ms, published_at_ms, publication_id)`，内存排序仍用 `Reverse`。
- [x] 2.3 `production/mod.rs`：`LeaderboardCursor` 增加 `downloadBps`，边界还原与 `next_cursor` 构造同步改，不加重兼容默认值。
- [x] 2.4 控制器接口描述改写为下行速率先行的口径。

## 3. 测试

- [x] 3.1 投影排序用例：下行高者优先、上行高但下行低不排前、下行相同才比完成时间与发布时间。见 `s08_download_bps_leads_then_completion_then_publication`。
- [x] 3.2 Postgres 用例：同一下载相同/不同组合下的页内顺序，以及 `limit=1` 逐条翻完不重复不漏行。见 `postgres_leaderboard_orders_by_download_before_time`。
- [x] 3.3 旧形状游标被拒并映射到 `Failure::InvalidInput`，新形状可往返。见 `s08_leaderboard_cursor_in_the_previous_shape_is_rejected`。
- [x] 3.4 账本断言同步：`tests/precision_speed_score_b2_migrations.rs` 追加新迁移，`assert_cohort_schema` 更新期望账本。

## 4. 文档与生成物

- [x] 4.1 更新 `docs/api/README.md`、`docs/wiki/precision-speed.md`、`docs/miniapps/precision-speed/README.md`，并写明本人列表与榜单排序口径不同。
- [x] 4.2 更新 `openspec/changes/finalize-precision-speed-api/contract.md` 与 `add-precision-speed-result-reporting/design.md` 中的排序口径。
- [x] 4.3 运行 `cargo api-docs` 重新生成 `docs/api/openapi.json`。
- [ ] 4.4 小程序仓：T112 对齐 `boardOrder` 一致性校验与产品文档，本仓不改前端。
