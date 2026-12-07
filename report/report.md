# W3b · precision-speed 参数差异按裁定收尾

分支 `awsl1414/w3b-params`，基线 `5fc690f`（`dev`）。本批只做协调者逐条裁定过的事：把上一批
（W3）报出的 13 条 query/header 参数差异按裁定落地，**改设计为主、改实现为辅**，不做兼容。

## 一、结论

- 裁定全部落地：1 条改实现（候选查询键改 camelCase）、13 条改设计（补/删/改名参数）、1 条删掉
  DELETE 图片的批量正文与 `CancelImages` 组件。
- `make openapi-target` 的 precisionSpeed 参数差异由 **13 行降到 0 行**；剩余差异只有 W4 负责的
  `demo-b` / `miniprogram-demo` 分组差异（分组未登记、5 条设计声明未导出、6 条导出未声明）。
- 候选查询键 `useIpHint`/`hasSystemProxy` 已与前端（`src/platform/speed-test/candidate-source-v1.ts`）
  对齐；旧 snake_case 键不保留别名，按未知键 `422` 并在 `details.issues[].key` 回显原始键名。
- 全量测试 33 个目标 799 通过 / 2 失败，失败是 `tests/wechat_foundation_a2.rs` 的两条既存失败
  （已用 `git stash` 在 `5fc690f` 上复现，与本批无关，W3 报告也列为既存）。

## 二、逐条裁定怎么落地

### 2.1 改实现：候选查询键改 camelCase

| 文件 | 改动 |
| --- | --- |
| `src/miniapps/precision_speed/candidates.rs` | `Selection::parse` 的键字面量 `has_system_proxy`/`use_ip_hint` → `hasSystemProxy`/`useIpHint`（Rust 结构体字段名保持 snake_case，只改查询键） |
| `src/controllers/miniapps/precision_speed.rs` | `#[utoipa::path]` 的 `params(...)` 两处 query 参数名同步改成 `hasSystemProxy`/`useIpHint` |
| `docs/api/openapi.json` | `cargo api-docs` 重新生成，只有这两行参数名变化（2 insertions / 2 deletions） |
| `openspec/specs/precision-speed-testing/spec.md` | 第 7 行查询键改为 `hasSystemProxy`/`useIpHint`，并写明旧 snake_case 键不保留别名、携带即按未知键 `422`；「默认关闭与严格查询」场景补 `reason` 为 `unknown` |
| `src/miniapps/precision_speed/candidate_tests.rs` | 单元测试的查询串改 camelCase；编码键名回显用例改为 `use%49pHint`（解码后是 `useIpHint`），保持「回显解码结果」这条断言语义不变 |
| `tests/requests/precision_speed_candidates.rs` | 请求级用例改 camelCase，并**新增**一条反例：`?use_ip_hint=true&has_system_proxy=true` → `422`、`details.issues[]` 依次为 `("use_ip_hint","unknown")`、`("has_system_proxy","unknown")` |
| `tests/requests/openapi.rs` | 文档参数名断言改为 `{"app","hasSystemProxy","useIpHint"}` |

**没有兼容代码**：`Selection::parse` 的 `match` 只认两个 camelCase 键，旧键落到 `_ => parser.unknown(&key)`，
因此旧键得到 `422` 且 `reason` 是 `unknown`（不是 `invalid`）。

### 2.2 改设计：描述与 parameters 自相矛盾处，以描述为准

`docs/api/api-design.yaml`：

| 操作 | 改动 |
| --- | --- |
| `precisionSpeed.guestCredentials.create` | 删 `Idempotency-Key`（描述写明「不需要…携带动作头按 422 拒绝」） |
| `precisionSpeed.me.results.publication.publish` | 补 `Idempotency-Key`（描述写了要带） |
| `precisionSpeed.me.results.delete` | `X-Expected-Revision` → `X-Expected-Result-Revision`，并补 `Idempotency-Key`（描述写「需要 `X-Expected-Result-Revision` 与 `Idempotency-Key`」，原声明两项都缺/错） |
| `precisionSpeed.me.results.publication.withdraw` | `X-Expected-Revision` → `X-Expected-Publication-Revision`，并补 `Idempotency-Key`（同上） |
| `precisionSpeed.me.results.claim.create` | 补 `Idempotency-Key`（描述写了要带） |
| `precisionSpeed.me.results.claim.preview` | 删 `Idempotency-Key`（预览不写库，实现也没有） |

> `me.results.delete` 与 `publication.withdraw` 除了裁定表里的「改头名」，实现同时要求 `Idempotency-Key`
> 且设计描述本来就写了它。只改头名会留下新的头差异（`Idempotency-Key` 缺失），所以按「描述为准」一并补上，
> 这是裁定表两行的直接后果，不是额外决定。

