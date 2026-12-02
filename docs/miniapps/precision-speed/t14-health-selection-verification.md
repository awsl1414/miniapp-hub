# T14：健康作业节点选择轮换验收

工作树 `t14-health-selection`，基线 `dev@1431193`。本页记录 2026-12-02 的交付范围、选择策略、隔离用例与本机开发库 + 真实节点的验证结果。真实测量只执行健康作业本身，未伪造任何健康或计量证据；所有节点仍然失败，候选仍按设计不产生 `Completion`。

## 一、问题

本机开发库 + 真实 speedtest.cn 节点（目录 15 条、`max_nodes=3`）复现：健康作业每轮只测 ID 最小的 `429238`、`429244`、`429787`，结果 `measured=0 failed=3 skipped=12`，三个都是 `reason=latency`。`429238`、`429244` 的 TLS 握手直接 `SSLEOFError`。旧实现的 `plan()` 先按 `id` 排序再 `truncate(max_nodes)`，因此每轮固定撞上同一批坏节点，其余节点永远测不到。

## 二、选择策略

| 项 | 实现 |
| --- | --- |
| 账本 | 新增迁移 `m20261202_020000_precision_speed_health_attempts`，表 `precision_speed_health_attempts`，键 `(app_id, member_key)`，列 `attempted_at_ms`、`outcome ∈ {measured, failed}`。 |
| 排序 | 可测节点按 `attempted_at_ms` 升序，缺失记录（从未尝试）排最前，并列时按节点 ID 稳定排序。 |
| 记账 | `execute()` 对每个节点在测量开始前取 `now()`，成功或失败都写一次尝试；成功会覆盖旧记录，恢复的节点排回队尾。 |
| 免永久排除 | 尝试记录从不删除，轮完全部节点后最早失败的节点重新获得名额。 |
| 语义不变 | `max_nodes` 仍是每轮上限，超出部分计入 `skipped`；端点事实校验与失败关闭逻辑未改（T79 起额度不再在运行期裁剪，越界值由启动预检拒启，见 `openspec/changes/configure-precision-speed-budget/`）。 |
| 非投影状态 | 该表不参与候选投影；健康与计量证据仍只由 `precision_speed_node_health`、`precision_speed_node_metering` 提供。 |

尝试时间取本轮开始而非结束：失败可能刚好发生在健康截止之后，取结束时间会让「最近尝试」落在未来，下一轮错误地把该节点排到队尾。

## 三、先失败后通过的回归用例

`src/miniapps/precision_speed/catalog/health_tests.rs` 新增三条隔离用例（回环 TLS/WSS 替身 + 独享 PostgreSQL）：

- `failing_nodes_yield_their_slots_to_unattempted_nodes`：5 个节点、每轮 2 个名额，第一轮 `node-a`、`node-b` 全部失败，第二轮必须变为 `node-c`、`node-d`。
- `failed_nodes_return_after_a_full_rotation`：3 个节点、每轮 1 个名额，四轮依次为 `node-a`、`node-b`、`node-c`、`node-a`。
- `measured_nodes_also_rotate_to_cover_more_nodes`：成功测量的节点同样让位，两轮分别测 `node-a`、`node-b`。

临时还原旧选择逻辑（去掉排序）后三条用例全部失败：第一轮已失败后第二轮仍是 `node-a`、`node-b`，成功测量后第二轮仍是 `node-a`。恢复轮换实现后三条通过。

## 四、真实节点验证

先刷新开发库的目录与双栏事实（否则目录与双栏批次已过期，计划为空）：

```sh
LOCO_CONFIG_FOLDER=/tmp/t14-config cargo loco --environment development task precision_speed_web_job
LOCO_CONFIG_FOLDER=/tmp/t14-config cargo loco --environment development task precision_speed_catalog_bridge
LOCO_CONFIG_FOLDER=/tmp/t14-config cargo loco --environment development task precision_speed_domain_sync
```

连续三次执行健康作业，每轮名额均为 3：

| 轮次 | 失败节点 | 计数 |
| --- | --- | --- |
| 第 1 轮 | `429238`、`429244`、`429787` | `measured=0 failed=3 skipped=12` |
| 第 2 轮 | `429788`、`429984`、`430024` | `measured=0 failed=3 skipped=12` |
| 第 3 轮 | `433750`、`433787`、`433798` | `measured=0 failed=3 skipped=12` |

第二次与第一次测到的节点完全不同，第五轮以后继续向 `433824` 等节点推进。尝试账本核对：

```
 member_key | attempted_at_ms | outcome
------------+-----------------+---------
 429238     |   1796181323344 | failed
 429244     |   1796181324582 | failed
 429787     |   1796181325811 | failed
 429788     |   1796181332237 | failed
 429984     |   1796181333471 | failed
 430024     |   1796181333712 | failed
 433750     |   1796181342988 | failed
 433787     |   1796181344281 | failed
 433798     |   1796181345521 | failed
```

三轮 9 个节点全部失败，`precision_speed_node_health` 保持 0 行，符合失败关闭：本机出口无法与本批节点完成 TLS/延迟握手（`curl` 对节点域名返回 `000`，对公网对照返回 `200`），因此没有任何节点被测量成功。这证明名额轮换生效，但不证明任何真实节点可用。

## 五、验收命令

回环库 `TEST_DATABASE_URL=postgres://miniapp_hub_test_runner:verify_loopback_2026@127.0.0.1:5432/miniapp_hub_test`：

- `cargo fmt --all -- --check`：通过。
- `cargo clippy --workspace --all-targets --locked -- -D warnings`：通过。
- `cargo api-docs --check`：两份 OpenAPI 已同步，无接口变更。
- `cargo test --lib -- --test-threads=1`：357 passed、0 failed、7 ignored。
- 迁移账本相关：`precision_speed_fact_migrations` 18/18、`precision_speed_score_b2_migrations` 3/3，均已把新迁移计入期望顺序。

已知与本任务无关的基线失败：`precision_speed_publication_snapshot` 的 `fail_closed_without_current_qualified_evidence`、`old_view_never_joins_new_publication_or_revocation` 在基线上同样失败（见 [T8 验收](t8-health-writer-verification.md)）。`cargo test --lib` 全量首轮曾出现媒体上传 `408 ≠ 202`，单独重跑与全量复跑均通过，属本机并发时序抖动。

## 六、未完成项

- 名额轮换只覆盖「可测节点」；没有当前代端点事实的节点不进入排序，也不写尝试记录。这是既有可测性约束，未改变。
- 真实节点在本机出口全部握手失败，健康证据仍为 0；换成可连通的出口后应看到部分节点转为 `measured`，届时尝试账本的 `outcome` 才会出现 `measured`。
- `precision_speed_health_attempts` 不清理历史行；每个节点只保留一行，规模受目录节点数约束。
