# T36 报告：社区发帖的图片与测速附件字段

基线：Hub `fbb1f40`（本工作树，含 T34），前端只读参考 `precision-speed/t33-community-topics@2beb7d0`。

## 0. 结论先行

任务前提「纯后端字段缺口，补 DTO 就能让图片与附件跑通」**不成立**。两件事都缺在整条链路上，不是 DTO：

1. **图片**：`imageIds` 指向 Hub 的 F1 槽位 UUID（= 设计里的 `imageId`）。这个 ID 只能由「预留 → 上传 → 完成封存」三步产生，而 Hub **没有任何图片 HTTP 路由**（预留、完成、取消、取图都没有）。即使绕过路由直接接线写入，帖子会落到 `media_pending_v1`，而**收敛没有生产驱动**（`converge` 只有夹具调用），于是帖子永远不会公开，并且删除/编辑路径对该状态直接返回 `Conflict` —— 是不可回收的脏数据。这不是"少一个字段"，是 B3 交付没完成。
2. **测速附件**：设计要求走 B4 的 `attachment:{resultId,expectedRevision}` 引用本人已确认私存成绩，并**明确拒绝旧 `ScoreReportV1` 形状**（`openspec/changes/add-precision-speed-community/design.md:117`）。社区没有附件表/列，成绩域也没有对外「本人确认事实」读取口，所以 `scoreReport` 里的 `roundId/nodeId/...` 是客户端自报读数，没有可验证的信任链。

因此**只补 DTO 会把平台缺口变成别的不安全形态**（永不公开的帖子，或指向旧云对象的跨系统引用）。按协调者裁决，本轮改为交付**拒绝精度**（§2）：读侧不动、数据库不动、不伪造图片或附件能力。

调研时仓库把这些「不接受」固化成合同（本轮已按裁决有意改写）：

- `tests/precision_speed_community_text.rs:691,726`（原）：`imageIds`/`scoreReport`（含 `[]`/`null`）必须 `422 invalid_input`。现改为 `422 not_implemented` + 字段级 `unsupported`。
- `tests/precision_speed_community_text.rs:303,320`：公开详情与本人详情**必须没有** `imageIds/imageCount/topics/attachment` 字段（本轮未动，仍然成立）。
- `tests/bruno/.../post-unsupported-image.bru`（原）：断言 `details.issues == [{field:"input",reason:"invalid"}]`。现改为字段级信封，并新增 `post-unsupported-score-report.bru`。
- `tests/requests/openapi.rs`（原）：断言 `CreatePost` 不得有 `imageIds`。现改为「列出但声明提供即 422」。
- `docs/miniapps/precision-speed/api-integration-audit.md:80`、`docs/api/README.md`：已同步新信封。
- `openspec/changes/add-precision-speed-community/design.md:70`：「尚未交付的富字段（含 `[]/null`）均 `422`」——状态码保持 422，只把码与理由说得更准。

## 1. 调研结论

### 1.1 前端发出的精确负载

来源 `precision-speed/t33-community-topics`：

- `src/features/community/hub-r7-actions.ts:8-25`（`PostAttachments`）：
  - `imageIds?: readonly string[]`
  - `scoreReport?: ScoreReportAttachment`
- 形状守卫 `hub-r7-actions.ts:66-70`：
  - `imageIds`：`arrayOf(id)`，即非空字符串、非 `.`/`..`、不含 `\0`、去空白后非空；`length <= 9`；**去重后长度相等**（有序不同 ID）。
  - `scoreReport`：`{v:1, roundId, nodeId, methodId, finishedAtMs, downloadBps, uploadBps, latencyMs, networkType}` 全必需，`deviceModel` 可选；`text` = 非空、去空白非空、不含 `\0`；数值为安全非负整数。
