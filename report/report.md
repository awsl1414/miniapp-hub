# W7 · 释放单张已绑定图片 + 退役旧直传入口

分支 `awsl1414/w7-image-release`，基线 `24c81b8`，worktree 内作业。

## 一、结论速览

| 项 | 结果 |
| --- | --- |
| 任务一：`DELETE /precision-speed/community/me/images/{imageId}` 释放单张已绑定图 | 已交付（设计 + 实现 + 验收回归） |
| 任务二：退役 `POST /private-file-uploads/{upload}` | 已交付，`uploadPrivateFile` 已从生成物消失，旧路径 `404` |
| `form()` 的 `uploadUrl` | 改为 `/api/v1/apps/{app}/platform/files/{uploadId}`，社区配图随之指向它 |
| `make openapi-target` | 归零（设计与实现无差异，66 个操作） |
| 全量测试 | 仅剩既存的 `wechat_foundation_a2` 两条失败 |
| `make openapi-check` | 仍红：`scripts/check-api-docs-counts.py` 的既有分组映射缺陷（见 6.1），与本次改动无关 |

## 二、任务一：释放单张已绑定图片

### 2.1 接口

`DELETE /api/v1/apps/{app}/precision-speed/community/me/images/{imageId}`，分组
`precision-speed-community`（门 `community_enabled`），`sessionBearer`，需 `Idempotency-Key`。
`200` 返回 `{ releasedImageId }`；未知/非本人/从未绑定/已释放后换新键一律 `404`；待审在途的版本 `409`。

路径不带 `draftId`：一张图绑定到哪个帖子是服务端按绑定记录查出来的事实，不由路径指定，
所以释放挂在「本人的配图」这一层，与草稿层的预留、完成、取消并列。

### 2.2 语义决策：允许释放绑定到当前公开版的图

`release_reference_in`（`src/platform/storage/sealing/references.rs:251`）按
`(工作版, 槽, 代次)` 推导稳定引用并释放，与版本处于什么状态无关——绑定、下架、删除走的是同一个释放动作。
拒绝公开版只会把这个操作本来要补的空缺留着（「不删帖也想撤掉一张图」正是需求本身），
所以允许，并把代价写清楚：

- 该代次的引用被释放后按回收策略回收字节，**案件证据里的这张图不再可读**，与删除单图同一条后果；
- 帖子的文字、版本号、其余配图、话题与审核组证据都不动。

### 2.3 「已绑定」的判据：读投影，而不是清单里有没有行

最初实现是「从 `precision_speed_community_media_private_images` 删掉那一行」。数据库直接拒绝：

```
ERROR 23503: FOREIGN KEY (work_id, previous_position)
  REFERENCES precision_speed_community_media_private_images(work_id, position)
```

这张表的有序清单是自引用链（`previous_position` 是生成列 `NULLIF(position,0)-1`），
再加 `position BETWEEN 0 AND last_position` 与 `admissions.last_position` 的外键，
**当版清单按其结构就是不可变的**——它就是审核组证据（`claim::group_seal` 的输入）。

所以释放改成两层协同，全部在可写路径内：

1. 释放该代次的 F1 稳定引用（`PrivateFiles::release_reference_in`）；
2. 预留槽转成 `occupied=false, closed=true`：不再占草稿配额，也不再被当成可复用就绪代次；
3. **读投影按 F1 的持久事实过滤**：`miniapp_private_file_generations.reference_released_at IS NULL`。
   `posts::media::version_images` / `versions_images`（列表、详情、话题页）与
   `media::grants` 的整组签发都加了这个谓词，于是释放后的图不再计入帖子，图票也不再签发它。

`bound_images`（释放前解析归属）用的是同一个谓词，所以「已释放」与「从未绑定」在客户端是同一个出口：
换新动作键再释放 → `404`；同键重放 → 回执重放 `200`。

### 2.4 待审在途的版本拒绝释放（`409`）