### 2.3 改设计：实现有真实用途、设计漏掉的参数

| 操作 | 补的参数 | 依据 |
| --- | --- | --- |
| `precisionSpeed.community.posts.delete` | query `unpublishedOnly`（boolean，可选，`required: false`） | 前端 `hub-write.ts:103` 会发；实现 `RemoveQuery.unpublished_only` 只接受字面 `true`/`false`，重复或非字面值 `422` |
| `precisionSpeed.community.reports.list` | query `state`（可选，`$ref: ReportState`） | 实现 `ReportQuery.state`；`None` 表示不筛状态（`moderation/reports.rs:208-216` 只在 `Some` 时过滤），所以描述写「缺省返回全部状态」 |

`posts.delete` 还差一项：生成物有 `Idempotency-Key` 而设计没有（裁定表只写了 query 那条）。这是实现里
真实存在的必填动作头（`precision_speed_community.rs:339` 声明，`action(&parts.headers)?` 用于写幂等回执），
属于「实现有真实用途、设计漏掉」的同一类，故一并补入；见第五节第 1 条说明。

### 2.4 改设计：删多余声明

| 操作 | 改动 | 依据 |
| --- | --- | --- |
| `precisionSpeed.comparisons.create` | 删 `Idempotency-Key` | 描述「无写入、不缓存」，实现也不解析动作头 |
| `precisionSpeed.community.imageGrants.create` | 删 `Idempotency-Key` | 图票只在读取时派生；实现 `media.rs:200` `reject_action` 显式拒绝动作头 |
| `precisionSpeed.community.replies.delete` | 删 `X-Expected-Revision`，补 `Idempotency-Key` | 模型层 `remove_reply` 的版本号硬编码不接收版本头；实现用动作键 |

### 2.5 删掉 DELETE 图片的批量正文

实际操作的 operationId 是 `precisionSpeed.community.me.images.cancel`（路径 `DELETE
/api/v1/apps/{app}/precision-speed/community/me/drafts/{draftId}/images/{imageId}`）。任务书写的
`precisionSpeed.community.me.drafts.draftId.images.imageId.delete` 在设计与生成物里都不存在，按路径与语义
认定为同一条操作后落地：

- 删 `requestBody`（`CancelImages`，`{imageIds:[…]}` 1–9 个）。
- 删 `components.schemas.CancelImages`（确认删后无引用：`grep CancelImages docs/api/*.yaml docs/api/*.json` 无命中）。
- 描述改单槽口径：「取消一个仍可取消的未绑定槽，不带正文。被占用、错归属或跨草稿的槽不关闭，不做部分关闭；
  重复取消已关闭的槽仍 `200` 并返回同一份关闭结果，`cancelledImageIds` 至多一项。」

生成物本来就没有 `requestBody`（实现 `media.rs:149` 用 `empty_body` 校验空正文），所以这项属于「设计声明了
实现不存在的正文」，`check-api-design.py` 不比对 requestBody 因而从未报出。

`openspec/specs/precision-speed-community/spec.md:195-198` 的单槽场景未回退（不在本批可写范围，未改动）。

## 三、`make openapi-target` 前后差异

### 改前（基线 `5fc690f`）

```text
API 设计核对失败：- 生成物有设计未登记的分组 demo-b
- 设计声明但未导出：
-   miniprogramDemo.items.create
-   miniprogramDemo.items.delete
-   miniprogramDemo.items.list
-   miniprogramDemo.items.read
-   miniprogramDemo.items.update
- 已导出但设计未声明：
-   demoBCreateItem
-   demoBDeleteItem
-   demoBListItems
-   demoBShowItem
-   demoBUpdateItem
-   uploadPrivateFile
- precisionSpeed.candidates.list（GET /api/v1/apps/{app}/precision-speed/candidates）：设计查询参数 ['hasSystemProxy', 'useIpHint']，实际 ['has_system_proxy', 'use_ip_hint']
- precisionSpeed.community.imageGrants.create（…/community/posts/{postId}/image-grants）：设计请求头 ['Idempotency-Key']，实际 []
- precisionSpeed.community.posts.delete（…/community/posts/{postId}）：设计查询参数 []，实际 ['unpublishedOnly']
- precisionSpeed.community.posts.delete（…/community/posts/{postId}）：设计请求头 ['X-Expected-Revision']，实际 ['Idempotency-Key', 'X-Expected-Revision']
- precisionSpeed.community.replies.delete（…/community/replies/{replyId}）：设计请求头 ['X-Expected-Revision']，实际 ['Idempotency-Key']
- precisionSpeed.community.reports.list（…/community/reports）：设计查询参数 ['cursor', 'limit']，实际 ['cursor', 'limit', 'state']
- precisionSpeed.comparisons.create（POST …/precision-speed/comparisons）：设计请求头 ['Idempotency-Key']，实际 []
- precisionSpeed.guestCredentials.create（POST …/precision-speed/guest-credentials）：设计请求头 ['Idempotency-Key']，实际 []
- precisionSpeed.me.results.claim.create（PUT …/me/results/{resultId}/claim）：设计请求头 ['X-Precision-Guest-Token']，实际 ['Idempotency-Key', 'X-Precision-Guest-Token']
- precisionSpeed.me.results.claim.preview（POST …/me/results/{resultId}/claim-preview）：设计请求头 ['Idempotency-Key', 'X-Precision-Guest-Token']，实际 ['X-Precision-Guest-Token']
- precisionSpeed.me.results.delete（DELETE …/me/results/{resultId}）：设计请求头 ['X-Expected-Revision']，实际 ['Idempotency-Key', 'X-Expected-Result-Revision']
- precisionSpeed.me.results.publication.publish（PUT …/me/results/{resultId}/publication）：设计请求头 []，实际 ['Idempotency-Key']
- precisionSpeed.me.results.publication.withdraw（DELETE …/me/results/{resultId}/publication）：设计请求头 ['X-Expected-Revision']，实际 ['Idempotency-Key', 'X-Expected-Publication-Revision']
```

