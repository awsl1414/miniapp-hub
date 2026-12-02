# T64 社区配图阶段 C+D 交付报告

范围：`openspec/changes/add-precision-speed-community-media` 的 1.7、1.8、1.9。契约文件
`docs/miniapps/precision-speed/community-media-contract.md` 未改动，F1/M1/B2 的谓词与锁序未改动。

## 提交

| 阶段 | 提交 | 标题 |
| --- | --- | --- |
| 1.7 | `d1f3fec` | feat: 受理社区配图有序清单并投影计数与详情字段 |
| 1.8 | `a2ef94f` | feat: 驱动社区配图待审版收敛公开或整版失败 |
| 1.9 | `6919cb6` | test: 验证配图待审状态的迁移约束与旧库存口径 |

基线：`a1533cc`（Hub `dev`，含 T54 阶段 A `ca5ae8c` 与 T55 前端接入）。

## `imageIds` 校验位置

判据分两处，互不重复：

- 元素形状（JSON 数组、元素是 UUID 字符串、显式 `null`/非数组）：`src/dtos/precision_speed_community/input.rs:445`（`ImageList::ids`），非数组/`null` 在 `input.rs:452` 回单条 `field:"imageIds"` 无 `index`。
- 批内形状（0–9 个、互不相同、非 nil；超量只报首个越界位置）：`src/miniapps/precision_speed/community/media/admission.rs:22`（`validate_ids`）。HTTP 解析阶段就调用它（`input.rs:467`），因此无需私有文件端口即可回 `422`；受理事务里再兜底一次（`admission.rs:46`）。
- 归属与就绪（同 `draftId`、同作者、同会话、已封存 `ready`、未被别的版本占用）：`src/miniapps/precision_speed/community/media/admission.rs:80-115`（`Images::freeze`），未知/异主/跨草稿/未封存统一回 `Error::Issues([{field:"imageIds",index,reason:"invalid"}])`，不区分「不存在」与「不是你的」。
- 首提省略/`[]` 折叠为无配图：`input.rs:279`；修订省略=继承、`[]`=清空：`input.rs:350`。
- 控制器把清单接进受理：`src/controllers/miniapps/precision_speed_community.rs:77`（`image_input`）与 `:89`（待审 `202`）。

## 读投影改动点

| DTO | 字段 | 定义 | 填充 |
| --- | --- | --- | --- |
| `PublicPost`（`PostSummary`/`PostDetail` 的扁平部分） | `imageCount`、`coverImageId`（仅计数非零时出现） | `src/dtos/precision_speed_community/output.rs:39,42` | `posts/projection.rs:37-38` |
| `PostDetail` | 有序 `imageIds`（≤9） | `output.rs:56` | `posts/projection.rs:54` |
| `AuthorContent`（`AuthorDetail`） | 待审/失败版该版 `imageIds`；下架版仍五字段 | `output.rs:114` | `posts/projection.rs:85-105` |

`PostState` 新增 `Pending`（`output.rs:20`），`author_state` 把 `media_pending_v1` 投影成 `pending`
（`posts/projection.rs:117`），`deleted` 仍按不存在处理。配图清单的唯一读取口是
`src/miniapps/precision_speed/community/posts/media.rs`：单版 `version_images`、列表批量
`versions_images`（`unnest` 一次取齐，不随页大小增加查询）。列表与话题页因此各多一条 SELECT：
`posts/topic_reads/tests.rs` 的固定查询数断言由 6/4 改为 7/5，仍与页大小无关。

## 收敛驱动任务

- 判定与扫描：`src/miniapps/precision_speed/community/media/driver.rs:72`（`advance`），分类在 `:168`
  （确定拒绝优先于不可读，两者都优先于「还没结论」；整版截止已过仍无结论时按未通过的图位置失败）。
- 收敛事务：`media/convergence.rs:38`（既有，全组通过才一次写入绑定、`pending → published`、
  逐图发布标记、话题链接与计数、S1 事实）。
- 整版失败事务：`media/convergence.rs:199`（`fail`）/`:244`（`fail_in`），撤销同组精确 M1 尝试后
  把当版写成 `rejected` / `reviewUnavailable`，`review_fields` 记录图位置。
- 撤旧候选：`media/convergence.rs:325`（`retire_in`）现在由 `workflow/topics.rs:61` 的待审删除/
  换版路径调用；此前该函数是未注册的死代码，待审帖删除会整单 `409`。
- 作业：`src/tasks/advance_community_media.rs`，注册于 `src/app.rs:302`。
- 调度：`config/scheduler.yaml:7-10`，`schedule: '0 * * * * *'`、`run_on_start: false`（与既有
  测速作业一致，独立调度进程启动才运行）。
- 受理的整版截止改为只取 F1 精确未绑定截止（`media/admission.rs:109-111`），不再错取上传窗。

## 规格场景 → 测试

新增/改写的用例都跑在一次性回环专库上（`tests/common/db.rs` 护栏）。