- 发送时机 `hub-r7-actions.ts:85-96`（`attachmentBody`）与 `hub-write.ts:79-84`（`attachments`）：**只有非空才发**；空话题、空图片集、无附件时字段整体省略（缺省即"没有"）。
- 发送路径两条：`POST /posts`（首提，`hub-r7-actions.ts:99-110`）和 `POST /posts/{postId}/submissions`（`mode:"revise"` 修订，`:120-146`）。
- 前端传输层已放行这两个字段不预剥离：`src/platform/wechat/hub-trusted.ts:384-390` 的 `body()` 允许键包含 `imageIds`、`scoreReport`，注释写着"Hub 尚未实现图片与附件字段，由服务端判定未知字段并拒绝"。

读侧期望（同一仓，供后续投影对照）：

- `hub-r7-contract.ts:110-136` 的 `PostSummary`/`PostDetail` 目前**没有** `imageCount`/`coverImageId`/`imageIds`，且 `shape()`（`hub-r7-contract.ts:24-30`）**拒绝未知键**（`Object.keys(value).every(key => owns(required,key) || optional[key])`）。
- `src/features/community-author/hub-read.ts:8-45` 因此把 `imageCount` 投影成 `0`、`imageIds` 投影成 `[]`，注释：Hub 交付这些字段前不得在页面里补造。
- 但 `src/features/community-author/contracts.ts:104` 要求 `imageIds.length === imageCount` 且 `imageIds[0] === coverImageId`；`src/features/community-hashtags/public-client.ts:34-48` 要求概要含 `imageCount`，并有 `coverImageId` 时须与 `imageCount` 自洽（`hasCommunityImageCover`）。

### 1.2 Hub 侧行为（现状）

`CreatePost`（`src/dtos/precision_speed_community/input.rs:244-256`）与 `RevisePost`（`:258-290`）都是 `#[serde(deny_unknown_fields)]`。`imageIds`/`scoreReport` 是未知键：

- `http::json_body` 解析失败后返回 `Issue::invalid(Field::Input)`（`src/controllers/miniapps/precision_speed_community/http.rs:163-189`、`:337-345`）；
- 响应 `422`，`code:"invalid_input"`，`details.issues == [{"field":"input","reason":"invalid"}]`（`Field` 枚举见 `policy.rs:47-61`，`Reason` 只有 `invalid|length|rejected|unavailable`，`policy.rs:63-70`）。

即：**整单失败，报错不带字段名**，前端只能说"请求数据无效"。

### 1.3 Hub 预留/完成机制的真实前置条件

表 `precision_speed_community_media_reservations`（`migration/src/m20261202_000100_...sql:1-33`）键为 `(app_id,user_id,draft_id,id)`，`id` 就是客户端拿到的 `imageId`。

- `reserve_images`（`media/reservation.rs:355`）：
  - 需 `Action`（`Idempotency-Key` + `X-Mutation-Started-At-Ms`）与 `Intent::Confirm`；
  - 走 `DraftLock::after_receipt`：按 `(app,user,draft)` advisory lock，并按 `expected_revision` 校验"草稿无帖"或"帖存在且是本人 rejected/reviewUnavailable 且版次相符"；
  - 单批 `<= MAX_IMAGES(9)`、`local_image_id` 去重；整稿存活槽计数 `+ 新批 <= 9`；
  - 逐张 `fence.issue(files, bytes)` 向 F1 要上传表单，写 `expires_at_ms`；`replaces` 只允许替换同稿精确未绑定槽。
- `complete_image`（`media/reservation.rs:502`）：同 `DraftLock` + `exact()`（`session_id`、`source_revision` 相等）+ `!closed && !occupied` + 未过期，再 `files.complete_as(...)` 封装代次，回写 `generation` 与收敛后的截止。
- 因此：**没有完成（`generation` 为 NULL）的槽不能绑进帖子**；`admission::Images::freeze`（`media/admission.rs:28-118`）要求每张 `generation.ok_or(Error::Conflict)`，并要求 `r.session_id == session`、`!r.closed`，且 `occupied && reused.contains(id)`（复用原版）或 `!occupied && r.source_revision == post.revision - 1`（新版）。越权/他稿/他会话一律 `Error::NotFound`。

### 1.4 可以复用的接线模式（已存在）

