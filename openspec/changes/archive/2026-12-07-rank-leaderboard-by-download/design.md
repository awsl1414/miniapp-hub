# Design

## 排序口径

```
download_bps DESC → completed_at_ms DESC → published_at_ms DESC → publication_id DESC
```

- 主键是下行速率。上行速率只展示，不进键：不引入加权、不做归一化，也不在客户端重排。
- 次级用完成时间沿用既有语义（时间倒序），下行相同时的比较方式与改造前一致，读侧只多一层前置比较。
- 末位 `publication_id` 保证键唯一，键集分页因此不依赖时间不重复。

## `download_bps` 取值：生成列而不是查询里现算

`download_bps` 不是独立列，它在 `material.summary.downloadBps` 里（`Material { summary, node_label, registration }`，`Summary.download_bps` 序列化为 `downloadBps`）。两条路都可以取到值，取生成列的理由是分页形态：

- 分页是 `BATCH_SIZE = 64` 的键集扫描，最多 `CANDIDATE_LIMIT / BATCH_SIZE = 16` 批。`ORDER BY (p.material->'summary'->>'downloadBps')::bigint DESC` 没有可用索引，每批都要对整个 168 小时窗口内的行排序，批数越多代价越成倍。
- `STORED` 生成列配合 `(deployment_id, app_id, download_bps DESC, completed_at_ms DESC, published_at_ms DESC, publication_id DESC)` 的索引可以让排序直接沿索引读，与前缀相等条件 `deployment_id`/`app_id` 对齐。
- 表达式索引也能达到同样效果，但它要求查询文本与索引表达式逐字匹配，而且不提供可读的列来对照游标键。生成列把「材料里的这个读数就是排序键」写成一次声明，SQL、游标和内存排序键共用同一个值。

撤回行的 `material` 为 NULL（表级 CHECK 已强制）；`material #>> '{summary,downloadBps}'` 逐层得到 NULL，`NULL::bigint` 仍是 NULL，因此补算与后续撤回写入都不会报错。实测覆盖见 `postgres_download_order_migration_backfills_existing_rows`。

## 旧索引只能新建迁移来替换

`precision_speed_public_results_order` 建在 `(deployment_id, app_id, completed_at_ms DESC, …)` 上，前缀与新的排序键不匹配，留着只会让每次写多维护一棵树。但它是已应用历史迁移的产物，不能就地改写，所以新增一条迁移同时做三件事：加生成列、删旧索引、建新索引。回退方向把三者反向执行，索引回到时间口径。

## 对比样本查询不改

`cohort_query` 取的是「同节点同口径最近的 `CANDIDATE_LIMIT + 1` 条样本」，用于计算百分位。它的 `ORDER BY completed_at_ms DESC, published_at_ms DESC, publication_id DESC` 表达的是取最近样本，LIMIT 也因此选择「哪 1025 条」；百分位只统计低于目标的行数，与样本顺序无关。如果把它改成下行优先，取到的样本集会变，反而会改变比较结论。它由 `precision_speed_public_results_cohort_order` 索引服务，不受本次索引替换影响。

## 游标不兼容，且不迁移

`LeaderboardCursor` 的负载就是上一页最后一行的榜单键，加了下行速率后键位改变。旧令牌解码失败即为 `CursorError::Invalid`，控制器映射为 `422 invalid_input` + `details.kind="cursor_invalid"`，客户端重拉第一页。

不给 `download_bps` 加 `serde(default)` 补 0：补默认值会让旧位置在新排序里继续翻页，既不报错也不会命中正确的下一页——静默错页比一次明确的拒绝代价大得多。

## 本人列表不同步改

`GET /me/results` 回答的是「我最近测了什么」，时间倒序比速率排序更合适，且它的游标键是 `(completed_at_ms, result_id)`，与榜单游标本就不可互换。本次只改榜单，文档里把两者差异写明。
