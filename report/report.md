# W11 · 私有文件上传通道补 POST

基线 `dev@ab64ed9`（设计已含 `platform.files.uploadViaPost`），作业分支 `awsl1414/w11-upload-post`，worktree 内作业，未触碰主工作树。

## 结论速览

| 项 | 结果 |
| --- | --- |
| `POST /platform/files/{uploadId}` | 与 `PUT` 走同一个 `stage_and_seal`，无方法分支 |
| 缺 `uploadGrant` 的 `POST` | `422 invalid_input`，不再可能 `405`（路由注册了 `post`） |
| 带正确 grant 的 `POST` | `204`，正文空，`Cache-Control: no-store` |
| `check-api-design.py` | 归零：`API 设计与生成物一致（67 个操作）。` |
| 头像完成端点（任务 4） | **未改**：小程序端从未接过头像上传，当前无调用方 |
| 遗留待协调者改设计处 | `docs/api/api-design.yaml` / `src/controllers/miniapps/precision_speed_community/media.rs` 的社区预留描述仍只写 `PUT /platform/files/{uploadId}`（见第 4 节） |

## 1. POST 与 PUT 如何共用同一实现

`src/controllers/platform/private_files.rs`：

```rust
pub fn routes() -> Routes {
    Routes::new()
        .add(FILES_PATH, post(reserve))
        .add(FILE_PATH, get(read).put(upload).post(upload_via_post))
}

async fn upload(...) -> Wire<...> { stage_and_seal(extracted, &ctx, request).await }          // #[utoipa::path(put,  operation_id = "platform.files.upload", ...)]
async fn upload_via_post(...) -> Wire<...> { stage_and_seal(extracted, &ctx, request).await } // #[utoipa::path(post, operation_id = "platform.files.uploadViaPost", ...)]

async fn stage_and_seal(extracted, ctx: &AppContext, request: Request) -> Wire<...> { /* 原来的整段实现 */ }
```

- 认证、查询串校验、准入、表单暂存、`complete_as` 封存全部在 `stage_and_seal` 里，**不看请求方法**；两个 `#[utoipa::path]` 包装只是为了让 `operationId` 与设计一致（生成物里是两条操作），函数体各一行。
- 没有「如果方法不是 PUT 就……」分支，也没有保留只接受 PUT 的旧路径；删掉其中一个包装就等于删掉一条通道，不留兼容层。
- 两个操作的 OpenAPI 形状除 `operationId` 与 `description` 外逐字段相同，由 `tests/requests/openapi.rs::documents_private_files_as_three_session_bound_steps` 断言（归一化 `operationId`、去掉 `description` 后整体相等）。这条断言同时兜住错误响应面：`PrivateFilesContract` 修饰器原来只给 `put` 注入 `401/404/409/413/422/503`，现在对 `put`/`post` 同一份清单一起注入，否则 POST 只有 `204`，客户端按方法选型会被误导。

`src/middleware/private_file_limits.rs` 的 `is_upload` 由 `request.method() == Method::PUT` 改为 `matches!(*request.method(), Method::PUT | Method::POST)`。这是 60 秒上传预算的判定，也是 `src/middleware/access_log.rs:200` 判定 `no_store` 的依据，改一处两处同时生效。

## 2. 任务 4 核查：小程序端是否接过头像上传

**没有接过，因此不改头像完成端点。**

核查方式（只读小程序仓 `WeChatProjects/precision-speed`，本机 `dev@2cdcdd2`）：

- `grep -rn "avatar" src/ shared/ tests/` → **0 命中**。小程序源码里没有任何头像相关代码：没有 `/platform/avatar` 的读取、预留、完成或删除调用。
- 头像完成端点（`PUT /platform/avatar/uploads/{uploadId}`，multipart）在本仓也没有任何前端调用方；`src/controllers/platform/profile_privacy/avatar_http.rs` 的 `complete` 依旧只有 PUT，也没必要现在补 POST。

顺带确认了「谁在用 `wx.uploadFile`」：

- 全仓 `uploadFile` 只出现在 `src/platform/wechat/community-media.ts`（社区配图）与两个测试里的 forbid 探针。
- 它 POST 的地址来自服务端签发的 `lease.uploadUrl`，客户端只做前缀校验：`privateUploadsPrefix = '/platform/files/'`（`src/features/community-media/hub-media-contract.ts:54`）。也就是说小程序实际打的就是 `POST /api/v1/apps/{app}/platform/files/{uploadId}` —— 正是本次修的这条路径；社区配图就是被 405 挡住的业务。
- `media::complete`（`PUT .../precision-speed/community/me/drafts/{draftId}/images/{imageId}`）registration 上仍是 `put`，但客户端不走它（客户端走平台通用上传入口并等回执）。它在我这次的可写路径外，也没有当前调用方，未改。

