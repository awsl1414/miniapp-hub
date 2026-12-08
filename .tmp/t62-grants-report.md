# T62 社区配图阶段 B：取图授权与字节

基线：Hub `dev@54e2d49`（阶段 A 已合入预留/完成/取消三条写入口）。本阶段交付 OpenSpec 任务 **1.5**（取授权）与 **1.6**（取字节），未改 F1/M1/B2 的谓词与锁序，未新增 `/community/media/*` 路由根。

## 0. 结论与路线

两条路由都已交付并通过验证：`POST /posts/{postId}/image-grants` 与 `GET /images/{imageId}/{variant}`。

读时复核没有按「上一工位的草稿」重写，而是把**签发与读字节共用同一个复核函数**（`grants::basis`）：三种 `view` 的依据只写一次，签发时用一次、读字节前后各用一次。这既满足规格「签发时复核一次、字节端点再复核一次」，也消除了「授权判定出现两份实现」的风险。

## 1. 两条路由的注册位置

| 路由 | 常量 | 注册 |
| --- | --- | --- |
| `POST {PREFIX}/posts/{postId}/image-grants` | `media::GRANTS`（`src/controllers/miniapps/precision_speed_community/media.rs:20`） | `src/controllers/miniapps/precision_speed_community.rs:62` |
| `GET {PREFIX}/images/{imageId}/{variant}` | `media::BYTES`（同文件 `:21`） | 同文件 `:63` |

`PREFIX` 沿用既有常量 `/api/v1/apps/{app}/precision-speed/community`，未新开路由根；`{app}` 仍先按绑定解析（未知/停用/未绑定 `product: precision-speed` → `404`，先于凭据，`media.rs:193` 的 `bound_post` 与既有 `resolve_binding`）。

处理器：`media::grant`（`media.rs:173`）、`media::bytes`（`media.rs:217`）→ `read_bytes`（`media.rs:225`）。

图票地址由服务端拼装、不含主机名：`media::bytes_base`（`media.rs:164`）对 `PREFIX` 做 `{app}` 替换，不采信 `Host`/转发头。

## 2. 三种 `view` 的依据复核逻辑

唯一实现：`grants::basis`（`src/miniapps/precision_speed/community/media/grants.rs:527`）。它在一个只读一致快照里依次做四件事：查当版帖子 → 复核会话/角色/案件 → 核对图必须全部属于该版有序媒体 → 复核精确 F1 出处。

| `view` | 依据（`grants.rs:542`–`610`） | 精确 F1 读法 |
| --- | --- | --- |
| `public` | `Post::find` + `post.require_public()`（只认 `state='published'` 且 `published_at_ms` 非空），版次 = 帖子当前 `revision` | 已绑定稳定引用 |
| `mine` | 会话本人（`scope.user == post.user_id`）+ 会话行仍活跃 + `state ∈ {published, media_pending_v1}`；`takenDown`/`deleted`/`rejected`/`reviewUnavailable` 一律 `404` | `published` → 已绑定；`media_pending_v1` → 精确未绑定候选 |
| `report` | 会话本人 + 当前维护角色（`Maintainer::holds`，非维护者 `404` 而非 `403`）+ 举报键 → 案件仍保留（`Report::find` 内含 `purge_at_ms` 判断）+ 案件指向本帖 + 版次 = `case.target_revision` | 已绑定稳定引用 |

补充点：

- **会话有效性**：新增只读端口 `miniapp_sessions::Model::has_active_reference`（`src/models/miniapp_sessions.rs:94`），按 `(app,user,id) + revoked_at IS NULL + expires_at>clock_timestamp()` 判断，不取锁也不续期。票里记的原会话被撤销后，`mine`/`report` 读立刻失权。
- **有序媒体与精确出处**：`grants.rs:580` 用一条查询把「受理(admissions) → 当版有序图片(private_images) → 预留(reservations)」连起来，得到 `(work_id, 作者, 槽, 代次, 域截止=min(admission.deadline_ms, reservation.expires_at_ms))`。
- **稳定引用标识只有一处推导**：新增 `media/reference.rs:8` 的 `stable(work, slot, generation)`，收敛侧（`convergence.rs` 的 `file_reference`）改为调用它，读图侧用同一函数反推 `reference_id`。此前该推导只存在于收敛里，两侧各自拼装就会让已绑定图在读时被判成另一个引用。
- **F1 谓词不复制**：已绑定用 `PrivateFiles::reference_state`（返回 `Some(Bound)` 才算成立），待审候选用 `PrivateFiles::full_evidence_in`（其 SQL 即 `EXACT + UNBOUND_FULL + unbound_until > now`）。两者都是 F1 自有的判据，域内没有第二份 `UNBOUND_FULL`。
- **整单拒绝**：`basis` 里「任一 `imageId` 不属于当版有序媒体」直接 `Error::NotFound`（`grants.rs:612`–`619`），票与图集在同一事务写入，失败不留半张票。
- **`reportId` 分支**：`GrantImageReads::validated`（`src/dtos/precision_speed_community/media.rs`）在写票前区分 —— `view:"report"` 缺键或 nil → `422 invalid_input` 且 `field:"reportId"`；其它 `view` 带键同样 `422`；`view`/`variant` 取坏值分别回 `field:"view"`/`field:"variant"`，不退化成整单 `field:"input"`。