`claim::members` 要求位置连续且 `len == last_position + 1`，`convergence` 收敛时按整组复核
`forum_group_seal`。清单虽然不改，但释放会关掉槽，`members` 会因 `r.occupied` 不成立而少一格并判冲突。
驱动只扫 `p.state='media_pending_v1'`、`fail_in` 也守同一状态，所以只要拒绝在途版本，就不会有
迟到的领取打到已释放的组。

## 三、任务二：退役旧直传入口

### 三.1 `form()` 的核实结论：社区配图**走**它

派发时的假设是「社区配图可能用自己的预留接口」。实测链路是
`CommunityFiles::issue`（`src/platform/storage/mod.rs:78`）→ `PrivateFiles::form()`（同文件 `:270`），
返回的 `uploadUrl` 就是 `form()` 拼的那条；社区的 `ReservedSlot::form`
（`src/dtos/precision_speed_community/media.rs:93`）原样把它交给客户端。
前端（`dev@2cdcdd2`）按 `privateUploadsPrefix = /platform/files/` 校验 `uploadUrl` 前缀，
所以改 `form()` 正是让前端重新认得上传地址的修复点，而不是破坏点。

### 三.2 让 `platform.files.upload` 成为通用入口

旧实现硬编码 `Slot { purpose: Purpose::Feedback }`，而存储层的 `lock_slot` 按 purpose 匹配，
社区槽是 `Purpose::Community`，必然 `404`；它也只接受 `application/octet-stream`，没有 `uploadGrant`。
按「先改契约、再改实现」修了三处：

1. **设计**：`platform.files.upload` 的 `requestBody` 从 `application/octet-stream` 改成
   `multipart/form-data` + `$ref: UploadMultipart`（`UploadMultipart` 组件本来就在设计里，
   只是这条操作没引用它），描述写明「先提交 uploadGrant、再提交 file」；`security` 保持 `sessionBearer`。
2. **实现**：`upload` handler 改成
   `form::stage`（校验 grant、流式限体、核对图片魔数并暂存）→ **取回表单授权的那个槽**
   → `complete_as(…, None)` 封存。用途与会话都来自槽记录，入口不再自己拼 purpose。
3. 为了把槽传出来，`form::stage` 的返回类型从 `()` 改成表单授权的 `Upload`，
   `FormAdmission.upload` 改为 `pub(crate)`；`stage_bytes`（头像完成端点复用）保持原签名，调用点未动。

格式校验的归属：字节的静态 JPEG/PNG/WebP 魔数与净化在 `form::stage` 里做；
社区预约声明的 `mime` 与实际代次的比对仍由社区自己的完成端点
（`PUT /me/drafts/{draftId}/images/{imageId}` → `complete_image(Some(expected))`）负责。

### 三.3 删除项

- 路由与 handler：`UPLOAD_PATH`、`stage_upload`（`src/controllers/platform/private_files.rs`）
- OpenAPI 特殊处理：`openapi.rs` 里给旧入口补错误信封的那段；同时从 `paths(...)` 移除 `stage_upload`
- 中间件路径判断：`private_file_limits::is_upload` 从「POST 旧路径」改为「PUT `platform/files/{uploadId}`」，
  60 秒字节预算跟着新的 multipart 入口走
- 不保留别名、不重定向、不做双写；旧路径现在由框架直接 `404`

### 三.4 顺带补齐：三条响应补 `Cache-Control: no-store`

设计侧给 `platform.files.reserve` 的 `201`、`platform.files.read` 的 `200` 补了
`Cache-Control` 与 `x-request-id`（`upload` 的 `204` 本就有）；实现侧 `reserve` 与 `upload`
在处理函数里显式带上 `Cache-Control: no-store`。`read` 的 `200` 由
`storage::image_response` 已经发 `private, no-store`，不重复覆盖——注意这只是比设计里写的
`no-store` 更严，设计沿用生成物的 `enum: [no-store]`。

## 四、可观察行为变化（客户端需要知道）