（共 13 行 `precisionSpeed.*` 参数差异 + 1 行未登记分组 + 2 段操作名清单。）

### 改后（本批）

```text
cargo api-docs --check
docs/api/openapi.json 已同步。
docs/api/openapi-service.json 已同步。
python3 -B scripts/check-api-design.py --allow-drift
API 设计核对失败：- 生成物有设计未登记的分组 demo-b
- 设计声明但未导出：
-   miniprogramDemo.items.create
-   miniprogramDemo.items.delete
-   miniprogramDemo.items.list
-   miniprogramDemo.items.read
-   miniprogramDemo.items.update
- 已导出但设计未声明：
-   demoBCreateItem
-   demoBDeleteItem
-   demoBListItems
-   demoBShowItem
-   demoBUpdateItem
-   uploadPrivateFile
python3 -B scripts/render-api-json.py target/api/api-design.json
已生成 target/api/api-design.json
```

precisionSpeed 参数差异 13 → 0；只剩 W4 负责的 `demo-b` / `miniprogram-demo` 分组差异。

## 四、验证

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过（先 `cargo fmt --all` 处理了新增测试用例的行宽） |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 通过，无警告 |
| `cargo api-docs --check` | 通过（两册生成物与源码同步） |
| `make openapi-target` | 只余 W4 分组差异（见第三节） |
| `cargo test --workspace --locked --no-fail-fast -- --skip fail_closed_without_current_qualified_evidence` | 33 个目标、799 通过、2 失败（既存，见下） |
| `python3 -B scripts/check-api-docs-counts.py` | 失败且**与本批无关**：`docs/api/README.md:21` 声明 48 条路径 / 64 个操作，两册生成物合计 50/68。`docs/api/README.md` 的路径表与计数自 W3 路径重排后就未更新（`docs/api/README.md:84` 仍写旧路径 `/precision-speed/speed-tests/candidates`），本批 openapi.json 的路径/操作数未变（HEAD 与本批都是 49 路径 / 66 操作 + 服务册 1/2） |

定向验收：

- `make openapi-target` 不再报任何 precisionSpeed query/header 参数差异，剩余差异只落在
  `demo-b` / `miniprogram-demo`（W4）。
- camelCase 请求 `candidate-a?useIpHint=true&hasSystemProxy=false` → `503 service_unavailable`（不是 `422`），
  由 `tests/requests/precision_speed_candidates.rs::standard_candidates_anonymous_closed_and_isolated` 覆盖并通过；
  该用例同时用 `tests/requests/openapi.rs` 断言文档参数名。
- snake_case 请求 `candidate-a?use_ip_hint=true&has_system_proxy=true` → `422 invalid_input`，
  `details.issues[]` 为 `("use_ip_hint","unknown")`、`("has_system_proxy","unknown")`，同用例覆盖并通过。
- 单元层：`cargo test --lib candidate` 21 通过（含 `query_syntax_is_checked_before_semantics_and_decoded_keys_are_unique`、
  `rejected_query_keys_are_echoed_with_their_own_reason`）。
- 请求层：`cargo test --test mod -- precision_speed_candidates openapi` 22 通过。

### 既存失败（与本批无关，已在 `5fc690f` 上复现）

1. `tests/wechat_foundation_a2.rs::enabled_bad_settings_fail_closed`
2. `tests/wechat_foundation_a2.rs::rejects_bad_wire_before_dispatch_and_does_not_ack_unknown_customer_service`
   （期望 `503`、实际 `400`）