## 3. 全仓「上传只可能是 PUT」的假设逐条核对

| 位置 | 假设 | 处理 |
| --- | --- | --- |
| `src/middleware/private_file_limits.rs:20` | `method() == Method::PUT` | **已改**：PUT 与 POST 同预算 |
| `src/middleware/access_log.rs:200` | 复用 `is_upload` 决定 `no_store` | 随上一项自动覆盖，无需改 |
| `src/openapi.rs` `PrivateFilesContract` | 只给 `item.put` 注入错误响应 | **已改**：`put`/`post` 同一清单 |
| `tests/requests/openapi.rs` | `client.len() == 66`、只校验 `put`/`get` 形状 | **已改**：67，并新增 POST 形状与 PUT 一致性断言 |
| `tests/miniapp_private_files_f1.rs` | 上传 helper 硬编码 `Request::put` | **已改**：helper 带方法参数；`PUT` 仍是默认，新增 POST 一致性用例 |
| `openspec/specs/miniapp-private-files/spec.md:11,64` | 三步里上传只写 `PUT` | **已改**：成员同时接受 `PUT`/`POST`（MUST），并加「两种方法同义」场景 |
| `openspec/specs/precision-speed-community/spec.md:183` | 上传地址写作 `PUT /platform/files/{uploadId}` | **已改**：`PUT` 与 `POST` 同义 |
| `docs/api/README.md` | F1 段与两册计数写死 `PUT`、66 操作 | **已改**：加 `POST`，计数 67/23/69 |
| `docs/wiki/content.md:19` | 「字节上传走 `PUT /platform/files/{uploadId}`」 | **已改**：两种方法同义，并注明小程序只能用 POST |
| `docs/platform-capability-roadmap.md:88` | 客户端接口只列 `PUT` | **已改** |
| `docs/miniapps/precision-speed/community-media-contract.md:338` | 小节标题「共用：`PUT ...`」 | **已改**：`PUT`/`POST` |
| `docs/miniapps/precision-speed/api-integration-audit.md` | 路径表与 66 操作 | **已改**：路径表加 POST，计数 67/69 |
| `tests/bruno/platform/profile_privacy/` | 只有 `put-file-upload.bru` | **已补** 4 条 POST 用例（预留、缺 grant 的 422、正常 204、重放 409） |
| 日志事件名 | `private_file_sealed`、`task_*` 等不区分方法，也没有 `method` 字段插值 | 无需改 |

任务 4 之外的**未改项**（第 4 节详述）：`src/controllers/miniapps/precision_speed_community/media.rs:83` 与设计文件里同一条描述仍写「上传入口（`PUT /platform/files/{uploadId}`）」。

## 4. 未改但需要协调者决定的一处

`src/controllers/miniapps/precision_speed_community/media.rs:83` 的 `platform.media.reserve` 描述（`docs/api/api-design.yaml:12363` 有同一句话）写：

> 未封存槽的 `uploadUrl` 指向平台通用上传入口（`PUT /platform/files/{uploadId}`），与 `formFields.uploadGrant` 一起使用。

它是**社区配图的签发点**，而社区配图恰恰只能用 POST 上传。文字上不算错（PUT 仍然可用），但会把读契约的人引向小程序用不了的那条方法。它属于设计文件（`api-design.yaml` 不在本次可写清单内，且本次任务只允许为头像改它），所以留下未动；建议协调者做的一处改动是：`api-design.yaml` 该处与 `media.rs` 该描述同步改为「`/platform/files/{uploadId}`，`PUT` 与 `POST` 同义」，再 `cargo api-docs` 重新生成。我改动 `media.rs` 而不改设计会立刻让 `check-api-design.py` 与设计文本对不上。

## 5. 超出任务清单改动过的文件（及原因）

任务清单列了「可写路径」，以下三项在其外但对齐交付必需，一并说明：

- `docs/api/README.md`、`docs/miniapps/precision-speed/api-integration-audit.md`：写死了「49 路径 / 66 操作」「16 路径 / 22 操作」与逐路径方法表。`scripts/check-api-docs-counts.py`（`make openapi-check` 与 CI 的一环）逐条比对它们，不改就是红的。
- `docs/wiki/content.md`、`docs/platform-capability-roadmap.md`、`docs/miniapps/precision-speed/community-media-contract.md`：都是对上传通道的直接陈述，加 POST 后变成不完整。按 AGENTS.md「改变能力时同一交付更新使用页」处理。
- `tests/bruno/run.py`、`tests/bruno/README.md`：`privacy` 套件请求数 66 → 70，与新增 4 条用例一致；`run.py` 会断言实际执行数。