| 变化 | 说明 |
| --- | --- |
| `uploadUrl` 值 | 由 `/private-file-uploads/{slot}` 改为 `/platform/files/{slot}`，这是前端前缀校验期望的形态 |
| 字节上传方法 | `POST` → `PUT`，且**需要**同应用 `Authorization: Bearer`（原来没有 Bearer） |
| 上传 `204` 的含义 | 字节已暂存并封存（原来只是暂存，封存要在完成端点做）。社区完成端点此时是重放，返回同一代次 |
| 跨应用上传 | 由 `404` 变为 `401`：会话 Bearer 绑定应用，凭据先失效，轮到槽位归属之前就返回了 |
| 会话已撤销后上传 | 同样先掉凭据 → `401`（原先是存储层绑定的 `404`） |
| 新接口 | `DELETE /me/images/{imageId}`，需 `Idempotency-Key` |

## 五、验证命令与输出

```
$ timeout 120 cargo fmt --all -- --check      → 无输出（OK）
$ timeout 900 cargo clippy --workspace --all-targets --locked -- -D warnings
    Finished `dev` profile ... （0 error / 0 warning）
$ timeout 300 cargo api-docs --check
    docs/api/openapi.json 已同步。
    docs/api/openapi-service.json 已同步。
$ timeout 300 make openapi-target
    API 设计与生成物一致（66 个操作）。
    已生成 target/api/api-design.json
```

`uploadPrivateFile` 在生成物中已不存在：

```
$ grep -c uploadPrivateFile docs/api/openapi.json        → 0
$ python3 - <<'PY'  # 生成物里已无旧路径
  /api/v1/apps/{app}/private-file-uploads/{upload}       → 不存在
```

全量测试（`TEST_DATABASE_URL` 指向 `/tmp/w7pg` 的隔离库）：

```
$ timeout 2400 cargo test --workspace --locked \
    -- --skip fail_closed_without_current_qualified_evidence
    ... 30 个 test binary 全部 ok
    test result: FAILED. 4 passed; 2 failed  (wechat_foundation_a2)
      enabled_bad_settings_fail_closed
      rejects_bad_wire_before_dispatch_and_does_not_ack_unknown_customer_service
```

这两条是任务书列明的既存失败，未修。`fail_closed_without_current_qualified_evidence` 按任务书跳过。

新增/改写的定向回归：

| 用例 | 断言 |
| --- | --- |
| `convergence::tests::release_frees_one_bound_image_without_deleting_the_post` | 公开版两图释放其一：同键重放同一回执、换新键 `404`、非本人 `404`、未知 `404`、帖子仍公开、读投影只剩另一张、`reference_released_at` 落库、槽 `closed && !occupied`、清单行仍在 |
| `precision_speed_community_image_reservations::first_issuance_…` | 社区预留的 `uploadUrl` 以 `/api/v1/apps/{APP}/platform/files/` 开头，且对它 `PUT` multipart 能暂存成功 |
| `requests::openapi::documents_upload_as_write_only_multipart` | 旧路径不存在；`PUT platform.files.upload` 是 multipart + `UploadMultipart` + `sessionBearer`；组件仍在 |
| `requests::openapi::documents_private_files_as_three_session_bound_steps` | 上传是 multipart（不再 octet-stream）；`201`/`200`/`204` 都声明 `no-store` |
| `requests::openapi::documents_community_scope_mutations_…` | 社区操作 23 → 24，释放操作的 operationId 与认证 |
| `miniapp_private_files_f1::disabled_upload_has_no_write_or_reap_entry` | 旧路径 `404`（无别名）；停用时现存字节入口同样 `404` 且 `no-store` |
| `platform_runtime_cli::real_reap_is_storage_only_and_keeps_neighbor_files` | 改为经新上传入口封存后回收（`confirmed = 2`：净化图 + 缩略图），邻居文件不受影响 |

## 六、设计里发现的歧义与既存缺陷

### 6.1 `make openapi-check` 仍红（既存，与本次改动无关）