`workflow/topics.rs:330-...` 的 `submit_with_images(action, input, images: Option<Images<'_>>)` 已经实现完整写入路径：

- 回执摘要分 `mediaV1`/`topicsV1` 两个域（`:397-470`），并保留旧回执兼容分支（`legacy`）；
- 事务内 `target(...)` → `Images::freeze`（`:585`）→ 冻结/保存话题快照 → 记 `Recorded::MediaSubmissionVersion`；
- 文字过审 + 有图 → 版本状态写 `media_pending_v1`（`:547-556`），返回 `Accepted::Pending`；
- 重放校验 `images.check_replay`、`admission::source_images` 精确比对。

`media/convergence.rs:34 converge()` 则实现「全组通过后同一短事务内：绑定 F1 稳定引用 → 公开当版 → 确认 M1 → 链 B2 → 写 S1 最小事实」（`:198-210` 附近）。

**但这条路径在生产装配里是关着的**（`workflow.rs:3-21`）：

```rust
#[allow(dead_code, reason = "预留入口只随专属迁移在隔离装配验证")] mod reservation;
#[allow(dead_code, reason = "待审受理只随专属迁移在隔离装配验证")] mod admission;
#[allow(dead_code, reason = "原会话整组领取不注册生产装配")]     mod claim;
#[allow(dead_code, reason = "末图收敛与撤旧候选不注册生产装配")] mod convergence;
#[allow(dead_code, reason = "最低 S1 事实只随收敛事务写入")]     mod publication_fact;
```

且 `submit_with_images` 本身是 `#[allow(dead_code, reason = "配图受理不注册 HTTP")]`（`workflow/topics.rs:329`）。

### 1.5 七处硬阻塞（逐条证据）

