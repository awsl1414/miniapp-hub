# W2b · 平台下移与能力发现（W2 批次 2）实施报告

分支 `awsl1414/w2b-platform-move`，基线 `dev` @ `99e1411`；提交主题 `feat: 平台能力下移 /platform 并新增能力发现`（SHA 见交付回执，报告随该提交一起入库）。

## 一、结论速览

| 任务 | 状态 | 说明 |
| --- | --- | --- |
| 2.1 平台路由迁到 `/platform/**` | 完成 | `auth`/`profile`/`privacy`/`phone`/`avatar` 全部落位，`/me` 不再出现在应用根 |
| 2.2 分组与命名 | 完成 | 6 个 `platform-*` 分组、点号 `operationId`、逐操作 `security` |
| 2.3 私有文件三步 | 完成（**会话绑定**，非匿名） | 见第三节偏差说明 |
| 2.4 头像完成改 PUT | 完成 | `PUT /platform/avatar/uploads/{uploadId}`，且该端点现在直接收字节 |
| 2.5 能力发现 | 完成 | `GET /platform/capabilities` 复用启动 `Assembly` |
| 2.6 退役旧路径 | 部分 | `/me`、`/sessions`、`/privacy-notice` 已 404；`/private-file-uploads/{upload}` 保留（社区配图仍依赖，随 3.2 退役） |
| 2.7 验收 | 部分 | `platform-*` 分组差异归零；运行期验收被测试库环境挡住（第四节） |

## 二、实现要点

- **路由落位**：`src/controllers/platform/{miniapp_sessions,profile_privacy,profile_privacy/avatar_http,private_files}.rs` 的路径常量与 `#[utoipa::path]` 同步改到 `/api/v1/apps/{app}/platform/**`。旧路径不再注册，因此返回 `404` 且没有别名或重定向。
- **分组 = 门**：`src/openapi.rs` 用 6 个 `platform-*` 分组替换原来的单一 `platform` 分组，描述逐字对齐 `api-design.yaml`；`operationId` 改点号命名空间（`platform.auth.readMe`、`platform.profile.patch` 等）。
- **能力发现**：新增 `src/controllers/platform/capabilities.rs`。启动时 `App::before_run` 用**同一份** `ValidatedPlatform.enabled` 的 `Assembly` 构造 `Catalog`，装配成功后才写入 `shared_store`；请求期只查表，不重新推导依赖。响应形状 `{app, product, capabilities, modules}`，`capabilities` 取分组 `x-gate` 符号（`profile_privacy`、`phone_verification`、`profile_avatar`、`private_files`），`modules` 取 URL 第一段。停用与未登记同形 `404`。
- **私有文件三步**：`POST /platform/files` 预留 → `PUT /platform/files/{uploadId}` 上传 → `GET /platform/files/{uploadId}` 读取。
  - `uploadId` 由 `Uuid::new_v4()`（getrandom）生成，不可枚举；跨应用与跨会话一律 `404`。
  - 上传一步完成暂存、净化与封存，读取只返回重新编码的 JPEG/PNG（`private, no-store` + `nosniff`），不暴露存储路径或对象键。
  - `GET` 只查「已封存代次 + 未绑定截止」，可读性与跨应用判定仍由存储层 `variant_record` 的读取规则重新校验。
- **头像**：`POST /platform/avatar/uploads` 返回的 `uploadUrl` 改指 `PUT /platform/avatar/uploads/{uploadId}`；该 `PUT` 直接接收 `uploadGrant` + `file` 的 multipart，暂存后封存并送审。已封存的重放返回原回执，不重写代次。
- **日志**：沿用 W2 批次 1 的 `LogDomain::PLATFORM` 与既有 `app_assembled`/`capability_skipped`/`capability_disabled` 事件；本批未新增事件名。

## 三、与设计的偏差（已按协调者裁决落地）

设计（`design.md` 决策 9 与 `api-design.yaml`）原本要求私有文件三步**全部匿名**，`uploadId` 即授权。现有存储层无法表达匿名槽位：

- `migration/src/m20261129_065352_miniapp_private_files.rs`：`user_id`、`session_id` 都是 `NOT NULL`，`user_id` 还有 `FOREIGN KEY (app_id, user_id) REFERENCES miniapp_identities(app_id, id)`，且 `staged`/`sealed`/`lease` 的复合外键把 `user_id` 当作键的一部分。
- `src/platform/storage/sealing.rs`：暂存、封存、完成、回收的每次状态转换都调用 `lock_live_session`（156/217/250/298/390/436/469 行）。

因此本批按会话绑定交付：三条操作声明 `security: sessionBearer`，并在 `api-design.yaml` 的 `platform-files` 分组描述里写明「当前受限于存储层的会话绑定，匿名上传是后续批次的目标态」。`design.md` 决策 9 下新增「实施偏差」小节记录原因与改造范围，`tasks.md` 新增 2.8（私有文件匿名化）作为后续批次任务。

槽位用途列是 1..=3 的闭集，本批不能改 schema，通用文件复用未被使用的用途 3（`Purpose::Feedback`）；独立用途需与匿名化那批的迁移一起加。

副作用（已在规格中写明）：封存未绑定代次仍按既有规则最多保留 60 分钟，到期由回收任务回收，所以三步当前是**临时存取**通道。

另外两处顺带修正，均因 2.6 退役路径而起：

- `src/platform/users/avatar.rs` 的 `readPath` 原来硬编码 `/api/v1/apps/{key}/me/profile/avatar`，路由一迁就会指向 404，改为 `/api/v1/apps/{key}/platform/avatar`。
- `src/platform/storage/mod.rs` 把 `Upload` 提升为 `pub(crate)`，让控制器能按会话直接暂存字节（原生 `stage` 需要该类型才能构造请求）。