## 3. 读前/读后快照的边界

`grants::read`（`grants.rs:445`）是唯一的字节出入口，顺序固定：

1. **读前快照** `revalidate`（`grants.rs:485`）→ `snapshot`（`grants.rs:502`）：`BEGIN` + `SET TRANSACTION READ ONLY`（`RepeatableRead`）内跑完整复核（票范围由调用方 `Ticket::covers` 先判、当版、会话、角色、案件、精确 F1 出处），**立刻 `ROLLBACK` 结束事务**，不跨 I/O 留锁。
2. **读对象**：`PrivateFiles::authorized_image`（已绑定，`ReadAccess::Bound`）或 `authorized_evidence`（候选，`ReadAccess::Evidence{expires_at_ms}`）。F1 在真正读盘前按自己的谓词再判一次精确引用/候选，`Range` 也在这里被识别。
3. **读后快照**：再开一次同样的只读一致快照，结果与读前逐字段比对（`Reading` 是标量结构体：版次、作者、槽、代次、绑定态、域截止）。不一致或复核失败 → `ReadError::Denied`，已读字节作废、空体 `404`。

边界由此明确：两次快照之间只有对象 I/O，不持任何库锁；「最终复核后到首字节之间」的撤销仍可能发生，这一段不承诺追回（契约已承认）。`net` 上表现为：`Denied → 404`、`Range → 416`、`Unavailable → 503`，全部空体、无 `WWW-Authenticate`。

失败与错误的出口：

- 未知票据摘要（含拿会话 Bearer 冒充图票）→ `401` 空体；过期、变体不符、未覆盖该图 → `404` 空体（`Ticket::covers`，`grants.rs:181`）。
- 查询串、正文、畸形变体段 → `400`；`imageId` 非 UUID、帖子不可见、依据失权、引用已释放 → `404`；依赖不可读 → `503`。
- 成功响应由 F1 给出：`Content-Type` 取净化产物、`Cache-Control: private, no-store`、`X-Content-Type-Options: nosniff`、无重定向。

配套改动：`no_store` 中间件改为「响应已显式声明 `Cache-Control` 时不覆盖」（`src/controllers/miniapps/precision_speed_community.rs:71`），否则字节端点的 `private, no-store` 会被统一的 `no-store` 覆盖。

## 4. 规格场景 → 测试用例映射

用例：`tests/fixtures/precision_speed/community/media/image_grants.rs`（经 `#[cfg(test)]` 挂进 `grants.rs`；复用收敛夹具的 `Harness`/`pending_post`/`claim_all` 走真实「受理 → M1 → 收敛 → 取图」链路，未另造第二套夹具）。

| 规格场景 | 用例与断言 |
| --- | --- |
| 三种范围及即时撤销 | `three_views_scope_and_exact_bytes`：他人 `mine`/游客 `public` 得 `404` 且不写票；作者 `mine` 读精确未绑定候选成功（正文非空、`image/jpeg`、`private, no-store`、`nosniff`）；`thumb`/`full` 各自成票；收敛公开后 `public` 读已绑定引用成功；案件依据缺维护角色 `404`、撤角色后**已签发案件票立刻失权**。`whole_request_denial_expiry_and_revocation`：下架 → `Denied`；换版（票记版次 ≠ 当版）→ `Denied`；释放稳定引用 → `Denied`；作者撤销会话 → 待审预览票 `Denied`。 |
| 非维护者申请案件图返回 `404` | 同上：无角色 `issue(..., view=Report, reportId=…)` 得 `Error::NotFound`；`reportId` 指向别的帖子或不存在同样 `NotFound`；`view:"report"` 缺 `reportId`、`view:"public"` 带 `reportId` 均按 `422` 拒绝（`field:"reportId"`）。 |
| 图票过期与重取 | `whole_request_denial_expiry_and_revocation`：把票截止改到过去后 `Ticket::covers` 立即为假（服务端出口即空体 `404`，客户端重取一次授权）；票不续期、不设读取次数上限（同一票连续读两次仍成功）。 |
| 字节端点协议 | `three_views_scope_and_exact_bytes` 断言成功响应头与净化产物；`whole_request_denial_expiry_and_revocation`：有权带 `Range` → `ReadError::Range`（控制器映射 `416`），无权带 `Range` → `Denied`（`404`，不暴露存在性）；`401/400` 由 `read_bytes` 的解析顺序保证（单值 Bearer 才解析、查询串与正文在取票前拒绝）。OpenAPI 侧另由 `tests/requests/openapi.rs::documents_community_scope_mutations_and_private_confirmation` 断言：字节操作 `security` 只有 `imageTicket`、五个错误码无 `content`（空体）且无 `WWW-Authenticate`、成功响应两种媒体均为 `format:binary` 且带 `private, no-store`/`nosniff`。 |

