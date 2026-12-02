# T44 · `can_moderate` 反映真实维护权限

基线：Hub `dev@d1d9a09`。变更：`openspec/changes/expose-community-moderation-capability/`。

## 1. 改了什么

| 文件 | 改动 |
| --- | --- |
| `src/miniapps/precision_speed/community/moderation/roles.rs` | 新增只读判定 `Maintainer::holds(&impl ConnectionTrait, Author) -> Result<bool>`，按 `app_id` + `user_id` 查维护角色表；`require_in` 的 `lock_shared` 语义不变。 |
| `src/controllers/miniapps/precision_speed_community.rs` | `context` handler 取一次 `access.author()?`，昵称与 `can_moderate` 都用它；`can_moderate` 由 `Maintainer::holds(&ctx.db, author)` 填充，删除 `false` 硬编码。 |
| `src/dtos/precision_speed_community/output.rs` | `Context::can_moderate` 补字段文档（写入 OpenAPI 描述）。 |
| `docs/api/openapi.json`、`openapi-service.json` | `cargo api-docs` 重新生成；仅该字段描述与响应说明变化，schema 仍是 `boolean`。 |
| `tests/precision_speed_community_moderation.rs` | 扩展 `report_replay_role_revocation_and_scoped_cursors`：`/me/context` 未登录 `401`、授权前维护者与同应用成员都 `false`、授权后维护者 `true` 且成员仍 `false`、跨应用既有 `401`、撤销后 `false`。 |
| `tests/bruno/.../moderation/get-maintainer-context.bru` | 维护者上下文断言由 `false` 改为 `true`。`get-other-context.bru` 保持 `false`（该用户在 `text-other` 无角色行）。 |
| `docs/api/README.md`、`docs/wiki/precision-speed.md`、`docs/wiki/status.md`、`docs/miniapps/precision-speed/api-integration-audit.md` | 删除「`can_moderate` 恒为 `false`」的表述，写明与授权同源、撤销即回落，并补核对命令与失败判断。 |

`docs/miniapps/precision-speed/r7-*.md` 是历史轮次的验收记录，未改写。

## 2. 权限判定复用了哪段现有逻辑

复用 `src/miniapps/precision_speed/community/moderation/roles.rs` 里已有的维护角色判定：`Maintainer::require_in`（队列、详情、处置在事务内调用，`lock_shared` + `Error::Forbidden`）与新增的 `Maintainer::holds` 过滤同一张 `precision_speed_community_moderation_maintainers` 表的同一列（`app_id`、`user_id`），差别只在于读路径不加锁：

- 读路径不提交副作用，没有需要与角色撤销串行的决定，加共享锁只会把撤销事务拖进 GET 的往返时间。
- 写路径继续用 `require_in`，撤销与写入之间的竞态窗口因此不变。

`AppId` 范围来自会话解析出的应用，因此角色判定天然按应用隔离。

## 3. 测试结果

一次性回环专库：`initdb` 新建独立集群（仅监听 `127.0.0.1` / `::1`，端口 55432），角色 `miniapp_hub_test_runner` 非超级用户、不属任何角色、不拥有数据库，库 `miniapp_hub_test` 属主为临时管理员，`public` schema 已从 `PUBLIC` 收回权限；先以该角色跑通 `tests/common/db.rs` 的护栏查询（返回 `t`）再执行用例，跑完销毁实例与数据目录。

```text
cargo fmt --all -- --check                                   通过
cargo clippy --workspace --all-targets --locked -- -D warnings 通过
cargo api-docs --check                                       两册均「已同步」
cargo test --workspace --locked                              退出码 0，31 个 result 行全部 ok，595 passed / 0 failed
cargo test --locked --test precision_speed_community_moderation 5 passed
python3 tests/bruno/run.py moderation                        22/22 通过（41 tests、22 assertions）
python3 tests/bruno/run.py text                              27/28：见下「预存在失败」
openspec validate expose-community-moderation-capability --strict  有效
```

覆盖矩阵（Rust，隔离专库真实路由）：

| 场景 | 结果 |
| --- | --- |
| 维护者（应用 1 角色行内） | `200` + `canModerate: true` |
| 同应用普通成员 | `200` + `canModerate: false` |
| 撤销角色后同一会话 | `200` + `canModerate: false`，同时队列/详情/处置 `403` |
| 未登录 | `401` + 唯一 `Bearer` 挑战 |
| 跨应用持证（`text-other` 令牌打本应用路径） | `401`（既有行为：会话在应用绑定时即被拒，先于角色查询） |
| 未绑定/停用/未知应用 | `404`（`tests/precision_speed_community_text.rs` 既有断言） |
| 非维护者举报 | `201 submitted`（原断言保留，见下） |

**预存在失败（非本次改动引入）：** `tests/bruno/.../text/post-unsupported-score-report.bru`（seq 28）在基线 `d1d9a09` 上同样失败。它在 seq 25 `delete-current-session.bru` 撤销 `textTokenA` 之后仍用该令牌提交，得到 `401 unauthorized` 而非期望的 `422 not_implemented`。已用 `d1d9a09` 的临时工作树复跑同一夹具与该目录，失败内容与我的工作树逐字一致（`expected 401 to equal 422`）。未在本变更修改该用例，属于独立的既有缺陷。

## 4. 确认没有把举报本身限成维护者专属

- `POST /reports` 的 handler 与 `workflow.rs` 的 `report` 路径没有碰：不读角色表，`can_moderate` 也不参与任何判断。
- 权限判定只在 `GET /reports`、`GET /reports/{reportId}`、`POST /reports/{reportId}/resolution` 的写事务内调用 `Maintainer::require_in`，与改动前一致。
- Rust 用例仍是同应用非维护者 `b` 举报得 `201 submitted`、重放得 `200`、重复举报得 `duplicate`，与维护者测试同在一个用例里执行并通过。
- 未改变任何 `401`/`403`/`404` 的既有边界，也未新增鉴权入口。