`report/report.md` 原先是 W8b 阶段的报告，本次按交付要求覆盖；旧内容在 `af6a457` 的历史里仍可取回。

## 6. 验证命令与实际输出

环境：`TEST_DATABASE_URL` 由 `testpg.sh /tmp/w11pg 55450 w11test` 起隔离库（`postgresql://miniapp_hub_test_runner:***@127.0.0.1:55450/miniapp_hub_test`）。

```sh
timeout 120 cargo fmt --all -- --check
# exit=0（无输出）

timeout 900 cargo clippy --workspace --all-targets --locked -- -D warnings
#     Checking miniapp-hub v1.0.0 (/home/logan/orca/workspaces/miniapp-hub/w11-upload-post)
#     Finished `dev` profile [unoptimized + debuginfo] target(s) in 13.40s

timeout 300 cargo api-docs --check
# docs/api/openapi.json 已同步。
# docs/api/openapi-service.json 已同步。

timeout 300 python3 -B scripts/check-api-design.py 2>&1 | tail -5
# API 设计与生成物一致（67 个操作）。

timeout 300 python3 -B scripts/check-api-docs-counts.py 2>&1 | tail -2
# API 文档的路径与操作计数与生成物一致。

timeout 1800 cargo test --locked --test mod 2>&1 | tail -3
# test result: ok. 54 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.54s

timeout 1800 cargo test --locked --lib private_files 2>&1 | tail -4
# running 0 tests
# test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 416 filtered out; finished in 0.00s
# （lib 里没有以 private_files 命名的单元测试；私有文件的用例都在下面这个集成二进制里）

timeout 1800 cargo test --locked --test miniapp_private_files_f1 2>&1 | tail -9
# running 5 tests
# test disabled_upload_has_no_write_or_reap_entry ... ok
# test post_and_put_share_one_upload_channel ... ok
# test upload_waits_for_session_before_locking_slot ... ok
# test post_upload_keeps_the_upload_budget ... ok
# test authorized_upload_seal_private_reads_and_revoke ... ok
#
# test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.87s

timeout 1800 cargo test --locked --test miniapp_profile_privacy_p1 2>&1 | tail -7
# running 4 tests … test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured;
# （头像/资料隐私仍只走 PUT，未被本次改动影响）

timeout 900 python3 tests/bruno/run.py privacy 2>&1 | tail -2
# {"suites": {"privacy": {"expected": 70, "passed": 70, "failed": 0, "skipped": 0, "missing": 0,
#  "tests_passed": 70, "assertions_passed": 73, "ok": true}}, "incomplete": [], "passed": 70}
```

定向验收逐条对照：

| 判据 | 证据 |
| --- | --- |
| `check-api-design.py` 归零、49 路径 / 67 操作 | 上面脚本输出；`python3 -c` 枚举生成物得 `total ops: 67`，该路径方法为 `['get','put','post']` |
| `POST` 不带 grant → `422`（不是 `405`） | Rust `post_and_put_share_one_upload_channel` 第 0 项断言 `422` + 正文含 `invalid_input`；Bruno `post-file-upload-missing-grant.bru` 断言 `422` 通过 |
| `POST` 带正确 grant → `204` | 同用例第 3 项；Bruno `post-file-upload-channel.bru` 断言 `204` 且正文空、`cache-control: no-store` 通过 |
| 与 `PUT` 响应正文、状态码、错误码完全一致 | Rust 用例对 7 个场景逐项断言 `post[i] == put[i]`（状态码 + 正文全等），覆盖 422/404/204/409；外加 OpenAPI 层「去 `operationId`/`description` 后整体相等」 |
| 同一槽重复提交返回同一份结果 | 同用例第 4 项：已封存槽再提交 → `409 conflict`，两条通道状态码与正文全等；Bruno `post-file-upload-channel-replay.bru` 复验 |
| POST 拿到 60 秒上传预算 | `post_upload_keeps_the_upload_budget`：全局超时 80ms、正文延迟 200ms 的 POST 仍 `204` |

收尾：`pg_ctl -D /tmp/w11pg/data stop -m fast`。

已知既存失败（本轮未跑全量 `cargo test --workspace`，故未触及）：`fail_closed_without_current_qualified_evidence`、`enabled_bad_settings_fail_closed`、`rejects_bad_wire_before_dispatch_and_does_not_ack_unknown_customer_service`。