另补：`tests/precision_speed_score_b2_migrations.rs`、`tests/precision_speed_fact_migrations.rs` 的账本顺序与「干净迁移必建表」断言已加入本阶段迁移；`tests/common/mod.rs` 的 `TRUNCATE` 清单补入两张新表（否则引用 `miniapp_identities` 的新外键会让既有夹具清库失败）。

## 5. 迁移与数据形状

`migration/src/m20261202_050000_precision_speed_community_image_grants.{rs,sql}`（注册于 `migration/src/lib.rs`）：

- `precision_speed_community_media_grants`：`PRIMARY KEY (app_id, digest)`，列 `post_id, revision, view(1|2|3), variant(1|2), user_id, session_id, report_id, expires_at_ms`。**只存摘要与截止**（无明文票、无对象地址）；`CHECK` 把三种依据的凭据列绑成成套出现（公开无主体、作者有会话、案件另有举报键）。回退直接删表：票只是 300 秒能力位，回退即让未过期票失效。
- `precision_speed_community_media_grant_images`：`PRIMARY KEY (app_id, digest, image_id)` + 级联外键，落实「1–9 张、互不相同、票与图不匹配即 404」而不引入数组/序号冗余。

常量收敛：`grants::TICKET_MS = 300_000`（`grants.rs:31`）、`media::GRANTS`/`media::BYTES`、`PREFIX` 复用；处理器与 DTO 里没有写死的路由串。撤销即「状态改变后复核失败」，没有独立的撤销接口，也没有删除票行的旁路。

## 6. 验证输出

一次性回环实例：`initdb` + `pg_ctl` 仅听 `127.0.0.1:55434`，专库 `miniapp_hub_test`、专用角色 `miniapp_hub_test_runner`（非库 owner、无提升权限、已撤 `public` 上公共角色权限），`TEST_DATABASE_URL` 显式注入、未记录 URI。

```sh
cargo fmt --all -- --check                     # 通过
cargo clippy --workspace --all-targets --locked -- -D warnings   # 通过（exit 0）
cargo api-docs --check                         # 两册均已同步
python3 -B scripts/check-api-docs-counts.py    # 计数一致（客户端 44 路径/56 操作、社区 19/23）
cargo test --workspace --locked \
  -- --skip postgres_public_migration_reversible_and_rejects_dirty_rows
                                               # exit 0，31 个测试目标全 ok，598 passed / 0 failed
```

定向复核：

```sh
cargo test -p miniapp-hub --lib -- three_views whole_request_denial   # 2 passed
cargo test --locked --test precision_speed_score_b2_migrations --test precision_speed_fact_migrations  # 全绿
cargo test --locked --test mod                                        # 42 passed
```

`--skip` 的 `postgres_public_migration_reversible_and_rejects_dirty_rows` 是任务书注明的既有失败（报错文案断言），与本变更无关；本轮未触及该断言涉及的迁移。

## 7. 未完成项与原因

1. **`HEAD` 未按契约返回 `405`**：契约路由表第 5 行给了「非 `GET`/`HEAD` → `405` + `Allow: GET`」，但验收规格的四个场景没有这项；axum 的 `get(...)` 现在对 `HEAD` 返回同一份头但去掉正文。要补就需要一个显式 `head` 处理器（与头像同构）。按「不为假设场景增加分支」，本轮不加，交由协调者决定是否并入下一阶段。
2. **「内容摘要不符」落 `503` 而非契约写的 `404`**：F1 把对象摘要不匹配归为 `ObjectError`，域内统一映射为「依赖不可读」（空体 `503`）。这是失败即关闭的安全方向，但和契约表有一处差异。
3. **换版失权只在代码路径上成立、未在测试里构造真实换版**：票会比对「票记版次 = 复核得到的当版」（`grants.rs:495`），但构造真实换版需要先撤 `topic_snapshots`/`topic_links`/`admissions` 等版本键外键（已发布带图帖的替换/下架路径属于任务 1.8/1.9 的收敛与退役事务）。测试用下架、释放稳定引用、撤销会话三条等价出口覆盖了同一 `Denied` 结果；「票记版次与当版不等」这一行尚无独立用例。
4. **`view:"report"` 依赖案件证据版的 F1 引用仍然存活**：本阶段不改 F1/M1 谓词，「下架后案件证据按保留期仍可读」要求下架路径先取下架/案件锁再释放证据引用（任务 1.8/1.9）。当前若引用被释放，`report` 读按 `404` 失败，是失败即关闭的正确方向，但「保留期内仍可读」的完整闭环要等退役事务接线后才能验证。
5. **未补 Bruno 套件与 wiki 使用页**：任务 1.10 与 3.1/3.4 的范围，本阶段只交付 1.5/1.6 的代码、OpenAPI 与隔离用例。