| # | 缺口 | 证据 |
| --- | --- | --- |
| 1 | 无预留/完成/取消 HTTP 路由 | 路由表只有 posts/replies/submissions/reports/me/*/topics（`controllers/miniapps/precision_speed_community.rs:39-58`）；`reserve_images`/`complete_image`/`cancel_images` 在 `src/` 内无任何调用者，只在 `tests/fixtures/...` 出现 |
| 2 | 客户端因此拿不到合法 `imageId` | 设计里的 `imageId` = 槽 UUID，只能由 #1 产生；前端 `hub-trusted.ts` 允许清单也没有 `image-reservations`/`completion`/`image-grants`；前端配图实现仍整体建在旧云（`features/community-media/compose-runtime.ts`、`platform/wechat/community-media.ts` 的 `community.reserveImages` 云 RPC） |
| 3 | 社区图拿不到微信审核结论 | 平台通用领取/传输显式排除社区暂存（测试 `community_staged_has_no_generic_claim_or_transport_permit`；设计「真实泛用领取闭锁；B3 不能直接调用私有标记」） |
| 4 | 收敛无生产驱动 | `converge(` 只被 `tests/fixtures/precision_speed/community/media/convergence.rs` 调用；`config/scheduler.yaml` 与 `src/tasks` 无任何社区媒体作业 |
| 5 | 无取图/字节读端点 | 设计有 `POST /posts/{postId}/image-grants` 与 `GET /images/{imageId}/{variant}`，代码与路由都没有 |
| 6 | DTO 表达不了待审 | `PostState`（`dtos/.../output.rs:18-23`）只有 `published|rejected|reviewUnavailable|takenDown`，无 `pending`；`Accepted::Pending` 无法序列化 |
| 7 | 卡住后不可回收 | `cleanup_topics`（`workflow/topics.rs:52-62`）对 `media_pending_v1` 直接 `Err(Error::Conflict)`，删除/下架都走不过去 |

结论：**只接写入 = 造一批永远不公开、也删不掉的帖子**。这是 `docs/miniapps/precision-speed/b3-publication-boundary-decision.md` 明确禁止的「半套公开」，该文开篇即「本文只裁定 4.2，未实施、运行或启用」。

### 1.6 读字段现在是"不能加"，不是"加了就行"

`PostSummary`/`PostDetail` 加 `imageCount`/`coverImageId`/`imageIds` 会**立刻打断现有前端**：`hub-r7-contract.ts` 的 `shape()` 拒绝未知键，`postSummary`/`postDetail` 守卫没有这三个键 → 整页读请求 `PROTOCOL` 失败。也就是说读投影必须与前端守卫同批发布，单独改 Hub 是破坏性变更。

同时 `tests/precision_speed_community_text.rs:303,320` 已在断言这些字段「必须不存在」，改动要先有意更新这些契约断言。

### 1.7 `scoreReport` 侧的信任链

Hub 成绩域实体：`precision_speed_results` 私存记录，键 `result_id: Uuid`（规范 UUID v4）+ 内部 `revision`（`results/scope.rs:91-108`）+ `summary{nodeId,methodId,completedAtMs,downloadBps,uploadBps,latencyMs}`（`controllers/miniapps/precision_speed_results.rs:558-580`）。`results/records.rs:206 attachment()` 能给出 `AttachmentFact`，但前置是 `PrivateRecord`（本人、未到期、未删除、版次相符）。

设计对社区附件的口径（`design.md:117`）：

> 不接旧 `ScoreReportV1`、`scoreReport/scoreEvidence/reuseConfirmedAttachment`，不接受前端重报读数、原始报告/设备/网络标识、候选 ID、榜单投影、本机历史或猜关联。……在发帖确认页预览并单独勾选附一条，提交 `attachment:{resultId,expectedRevision}`。

即：客户端自报的 `roundId/nodeId/finishedAtMs/...` 不是可验证依据，按设计**必须拒绝**；合法的附件输入是另一个字段形状（B4），而 B4 未交付：

- 社区无附件表/列（`migration/src/` 无 `attachment`/`score_report` 相关迁移或列）；
- 成绩域没有「按 resultId 取本人已确认事实」的对外口（`attachment()` 是内部函数，需要 `PrivateRecord`）；
- 设计给附件准备的错误口径 `422 media_invalid` / `422 invalid_score` 也没有落地（`Reason` 枚举无对应用值）。

`docs/miniapps/precision-speed/api-integration-audit.md:82` 同样写明：「帖子内测速附件 —— 仅有合成登记下的准入与字段裁剪……本人归属、帖子同版提交、公开投影与真实登记未交付；Hub 无对应路径。」`dispatch-plan.md:79`：「B4 合成登记，缺登记继续拒绝附件」。

## 2. 交付内容（协调者裁决 C：只做 Hub 侧精确拒绝）

原来四项 must-do 全部未实现：图片与附件都需要 B3/B4 整包能力，只改 DTO 会造出「永不公开且删不掉」或「跨系统引用旧云对象」的半成品。裁决改为 C 后，本轮交付的是**拒绝精度**，不碰读侧、不碰数据库：

| 改动 | 说明 |
| --- | --- |
| `CreatePost` / `RevisePost`（含 `retryUnchanged` 与 `revise` 两个分支）识别 `imageIds`、`scoreReport` | 新增 `Provided` 标记类型：字段**出现即记录**，形状、长度、显式 `[]`、`null`、错类型一律不解析。这样坏形状不会先退化成整单 `invalid_input`。 |
| 新增 `Field::ImageIds` / `Field::ScoreReport`、`Reason::Unsupported` | `details.issues[]` 变成 `[{field:"imageIds",reason:"unsupported"}]`；两个字段同时给时按键名固定顺序逐条回显。 |
| 新信封 `422 not_implemented` + `message:"该能力尚未实现"` | 控制器在 `validated()` 之前拒绝，因此**不写回执、不审核、不落库**；同一动作键随后仍可正常发纯文字帖。 |
| OpenAPI | `CreatePost`/`RevisePost` 列出这两个字段并带「提供即 422」说明；`unsupported` 进 `Reason` 枚举；发帖与重提的 422 描述追加 `not_implemented`（`src/openapi.rs` 的 `CommunityContract` 是错误码唯一来源）。 |
| 契约同步 | `openspec` 场景、`docs/api/README.md`、`docs/miniapps/.../api-integration-audit.md`、Bruno 两例、OpenAPI 契约测试断言。 |

### 2.1 为什么是 422 而不是 501

裁决让我二选一，我选 **422 + `not_implemented`**，理由：

1. **同一个入口有成功路径。** 去掉这两个字段后同一请求就是合法的 `201`；501 表达的是「该操作/端点在此服务器不可用」，与事实不符，也会误导监控与负载均衡把「发帖端点」判为未实现（T34 的两个 501 是整条端点都没有成功路径，形态不同）。
2. **设计已冻结 422。** `design.md:70` 写的是「尚未交付的富字段（含 `[]/null`）均 `422`」；改状态码会与冻结契约冲突，而更精确的码可以通过 `code` 表达。
3. **不是 `invalid_input`。** 422 在本控制器里已有 `invalid_input`/`content_rejected`/`cursor_invalid` 三个码（`http.rs` 的 `error_response`），再加 `not_implemented` 与本地惯例一致；关键是**不复用 `invalid_input`**，否则客户端会把能力缺口当成用户填写错误——那正是裁决要避免的。

### 2.2 未实现（明确不做）

- 读侧一个字没动：`PostSummary` 没有 `imageCount`/`coverImageId`，详情没有 `imageIds`/`attachment`。理由见 §1.6：前端 `shape()` 拒绝未知键，单独加会打断整页读协议。
- 不实现图片路由、可见性、收敛作业、`pending` 状态、`media_pending_v1` 回收。
- 不改数据库、不加表、不加迁移。
- 不改前端（另派）。

没有伪造，也没有「接受但静默丢弃」（那会让用户以为图挂上了）。

## 3. `scoreReport` 需要什么才能实现（B4）

1. **社区附件存储**（需迁移）：`app_id, post_id, revision` 唯一 + `source_result_id: uuid` + `source_revision` + 五字段规范快照（nodeId/methodId/completedAtMs/downloadBps/uploadBps/latencyMs）+ 登记时刻；不可变、随版推进。
2. **成绩域受信读取口**：按 `(app, account, result_id)` 取本人当前**已确认**私存记录及其 `revision`（复用 `records::attachment()` 语义，不新开公开查询路由）。
3. **请求形状改为** `attachment:{resultId,expectedRevision}`（与 `imageIds` 同批，`mode:revise` 允许 `attachment:null` 清除），并参与动作回执摘要。
4. **投影**：`PostDetail`/可读 `AuthorDetail` 追加 `attachment{nodeLabel, source:"userShared", downloadBps, uploadBps, latencyMs, networkType}`（前端 `shared/cloud/community-author.ts` 已定形状），只在版次有快照时输出。
5. **错误码**：`422 invalid_score`（或复用 `not_implemented` 之外的专用码）；前端 `describePostScoreError` 同步。
6. **验收**：他账户 resultId → `404`；过版/已删除/过期 → `409`/`404`；非 UUID v4 或 revision 非法 → `422`；公开投影只给五字段快照，不泄漏原始报告与设备标识。

在 1-3 落地前，Hub 只能拒绝；收下不登记等于接受未经核验的读数，违反设计。

## 4. 前端需要同步的改动（由协调者另派，本任务未动前端仓）

现在 Hub 返回 `422 not_implemented`，而前端**完全不认识这个组合**：`hub-r7-response.ts` 的 `decode()` 按 `status/code` 精确匹配，未命中即 `PROTOCOL`。最低需要：

1. `src/features/community/hub-r7-contract.ts:44` 的 `field` 枚举加 `'imageIds' | 'scoreReport'`。当前枚举只有 `input|draftId|category|title|body|expectedRevision|unpublishedOnly|limit|idempotencyKey|mutationStartedAtMs`，所以 Hub 现在返回的字段级 issue 会被 `issueDetails` 守卫整体丢弃。
2. 同文件 `reason` 枚举补 `'unsupported'`（现在只有 `invalid|length|rejected|unavailable`）。
3. `src/features/community/hub-r7-response.ts` 的 `decode()` 加一组匹配：`'422/not_implemented'` → `fail('BAD_REQUEST', { status, issues })`（或新增独立 `ServiceCode`，如 `UNSUPPORTED`）。语义上应归为**不可重试**，不要与 `UNAVAILABLE` 混同。
4. `src/features/community/write.ts` 的 `describeWriteError()`：现在对 `BAD_REQUEST` 会按 `labels[field]` 拼出「请检查图片的填写内容」——这正是要消除的表述。改为按 `reason === 'unsupported'` 优先给出「配图/测速记录能力尚未实现，请先发布纯文字帖」，不要归因到用户输入。
5. `src/features/community-author/draft.ts:495` 已有一个死分支等这个信号（`code === 'BAD_REQUEST' && issues.some(i => i.field === 'imageIds' && i.reason === 'unsupported')`）；枚举和映射补齐后它会自然生效，可直接作为回归用例。
6. 前端配图上传仍然全在旧云（`features/community-media/compose-runtime.ts:50`，`call` 走 `wx.cloud.callFunction`）。**B3 未交付前不要把它改指 Hub**：Hub 没有预留/完成/取图路由（§1.5 #1 #5）。若要按 D-10 让「带图发帖」可用，必须等 B3 落地后同批改前端。

## 5. B3 完整工作量与前置（供独立立项）

`docs/miniapps/precision-speed/b3-publication-boundary-decision.md` 开口即「只裁定 4.2，未实施、运行或启用」。按该文与代码现状，B3 = 三个可并行子包 + 一次联合验收：

### 5.1 子包 4.1 签发端口（卡在「域就绪预算」与「取消语义」）

- 现状：`reserve_images`/`complete_image`/`cancel_images` 实现在 `media/reservation.rs`，但**没有 HTTP**，且 `workflow.rs` 用 `#[allow(dead_code, reason="预留入口只随专属迁移在隔离装配验证")]` 挂载，等于只在夹具里跑。
- 卡点：①域内「就绪」预算沿用原上传截止，未批准独立预算前不得把 F1 的 60 分钟未绑定窗当作可用窗；②普通取消只许撤**未被 pending 预占**的槽，不能用 F1 的 `bound_post_id IS NULL` 判可取消；③`Intent::Verify`（重放前验证）与响应可重放性要给出可验证契约。
- 闸门：必须证明「上传窗 5 分钟 + 封存 90 秒租约 + F1 未绑定 60 分钟 + 业务绝对截止」四者容得下队列、九图、送审与最终锁等待；不足就预拒，不能靠续期。

### 5.2 子包 4.2 收敛与公开（卡在 M1 领取/取图/批量确认的窄端口）

- 现状：`converge()` 完整实现「全组通过 → 同事务绑定 F1 稳定引用 → 公开当版 → 确认 M1 → 链 B2 → 写 S1 事实」，但**无任何生产调用者**；`PostState` DTO 缺 `pending`，`cleanup_topics` 对 `media_pending_v1` 直接 `Conflict`（卡住后连删除都做不到）。
- 卡点：①社区暂存尝试被**通用领取显式排除**（`community_staged_has_no_generic_claim_or_transport_permit`），平台必须新增「社区专用、验域绝对截止与会话」的领取/取图/批量确认窄端口——不能给通用扫送开谓词；②`confirm_publish_in` 只逐图确认，缺少「锁内全批最早截止」的成组复验口；③收敛必须有受信驱动（作业/worker），且不得由回调直接调用。
- 闸门：`b3-publication-boundary-decision.md` 的锁序草案（应用/主体栅栏 → 原会话 → 维护角色 → 动作锁 → 草稿 advisory → 帖行 → 案件 → 槽 → attempt → F1 → B2）与「任何一项证不出就不公开、不剥图发文字」。

### 5.3 子包 4.3 字节授权与读取（卡在取图凭证与字节路由）

- 现状：设计与代码都没有 `POST /posts/{postId}/image-grants` 与 `GET /images/{imageId}/{variant}`；`PrivateFiles` 是**本地私有根**（`ObjectKey::storage_path`），没有对外字节出口。
- 卡点：短期票 + `private, no-store` + 无重定向 + 失效即空体 `404`/`503`；公开/本人/案件三种范围的凭证依据必须可证（案件图不得借用当前帖或父帖授权）。
- 闸门：真机与网关头的受控验证（`cloud-delivery.md` 的 V1/V2 项未完成）。

### 5.4 读投影与前端（必须与 4.2 同批）

- 概要加 `imageCount`、非零时 `coverImageId`；公开详情与可读作者详情加全序 `imageIds`；`imageCount` 必须等于 `imageIds.length`。
- 前端 `hub-r7-contract.ts` 的 `shape()` 拒绝未知键 → 读侧字段与前端守卫**必须同批发布**，否则整页读失败。
- 前端配图上传要从旧云切到 Hub 端口（本次调研 §6 已确认：Hub 只接受自签槽，旧云 id 无法验权/送审/回收）。

### 5.5 建议的交付顺序

4.1 签发端口（可独立联调）→ 4.3 字节读取（可在隔离对象上验证）→ 4.2 收敛与公开（依赖平台 M1 窄端口，风险最高）→ 读投影 + 前端同批 → 真机与生产启用分批验收。

## 6. 追加裁决：Hub 是否接管图片存储

**结论：接管，且只能接管。** 现有预留机制不接受外部对象 ID，也不存在「Hub 存的是别人家对象键」这条路径。

### 6.1 预留机制只服务 Hub 自签凭证 + 自有存储

- `CommunityFiles::issue`（`src/platform/storage/mod.rs:57-64`）在域锁内 `let slot = self.slot(Uuid::new_v4())`，再用 `PrivateFiles::new_grant()` 签发 `upload_grant`；返回 `UploadForm{upload_url, upload_grant, slot, expires_at_ms}`（`mod.rs:38-43`）。**`imageId`（= slot id）由服务端生成**，客户端只能在「完成」时回传一列已知 slot，不能自己指定 id。
- 字节落 Hub 自己的存储根：`ObjectKey::storage_path()` 由 `ObjectScope{app,subject,upload}` + `generation` + `kind(staging|full|thumbnail)` 推出本地路径（`platform/storage/objects.rs`）。仓库里没有 S3/COS 适配，也没有「按外部 URL 取对象」的分支。
- 封存校验真实内容：`complete_as`（`mod.rs:286-311`）先核 `actor.app_id()==slot.app && actor.user_id()==slot.subject`，再把 staging 封成 generation，并按真实字节校验图片格式/大小。
- 审核链只认 Hub 自有对象：`Images::freeze` 逐张 `fence.review_evidence(...)`（`mod.rs:113-127`）取 Hub 封存槽引用与未绑定截止；`stage_forum_in`（`platform/content_safety/media.rs:153-188`）再从 Hub 存储 `full_evidence_in` 读全量证据、算 sha256 后登记 M1。
- 入参层面没有外部标识的位置：`ImageInput`（`media/reservation.rs:37-56`）只有 `local`（客户端本机 id）、`bytes`、`mime`、`replaces`（同稿精确未绑定槽）。

### 6.2 T33 往旧云传，在 Hub 模式下是错的

明确写清：**前端 T33 的配图上传路径与 Hub 的存储/审核/生命周期模型不兼容，必须另派任务改前端。**

- `precision-speed/src/features/community-media/compose-runtime.ts:50-56`：`createComposeImages` 仅由 `cloudRuntime`（`wx.cloud.callFunction`）+ 三个旧云 env（`VITE_PRECISION_CLOUD_ENV`、`..._IMAGE_ORIGIN`、`..._UPLOAD_ORIGIN`）构造，门控只有 `PLATFORM === 'weapp'`，**没有 Hub/云分支**。
- 预留/完成/取消走旧云 RPC：`platform/wechat/community-media.ts:241,336,359` 的 `community.reserveImages|completeImage|cancelImages`。
- Hub 传输层白名单里没有这些路径：`src/platform/wechat/hub-trusted.ts:367-399` 只放行 posts/replies/submissions/me/*/topics。
- 后果：`imageIds` 实际是旧云函数签发的槽 id，Hub 既不能验权，也读不到字节送微信图片审核，更无法在 F1/M1 里封存、绑定、失效、回收。