## 四、验证结果

| 命令 | 结果 | 耗时 |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 通过 | 0.75s |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 通过 | 0.24s（缓存） |
| `cargo api-docs --check` | 通过（两个册均已同步） | 13.56s |
| `make openapi-target` | 退出码 0；**`platform-*` 差异为零** | 0.79s |
| `cargo test --workspace --locked` | **279 通过，130 失败，7 忽略** | 4.44s（不含编译） |
| `cargo test --locked --test mod openapi` | 17 通过，0 失败 | 0.06s |

### `cargo test` 的 130 个失败全部是测试库环境限制，不是本批改动

逐条核对失败输出（`/tmp/testout.txt`）后确认：130 个失败**无一例外**都停在

```text
必须显式提供 TEST_DATABASE_URL：带端口和密码的回环 PostgreSQL，库名 miniapp_hub_test，角色 miniapp_hub_test_runner，
不得带查询参数、片段或 PG* 环境变量
```

原因是本机 `.env` 的 `TEST_DATABASE_URL` 指向 `192.168.255.*`，而 `tests/common/db.rs:59` 只接受 `127.0.0.1` / `[::1]`，
并在连接后再核对 `inet_server_addr()`/`inet_client_addr()` 均为回环（`tests/common/db.rs:23-24`）。
专库不满足护栏，DB 类用例按设计明确失败而非忽略，因此这里报「未跑通」，不写成通过。

### 定向验收逐条

| 验收项 | 证据 |
| --- | --- |
| `platform-*` 分组不再报差异 | `make openapi-target` 退出码 0，stderr 无 `platform` 行 |
| 旧 `/me`、`/sessions`、`/privacy-notice` 返回 404 | 新增 `retired_app_root_paths_are_gone_without_redirects`（通过），断言 404 且无 `Location` |
| 新路径确实登记 | 同一用例对照 `App::routes`：`/platform/auth/me`、`/platform/auth/sessions`、`/platform/privacy/notice` 均在册 |
| 私有文件三步的形状与授权 | 新增 `documents_private_files_as_three_session_bound_steps`（通过）：三条均 `sessionBearer`、`PUT` 收 `application/octet-stream`、`GET` 返回 `image/jpeg`、`FileReservation` 必填三字段 |
| 能力发现为匿名、按应用 | 新增 `documents_capabilities_as_anonymous_app_scoped_discovery`（通过）：无 `security`、`Capabilities` 必填 `app`/`capabilities`/`modules`、`product` 可为 `null` |
| 三步运行期链路、跨应用 404、关域后 capabilities 仍 200 | **未验证**：这三项都需要真实装配 + 专库，被上一节的护栏挡住 |

## 五、仍未完成（移交后续批次）

1. **私有文件匿名化**（`tasks.md` 2.8）：去掉 `user_id`/`session_id` 绑定、在 `lock_live_session` 之外增加无会话授权分支、给存储层增加「按槽读已封存代次」的公开入口，然后把三步改回 `security: []`。
2. **`/private-file-uploads/{upload}` 退役**：社区配图的 `uploadUrl` 由 `PrivateFiles::form()` 生成，仍指向该路径；社区配图改成资源生命周期路径（3.2）后一并删除。
3. **运行期验收**：三步主链路、跨应用 `404`、关域后 `GET /platform/capabilities` 仍 `200` 且内容随装配变化——需要可用的回环专库，建议与 W5 的 Bruno 实测一批做。
4. **文档与计数**：`make openapi-check` 仍红——`scripts/check-api-docs-counts.py` 报 `docs/api/README.md` 声明 48 路径 / 64 操作，生成物为 51 路径 / 68 操作；`scripts/check-api-design.py` 仍报 W3（`precision-speed*`）与 W4（`demo-b`）的既有差异，以及保留中的 `uploadPrivateFile`。这些属 5.4 与后续批次。
5. **`docs/wiki/` 使用页**：私有文件与头像的操作步骤需要随新路径更新（不在本批可写路径内）。
6. **平台写操作的幂等语义**：`createSession`、`profile.patch`、`privacy.grantConsent`、`phone.verify`、`avatar.reserveUpload`、`files.reserve` 的 `Idempotency-Key` 声明已按协调者裁决从设计与注解中移除——平台侧从未实现重放/`409 idempotency_conflict`，声明了却做不到就是假契约。实现幂等属后续能力，不是本批遗漏。

## 六、变更文件

- 控制器：`src/controllers/platform/{capabilities.rs,miniapp_sessions.rs,profile_privacy.rs,private_files.rs,private_files/form.rs,profile_privacy/avatar_http.rs,mod.rs}`
- 装配与契约：`src/app.rs`、`src/openapi.rs`、`src/dtos/common.rs`
- 存储可见性与路径修正：`src/platform/storage/mod.rs`、`src/platform/users/avatar.rs`
- 设计与规格：`docs/api/api-design.yaml`（三条 `security`、`platform-files` 描述、头像 `uploadUrl` 说明、`completeUpload` 请求体、`files.read` 200 内容、去掉 6 处 `Idempotency-Key`）、`docs/api/openapi.json`、`docs/api/openapi-service.json`、`openspec/specs/miniapp-private-files/spec.md`、变更内的 `design.md`/`tasks.md`
- 测试：`tests/requests/openapi.rs`、`tests/fixtures/miniapp_media_safety_m1/avatar.rs` 以及随路径迁移同步的 `tests/**`