复现方式：把本批改动整体 `git stash push`，在 `5fc690f` 上跑 `cargo test --test wechat_foundation_a2`，
得到同样的两处 panic；`git stash pop` 后结果一致。本批未触碰 `src/controllers/webhooks/**` 与该测试夹具。

任务书列的 `fail_closed_without_current_qualified_evidence`（`old-health` 模式）按指示跳过，未修。

本批**没有新增失败**，也没有新增告警。

## 五、设计文件里新发现的自相矛盾（只报告，未改）

1. **`precisionSpeed.community.posts.delete` 的 `Idempotency-Key` 是裁定表之外的缺口**。裁定只写了补
   query `unpublishedOnly`，但「实现有真实用途、设计漏掉」的同类差异还有这一条（设计请求头
   `['X-Expected-Revision']`，实际 `['Idempotency-Key','X-Expected-Revision']`）。为满足「`make openapi-target`
   不再报任何 precisionSpeed 参数差异」的验收，我按第三节的依据补进了设计；如果协调者认为该头应改由实现删除，
   需要一次反向裁定。
2. **`precisionSpeed.community.reports.list` 的 summary 与新增 `state` 参数冲突**。summary 是「列出待处理举报
   （维护者）」，而 `state` 缺省时实现返回**全部状态**（`moderation/reports.rs:208-216`，`None` 不过滤）。
   按指示未改 summary（生成物里的 summary 也来自实现 `moderation.rs:33`，改设计会让两册文案分叉），
   后续应把 summary 与实现一起改成「按状态列出举报」。设计里已在该参数的 description 写明「缺省返回全部状态」。
3. **`precisionSpeed.community.me.images.cancel` 的实现文案仍是批量口径**。设计已改单槽，但
   `src/controllers/miniapps/precision_speed_community/media.rs:155` 的 description 仍写「返回 `422 invalid_input`
   且 `details.issues[].field` 为 `imageIds`」，而实现实际是 `Error::Conflict`（`409`）且没有字段问题的
   `issues` 结构；`ImageCancellation.cancelledImageIds` 也仍是数组（单槽时恒为 1 项）。这两处都在不可写路径里，
   未改。
4. **`openspec/specs/precision-speed-community/spec.md:198` 仍是批量字段口径**：同一单槽场景写
   `details.issues[].field` 为 `imageIds`，与单槽 `DELETE` 及实现的 `409` 不一致。文件不在本批可写范围。
5. **`precisionSpeed.comparisons.create` 的 422 描述是复制残留**：「游标无效时 details.kind 为 cursor_invalid」，
   但比较接口没有游标（参数只有 `app`，正文里是 `comparisonKey`）。未改。

## 六、本批未触及但已过期的引用（不在可写范围，交接）

| 位置 | 过期内容 | 归属 |
| --- | --- | --- |
| `docs/api/README.md:84,86,161` | 旧路径 `/precision-speed/speed-tests/candidates`；查询键仍写 `use_ip_hint`、`has_system_proxy` | 文档收尾 |
| `docs/api/README.md:21` | 「48 条路径、64 个操作」，实际两册合计 50/68（`check-api-docs-counts.py` 因此失败） | 文档收尾 |
| `docs/wiki/precision-speed.md:25,28,194,359,584,628` | 旧候选路径 6 处、旧 snake_case 查询键 9 处（含示例 curl、`reason` 示例 `has_system_proxy=yes`） | 文档收尾 |
| `docs/miniapps/precision-speed/ingress.md:13`、`docs/miniapps/precision-speed/api-integration-audit.md:45`、`docs/miniapps/precision-speed/design-conflicts-audit.md:111-112` | `use_ip_hint` 键名与旧候选路径 | 文档收尾 |
| `tests/bruno/live/precision-speed/candidates/*.bru`、`tests/bruno/miniapps/precision-speed/candidates/*.bru` | 旧路径 `/precision-speed/speed-tests/candidates` 且仍用 snake_case 键（`get-valid-query.bru`、`get-duplicate.bru`、`get-candidates-hints.bru`、`get-candidates-bad-encoding.bru`、`get-invalid-encoding.bru`），断言里的 `key` 也是 `use_ip_hint` | W5 |

说明：`tests/bruno/**` 属 W5，本批按约束未改；但改完 camelCase 后这些用例的断言会失败，W5 需要同步
键名与路径。

## 七、提交内容

- 设计：`docs/api/api-design.yaml`（13 条参数裁定 + `CancelImages` 正文与组件删除）、`docs/api/openapi.json`（重新生成）。
- 实现：`src/miniapps/precision_speed/candidates.rs`、`src/controllers/miniapps/precision_speed.rs`。
- 测试：`src/miniapps/precision_speed/candidate_tests.rs`、`tests/requests/precision_speed_candidates.rs`、
  `tests/requests/openapi.rs`。
- 规格：`openspec/specs/precision-speed-testing/spec.md`。