### 6.3 若强行接受外部 ID，需要什么前置（结论：不该走）

1. 上传归属可证明（服务端签名或代理上传），否则他人对象 id 可被冒用。
2. 字节可达且可审（M1 现从自有存储取证据并校验摘要）；外部对象需要可验证读取凭据 + 短期 URL + 取图前后证据检查。
3. 期限可强制（上传窗/F1 未绑定/业务截止都建在 Hub 槽表上）。
4. 内容复验（`complete_as` 按真实字节校验；外部对象要先下载复验，等于拉回 Hub）。
5. 引用唯一与去重、删除/撤权级联都需要外部系统对等语义。

满足这些等于在 Hub 再造一套外部存储适配 + 凭据 + 生命周期，工作量大于 B3 本身。所以判定是「Hub 接管存储」。

## 7. 验证结果

一次性回环实例（`initdb` 新建、仅 `127.0.0.1`、随机端口、`lc_messages=C`），跑完已 `pg_ctl stop` 并删除数据目录：

```sh
TEST_DATABASE_URL=... cargo test --workspace --locked          # exit 0，31 个测试目标全 ok（lib 363 passed）
cargo fmt --all -- --check                                      # exit 0
cargo clippy --workspace --all-targets --locked -- -D warnings  # exit 0
cargo api-docs --check                                          # exit 0（openapi.json 已随接口提交）
```