| 规格场景 | 用例 |
| --- | --- |
| 有序清单与首图封面 | `pending_projection_and_driver_settle_whole_group`（发布后 `imageCount:2`、`coverImageId`=索引 0、详情两元素有序清单）；`image_ids_are_accepted_but_shape_errors_point_at_the_index`（首提省略/`[]` 不建媒体） |
| 跨草稿、未就绪与过量清单 | 同上 HTTP 用例（10 个 → `length`@9；重复 → `invalid`@1）；`reservations_b2` 用例 `original_order_empty_replacement_and_concurrent_ninth`（异主/异会话槽 → `imageIds` 按位置 `invalid`）；未封存与未知 UUID 走同一 `validate_ids`/`freeze` 出口 |
| 省略、空数组与清图 | `input.rs` 单测 `image_list_is_parsed_per_position`、`revise_modes_reject_undelivered_fields`（省略=继承、`[]`=清空）；`reservations_b2`（只带图修订得到 revision 2 的待审） |
| 待审零计数与对外不可见 | `pending_projection_and_driver_settle_whole_group`（作者读到 `pending` + 该版 `imageIds`；游客详情 `404`；列表不含；话题 `public_post_count` 为 0；`nothing_public` 断言零计数、无发布时间、无链接、无标记、无引用、无事实） |
| 单图失败整版失败而不剥图降级 | 同上（一过一 `risky` → 整版 `rejected`，`issues` 为 `imageIds`@1 `rejected`，作者仍读该版清单，`never_public` 证明无公开半套） |
| 全组通过的一次收敛 | 同上（驱动者收敛后三种读者读到同一份计数/封面/清单）；既有 `exact_group_publication_and_independent_fact`（单次收敛、单条 S1 事实、逐图发布标记）与 `refused_until_every_gate_passes_and_retire_is_one_transaction`（任一门不成立整笔回退） |
| 带图帖可读可删与公开后的冲突 | 同上末尾（待审删除：撤尝试、释放引用、清快照、作者入口 `404`）；公开后的晚到冲突由 `refused_until...` 与既有事实不可改写断言覆盖 |
| 三种读者看到的配图字段 | 同上（游客/他人/作者同一 `imageCount`、`coverImageId`、有序 `imageIds`；`mine` 只在作者响应） |
| 待审、失败与下架版的作者投影 | 同上（待审/失败给该版 `imageIds`）；下架只五字段由 `tests/precision_speed_community_moderation.rs:301,473` 的既有断言保持 |
| 未交付富字段按字段说明能力缺口（MODIFIED） | `image_ids_are_accepted_but_shape_errors_point_at_the_index`（`imageIds` 不再 `not_implemented`，`scoreReport` 单独 `unsupported`） |
| 1.9 迁移：旧库存不变、脏库存报错 | `tests/precision_speed_community_media_migration.rs`：生成列为空、旧帖仍公开；无出处/错版出处提交失败；非零计数、非空审核字段、非空发布时间、字面 `pending`、未知状态即时拒绝；伪指针与越界位置写入失败 |

用例位置：`tests/fixtures/precision_speed/community/media/convergence.rs`
（`pending_projection_and_driver_settle_whole_group`）、`tests/precision_speed_community_text.rs`
（`image_ids_are_accepted_but_shape_errors_point_at_the_index`）。

## 验证输出

一次性回环实例：`initdb` 新建、仅监听 `127.0.0.1:55471`、库 `miniapp_hub_test`、登录角色
`miniapp_hub_test_runner`（非库 owner、无提升权限、`public` schema 的 `CREATE` 已撤销），
`TEST_DATABASE_URL` 只经环境变量注入，未打印 URI。验收后实例已销毁。

```sh
cargo fmt --all -- --check                                  # 通过
cargo clippy --workspace --all-targets --locked -- -D warnings   # 通过（无输出即无告警）
cargo api-docs --check                                      # docs/api/openapi.json 与 service 册已同步
python3 -B scripts/check-api-docs-counts.py                  # 43 路径 / 56 操作，与 README 一致
cargo test --workspace --locked \
  -- --skip postgres_public_migration_reversible_and_rejects_dirty_rows
                                                            # 569 passed / 0 failed / 7 ignored / 1 filtered
```

- 唯一 `--skip` 的用例是本机 PG 18 既有的 `postgres_public_migration_reversible_and_rejects_dirty_rows`
  （报错文案断言），与本任务无关；不跳过时它单独失败，其余 569 个全通过。
- 未用测试或源码阅读代替的操作面：真实微信图片审核、真实取图与停写演练、真机与 DevTools、
  双仓联调，均未在本轮执行（需各自授权窗口）。
- `cargo loco task` 冒烟未跑：本工作树没有 `.env`（仅有 `.env.example`），任务注册由
  `src/app.rs:302` 编译期保证，驱动逻辑由上面的隔离用例直接覆盖。

## 未完成项与依据

- **1.10 交付物**：OpenAPI 已随 1.7 重新生成（新字段与新状态），但 Bruno 配图套件与跨仓库
  契约对账（3.1）、最短闭环演练（3.2）、归档顺序（3.3）属于后续阶段，未在本轮做。
- **`docs/wiki/` 与状态页**：本轮只改了 `docs/api/README.md:110` 的 `imageIds` 口径（
  `cargo api-docs` 计数与描述要求）。社区配图使用页与状态页的成页更新属于阶段收尾的
  双仓文档对账（3.1），未在本轮改写，避免与协调者的收尾切片冲突。
- **停写与回退口径**：不新增开关。停写 = 下掉应用配图能力并停 `advance_community_media`
  （旧表单与在途对象写按既有 F1 停写口径处理）；回退 = 基线迁移已显式拒绝自动回退
  （`migration/src/m20261202_000200_precision_speed_community_media_admission.rs` 的 `down`
  返回「停用媒体受理时保留出处，禁止自动回退」；预留表的 `down` 在仍有行时抛错）。因此回退
  口径是「保留出处、不自动降级」，不是可逆迁移。
- **待审态的回复与举报入口**：待审版对他人等同不存在，回复与举报在既有 `require_public` /
  `require_reportable` 上自然 `404`，本轮未新增专门用例（`nothing_public` 与公开路径用例间接覆盖）。
- **失败版重提**：`retryUnchanged` 在问题项全部是图位置时允许原样重提（
  `workflow/topics.rs:272-281`），图是否改对由重新送审判定；对应的端到端重提用例可在 1.10 补齐。