```
API 文档计数不一致：docs/api/README.md:52：声明 14 条路径、19 个操作，
生成物为 0 条路径、0 个操作（分组 platform）
```

`scripts/check-api-docs-counts.py` 把「分组 platform」映射到**名为 `platform` 的 tag**，
但生成物里没有这个 tag（只有 `platform-auth`、`platform-files` 等）。
基线 `24c81b8` 同样如此（`git show 24c81b8:docs/api/openapi.json` 里没有 `platform` tag），
所以这条声明从来无法通过；`precision-speed` 与 `miniprogram-demo` 两组也有同样的映射空洞。
脚本在可写路径之外，本次未改。为不把旧路径写成仍然存在，README 与接入报告里
属于本次改动的事实（旧入口退役、`/platform/files` 三操作、两册与客户端册计数、社区 24 操作）
都已按生成物更新；剩下的是表格里更早批次留下的陈旧行（`/me`、`/sessions`、`/privacy-notice` 等）。

### 6.2 `make spec-check` 一红（既存）

```
Totals: 18 passed, 1 failed
Details: openspec validate miniapp-private-files --type spec
```

任务书已列为既存失败，未修；`precision-speed-community` 含新增场景后通过。

### 6.3 任务书与可写路径的冲突（已按最小必要放宽，逐条列出）

| 文件 | 改动 | 为什么不可避免 |
| --- | --- | --- |
| `src/miniapps/precision_speed/community/receipts.rs` | `Operation::ReleaseImage` + `Recorded::ReleasedImage` 各一项 | 释放要按同组删除类操作的口径走回执；回执表 `operation` 列无 CHECK，不需要迁移（协调者已裁定允许） |
| `src/controllers/miniapps/precision_speed_community.rs` | 一行 `.add(media::RELEASE, delete(media::release))` | 新路由必须在路由装配点登记，没有其它入口 |
| `src/miniapps/precision_speed/community/posts/media.rs` | 两条投影查询加 `JOIN … reference_released_at IS NULL` | 有序清单按 schema 不可删，投影过滤是唯一不改证据链的做法 |
| `src/controllers/platform/private_files/form.rs` | `stage` 返回 `Upload`；`FormAdmission.upload` 改 `pub(crate)` | 「改读 `authorize_form` 返回的槽」必须有把手 |
| `docs/api/README.md`、`docs/miniapps/precision-speed/api-integration-audit.md` | 旧路径相关段落与计数 | 否则文档把已退役入口写成现役；README 的计数由 `make openapi-check` 核对 |
| `tests/fixtures/miniapp_media_safety_m1/runtime.rs`、`tests/platform_runtime_cli.rs` | 改走新上传入口（PUT + Bearer，封存语义） | 它们是旧入口的实测调用方，不改就测不出真实链路 |

### 6.4 未处理、留给后续

- `tests/bruno/**`（W5 在改）里还有对旧路径与 `Cache-Control` 的断言：
  `platform/profile_privacy/post-avatar-reserve.bru` 断言头像 `uploadUrl` 等于
  `/api/v1/apps/avatar/private-file-uploads/…`，`post-file-reserve.bru` / `put-file-upload.bru`
  用的是旧入口。本次按不可写路径要求未动，`make bruno` 会失败。
- `docs/wiki/content.md:25` 的 `curl` 示例仍写 `private-file-uploads`，属 wiki 使用页，未改。
- `docs/miniapps/precision-speed/community-media-contract.md` 仍把共用字节入口写成旧路径。
- `platform.files.read` 仍硬编码 `Purpose::Feedback`：社区配图的读取走图票（`GET /images/{imageId}/{variant}`），
  不经这条入口，所以保持原样；若将来要让社区也能用通用读取，需同样的按槽取 purpose 改造。
- `submission` 的回放复核（`admission::check_replay` / `source_images`）读的是不可变清单，
  释放后不会变化，所以回放仍判一致；这是选择「投影过滤」而不是「删清单行」的额外好处。