针对性用例：

- 新增 `undelivered_rich_fields_are_rejected_by_field_name`：两字段同时给 → 按 `imageIds`、`scoreReport` 顺序回显；`null`/错类型/超长集/`[]` 同样按字段拒绝；拒绝后同草稿同动作键仍能发出纯文字帖（证明未登记回执）；纯文字路径不变。
- 既有 `review_failures_revision_and_strict_input` 的 strict 断言按新码拆分（`imageIds`/`scoreReport` → `not_implemented`，其余仍 `invalid_input`）。
- 新增两个 DTO 单测（无需数据库）：`Provided` 只记存在性、`retryUnchanged`/`revise` 两支都拦。
- `tests/requests/openapi.rs` 的契约断言从「`CreatePost` 不得有 `imageIds`」改为「列出但声明提供即 422；发帖与重提的 422 含 `not_implemented`；回复不含；读侧仍无图片字段」。
- Bruno：`post-unsupported-image.bru` 改为断言新信封，新增 `post-unsupported-score-report.bru`（`text` 套件请求数 27→28，已同步 `run.py` 与 README）。**未执行**：本机 `bru` 不在 `PATH`。

## 8. 环境踩坑（不属本任务）

- `.cargo/config.local.toml` 的 `rustc-wrapper = "/home/logan/.cargo/bin/kache"` 指向不存在的路径（本机 `kache` 在 `/usr/bin/kache`），`clippy`/`api-docs` 会以 `could not execute process ... kache` 失败；用 `CARGO_BUILD_RUSTC_WRAPPER=` 覆盖即可。我没有改这个本机文件。
- `initdb` 生成的实例默认 `lc_messages=zh_CN.UTF-8`，会让 `publication_tests.rs:661` 断言英文 `check constraint` 失败（判定与本次改动无关）。起实例时加 `-c lc_messages=C` 即绿。
- 该库护栏（`tests/common/db.rs` 的 `ROLE_CHECK`）要求测试角色在任何非 `verify_*` schema 上都没有 `CREATE`；给测试角色额外授予 `public` 的 `CREATE` 会被直接拒连。
