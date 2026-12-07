# W8 · OpenSpec 主规格路径同步

基线 `dev@409ab97`（含 W1–W7 全部批次；W7「退役旧直传入口」已合入），作业分支 `awsl1414/w8-spec-sync`。

## 结论速览

| 项 | 结果 |
| --- | --- |
| 主规格旧路径（`/me/*` 等）改到 `/platform/*` | 完成，5 个主规格文件共 15 处 |
| `miniapp-private-files` 第 64 行 | 无需改动：W7 已按目标态写好（新入口 + 旧入口退役 404） |
| `miniprogram-demo-crud` 第 43 行 `demo-b` 反例 | 按任务要求保留不动；同文件无其他旧名残留 |
| `docs/wiki/content.md` 旧直传示例 | 改为 `PUT $API/platform/files/$UPLOAD` + 会话 Bearer；同段 grant/file 说明同步纠正 |
| `docs/api/README.md` 平台能力段 | 正文 3 处改到 `/platform/*`，路径表与计数未动 |
| 社区配图契约的旧直传示例 | 4 处改到 `PUT /platform/files/{uploadId}`（含 `uploadUrl` 示例与前缀校验） |
| `make spec-check` | 改前 18 passed / 1 failed，改后完全相同（`miniapp-private-files` 的 2 条 RFC 2119 警告） |
| `check-api-docs-counts.py` | 通过 |

## 1. 改动清单（规格文件:行号 → 旧路径 → 新路径 → 依据）

行号为改动后的行号。依据是 `docs/api/api-design.yaml` 中对应操作的 `operationId`；路径本身取自 `docs/api/openapi.json`。

### `openspec/specs/miniapp-profile-privacy/spec.md`

| 行 | 旧路径 | 新路径 | 依据 |
| --- | --- | --- | --- |
| 11 | `GET/PATCH /me/profile` | `GET/PATCH /platform/profile` | `platform.profile.read`、`platform.profile.patch` |
| 20 | `GET /privacy-notice` | `GET /platform/privacy/notice` | `platform.privacy.readNotice` |
| 20 | `GET/POST /me/privacy-consents` | `GET/POST /platform/privacy/consents` | `platform.privacy.listConsents`、`platform.privacy.grantConsent` |
| 20 | `DELETE /me/privacy-consents/{purpose}` | `DELETE /platform/privacy/consents/{purpose}` | `platform.privacy.withdrawConsent` |
| 29 | `` `GET/DELETE /me/profile-data` `` | `` `GET/DELETE /platform/privacy/data` `` | `platform.privacy.copyData`、`platform.privacy.eraseData` |
| 71 | `GET /me/profile/avatar` | `GET /platform/avatar` | `platform.avatar.read` |

保留未动的两处（反例，非旧路径残留）：

- 第 29 行末「旧 `/me/personal-data` 不挂载」
- 第 43 行场景「不保留旧副本或擦除入口」：请求旧 `/me/personal-data` 的 GET 或 DELETE 返回 404

保留依据：`/api/v1/apps/{app}/me/personal-data` 是真实退役路径，`tests/requests/openapi.rs:692,951` 与 `tests/miniapp_profile_privacy_p1.rs:681` 都在断言它不存在，因此规格必须继续点名旧路径才能表达「不保留别名」。同文件另有已退役入口的写法与此一致（见 `miniapp-private-files:64`）。

行为描述核对（未改语义）：

- 第 5 行「下述路径相对 `/api/v1/apps/{app}`」在新路径下依然成立。
- 第 20 行「未启用应用的 P1 入口返回 404；本人入口要求同应用有效会话」与实现一致：`GET /platform/privacy/notice` 在 `src/controllers/platform/profile_privacy.rs:196` 只有应用解析、无 `sessionBearer`，即声明可匿名读取；其余本人入口带 Bearer。
- 第 29 行 `X-Confirm-Erase: profile-privacy` 与 `src/controllers/platform/profile_privacy.rs:322,333` 的头部声明一致。
- 第 71 行「HEAD 不取图」与 `platform.avatar.head` 是显式导出操作一致（`docs/api/README.md:32` 亦如此叙述）。

### `openspec/specs/miniapp-phone-verification/spec.md`

| 行 | 旧路径 | 新路径 | 依据 |
| --- | --- | --- | --- |
| 11 | `POST /api/v1/apps/{app}/me/phone-verifications` | `POST /api/v1/apps/{app}/platform/phone/verifications` | `platform.phone.verify` |
| 25 | `DELETE /api/v1/apps/{app}/me/phone` | `DELETE /api/v1/apps/{app}/platform/phone` | `platform.phone.unlink` |

### `openspec/specs/miniapp-sessions/spec.md`

| 行 | 旧路径 | 新路径 | 依据 |
| --- | --- | --- | --- |
| 35 | `POST /api/v1/apps/{app}/sessions` | `POST /api/v1/apps/{app}/platform/auth/sessions` | `platform.auth.createSession` |
| 41 | `/me` | `/platform/auth/me` | `platform.auth.readMe` |
| 86 | `/me` | `/platform/auth/me` | 同上 |
| 105 | `GET /api/v1/apps/{app}/me` | `GET /api/v1/apps/{app}/platform/auth/me` | `platform.auth.readMe` |
| 105 | `DELETE /api/v1/apps/{app}/sessions/current` | `DELETE /api/v1/apps/{app}/platform/auth/sessions/current` | `platform.auth.revokeSession` |
| 110 | `GET /me` | `GET /platform/auth/me` | `platform.auth.readMe` |
| 111 | `DELETE /sessions/current` | `DELETE /platform/auth/sessions/current` | `platform.auth.revokeSession` |

### `openspec/specs/wechat-openapi-foundation/spec.md`

| 行 | 旧路径 | 新路径 | 依据 |
| --- | --- | --- | --- |
| 16 | 「原登录、/me 和撤销合同不变」 | 「原登录、`/platform/auth/me` 和撤销合同不变」 | `platform.auth.readMe` |

### `openspec/specs/miniapp-private-files/spec.md`

无需改动。第 64 行已是 W7 交付后的目标态：新入口 `PUT /api/v1/apps/{app}/platform/files/{uploadId}`、先 `uploadGrant` 后 `file` 的有界 multipart、「另需同应用会话 Bearer」，旧 `POST /api/v1/apps/{app}/private-file-uploads/{upload}` 退役返回 404 且不保留别名。与 `src/controllers/platform/private_files.rs:30-33,35-38` 的实现一致。任务清单第 2 条对 W7 的依赖已满足。

### `openspec/specs/miniprogram-demo-crud/spec.md`

无改动。第 43 行 `demo-b` 是任务指定的反例断言，保留；全文再无其他旧名称（`grep -rn "demo-b" openspec/specs/` 只命中该行）。

### `docs/api/README.md`（仅正文，路径表与计数未动）

| 行 | 旧叙述 | 新叙述 | 依据 |
| --- | --- | --- | --- |
| 32 | 「`/me/profile/avatar` 的 HEAD 是显式声明」 | 「`/platform/avatar` 的 HEAD 是显式声明」 | `platform.avatar.head` |
| 73 | 「资料副本与擦除只走 `/me/profile-data`」 | 「资料副本与擦除只走 `/platform/privacy/data`」（旧 `/me/personal-data` 退役叙述保留） | `platform.privacy.copyData`、`platform.privacy.eraseData` |
| 76 | 「上传使用先 grant 后 file 的 multipart，无额外 Bearer；没有通用签发、完成、下载或列表 HTTP」 | 分列 `POST /platform/files`（签发）、`PUT /platform/files/{uploadId}`（上传）、`GET /platform/files/{uploadId}`（读取），上传另需同应用会话 Bearer；「没有通用的完成或列表 HTTP」 | `platform.files.reserve`、`platform.files.upload`、`platform.files.read` |

第 76 行的旧句与本页第 63–64 行的路径表自相矛盾（表里有 `/platform/files` 的 POST 与 `GET/PUT`），并且旧入口 `POST /private-file-uploads/{upload}` 退役后 multipart 已改为需要会话 Bearer（`src/controllers/platform/private_files.rs:37` 的 `security(("sessionBearer" = []))` 与第 50 行的 `authenticate(...)`）。因此按路径变化把它改准。

### `docs/wiki/content.md`

| 行 | 旧叙述 | 新叙述 | 依据 |
| --- | --- | --- | --- |
| 19 | 「当前没有通用签发、封存、下载或列表 HTTP」；「已有授权参数时，按顺序传两段 multipart，不需要另加 Bearer」 | 「当前没有通用的完成或列表 HTTP」；「字节上传走 `PUT /platform/files/{uploadId}`：先 `uploadGrant` 后 `file` 的两段 multipart，除表单凭据外还要带同应用会话 Bearer」 | `platform.files.reserve`、`platform.files.upload`、`platform.files.read` |
| 23–27 | `curl -sSi "$API/private-file-uploads/$UPLOAD"`（POST、无 Bearer） | `curl -sSi -X PUT "$API/platform/files/$UPLOAD"` + `-H "Authorization: Bearer $TOKEN"`，并新增 `TOKEN` 变量行 | `platform.files.upload` |
| 54 | `PATCH /api/v1/apps/{app}/me/profile` | `PATCH /api/v1/apps/{app}/platform/profile` | `platform.profile.patch` |

### `docs/miniapps/precision-speed/community-media-contract.md`

任务清单写的是 `docs/wiki/community-media-contract.md`，仓库中该文件实际位于 `docs/miniapps/precision-speed/community-media-contract.md`（`docs/wiki/` 下没有同名文件）。按任务意图改的是实际文件。

| 行 | 旧叙述 | 新叙述 | 依据 |
| --- | --- | --- | --- |
| 20 | 头像 `GET /me/profile/avatar` | 头像 `GET /platform/avatar` | `platform.avatar.read` |
| 61 | 共用行：`POST /api/v1/apps/{app}/private-file-uploads/{upload}`（应用根），权限「表单凭据」 | 共用行：`PUT /api/v1/apps/{app}/platform/files/{uploadId}`（平台通用入口），权限「表单凭据 + `U`」 | `platform.files.upload` |
| 109 | 响应示例 `uploadUrl: /api/v1/apps/alpha/private-file-uploads/0b1c…` | `uploadUrl: /api/v1/apps/alpha/platform/files/0b1c…` | `precisionSpeed.community.me.images.reserve` 的 `uploadUrl` 与 `platform.files.upload` |
| 338 | 小节标题 `共用：POST /api/v1/apps/{app}/private-file-uploads/{upload}` | `共用：PUT /api/v1/apps/{app}/platform/files/{uploadId}` | `platform.files.upload` |
| 342 | 「不使用会话 Bearer」 | 「除表单凭据外还要带同应用会话 Bearer（`U`）」 | 同上 |
| 345 | 「`uploadUrl` 已含 `{upload}`」 | 「已指向 `/api/v1/apps/{app}/platform/files/{uploadId}`；客户端只校验路径含 `/platform/files/` 这一段前缀」 | 同上 |
| 468 | 「共用 F1 上传入口（应用根）」 | 「共用 F1 上传入口（`/platform/files`，不在社区根下）」 | 同上 |

## 2. 定向验收

### 2.1 零命中检查

```sh
grep -rn "/me/profile\|/me/privacy\|/me/profile-data\|/me/profile/avatar" openspec/specs/
```

结果：零命中。全文 `/me/` 仅剩以下三类，均非旧平台路径残留：

| 位置 | 内容 | 判定 |
| --- | --- | --- |
| `miniapp-profile-privacy/spec.md:29,43` | 旧 `/me/personal-data` | 反例：退役路径断言 404，规格必须点名 |
| `precision-speed-api/spec.md:66,101,146`；`precision-speed-result-reporting/spec.md:40,87,97`；`precision-speed-community/spec.md:154,202` | `/me/results/*`、`/me/context`、`/me/images/{imageId}` | 模块内当前用户资源，正确：设计文件明示「`/me` 只作为模块内的当前用户资源出现，不出现在应用根」，这些路径在生成物中是 `/precision-speed/me/results/*`、`/precision-speed/community/me/*` |
| `precision-speed-result-reporting/spec.md:135` | 旧 `/me/results/reporting` | 反例：用户开关接口已删除、返回 404 的断言 |
| `miniapp-subscriptions/spec.md:11` | `PUT /api/v1/apps/{app}/me/subscription-intents/{intent}` | **实质冲突**，见第 3.1 节，未改 |

### 2.2 路径可在生成物中找到

对改动涉及的 6 个规格做了路径 token 抽取与 `openapi.json` 比对（`/api/v1/apps/{app}` 前缀归一化后逐条比对路径模板）：全部命中，未命中的只有两类——上表的退役路径反例，以及 `miniapp-subscriptions` 那条未注册路由。`/webhooks/wechat/apps/{app}` 在 `openapi-service.json` 中，属服务间册。

## 3. 发现的实质冲突（只报告，未自行裁决）

### 3.1 `miniapp-subscriptions` 规格描述的入口不存在，且在禁止的应用根 `/me`

- 规格：`openspec/specs/miniapp-subscriptions/spec.md:11` 的 `PUT /api/v1/apps/{app}/me/subscription-intents/{intent}`。
- 事实：`docs/api/api-design.yaml` 与两册生成物都没有任何 subscriptions 路由（`grep -n subscription docs/api/api-design.yaml` 零命中）；`src/` 也无对应 handler。
- 规划态与规格冲突：`docs/api/api-design.yaml:9` 的顶层说明与 `docs/platform-capability-roadmap.md:35,140` 把订阅消息登记为「规划」，预留命名空间 `/platform/subscriptions`，不注册路由；`docs/api/README.md:77` 亦称「S1/S2 订阅尚未正式接线」。也就是说，若将来落地，路径不会是应用根 `/me/...`——设计已冻结「`/me` 不出现在应用根」。
- 未改原因：目标路径在设计文件里没有操作定义，改成任何具体形态都等于替设计做裁决（`/platform/subscriptions` 只到命名空间粒度，看不出是把意向挂成 `/subscriptions/intents/{intent}` 还是其他资源形态）。需要先在设计文件里定这条操作，再同步本规格。
- 建议归属：由协调者在 `api-design.yaml` 定稿后，作为同批规格同步处理；若订阅在可预见期内不落地，则应把本规格退回变更提案，不留在主规格描述未注册的入口。

### 3.2 Bruno `files` 套件与其夹具示例仍按退役的 POST 直传入口写

- 用例：`tests/bruno/platform/private_files/*.bru` 全部是 `post { ... auth: none }`，指向 `{{validUrl}}` 等变量。
- 夹具：`examples/bruno_private_files.rs:86` 用 `Request::post(&sealed.upload_url)` 做封存前置；变量就是 `files.issue(...)` 返回的 `upload_url`。
- 现状矛盾：`src/controllers/platform/private_files.rs:29-33` 只挂 `get(read).put(upload)`，POST 该路径会得 405；`platform.files.upload` 还要求 `sessionBearer`。因此该套件的夹具前置和全部用例都按已退役的入口假设编写。
- 影响：`docs/wiki/content.md:29` 建议用 `python3 tests/bruno/run.py files` 做离线验证，这条建议当前不可信。
- 运行验证未完成：本机 `TEST_DATABASE_URL` 未设置（`tests/common/db.rs:19` 的护栏要求显式提供带端口的回环测试库），`files` 与作为对照的 `auth` 套件都在夹具准备阶段以同一形态失败（`夹具、报告或清理失败`，`target/bruno/files-summary.json` 记 `incomplete:["files"]`），因此无法区分「环境缺失」与「POST 方法不匹配」；上面是静态证据，不是运行结论。
- 归属：`tests/**` 与 `examples/**` 不在本次可写范围，未改。

### 3.3 `docs/wiki/content.md` 的「社区未接入」与社区配图实现不一致

- 文档：`docs/wiki/content.md:62` 称 M1 图片审核「已接入本人头像，社区未接入」。
- 实现：`src/miniapps/precision_speed/community/media/claim.rs`、`convergence.rs` 已存在认领与收敛逻辑（`media_pending_v1` 状态机、`converge_in`），生成物里也有 `precisionSpeed.community.me.images.*` 与 `precisionSpeed.community.images.read`。`openspec/specs/precision-speed-community/spec.md:297-333` 已把配图待审版与全组收敛写成交付行为。
- 未改原因：这是能力状态描述，不是路径叙述；按任务约束不顺手改行为描述。需要阶段负责人确认社区 M1 是否已达可对外叙述的交付状态，再决定改文档还是补验收。

## 4. 遗留的旧路径叙述（不在本次可写范围）

以下文件仍叙述旧路径，属后续对账范围；本次未动，列出以便排期。

| 文件 | 命中数 | 典型内容 |
| --- | --- | --- |
| `docs/wiki/privacy.md` | 17 行 | `$API/me/profile-data`（5 处）、`/me/privacy-consents*`（6 处）、`/me/profile/avatar-uploads` 与 `/{id}/completion`、`$API/me/profile/avatar`、`$API/privacy-notice`、`/me/phone-verifications`、`DELETE /me/phone` |
| `docs/miniapps/precision-speed/api-integration-audit.md` | 8 行（第 71 行已是新路径） | 第 24、25、60、61、62、96 行的平台能力与头像路径表仍写 `/me/*`；第 71 行已是 `PUT /platform/files/{uploadId}` |
| `docs/miniapp-platform-roadmap.md` | 第 33 行 | 资料副本与擦除路径仍写 `/me/profile-data` |
| `docs/archive/precision-speed/remaining-scenarios.md` | — | 归档批次计划，无旧路径引用，建议不改 |

`docs/wiki/privacy.md` 是工程规则要求的「使用页」，且是本仓库唯一写有头像上传、隐私同意、副本擦除操作步骤的页面——`docs/api/README.md:73` 与 `docs/wiki/content.md` 都链接到它。它整页停在旧路径，意味着当前面向运维与接入方的可执行步骤会请求不存在的路由。这一条比本次修的规格影响更直接，建议作为下一阶段的第一优先级。

## 5. 验证

```sh
timeout 120 make spec-check
timeout 120 python3 -B scripts/check-api-docs-counts.py
```

| 检查 | 改前（`dev@409ab97`） | 改后 |
| --- | --- | --- |
| `make spec-check` | 18 passed / 1 failed（19 items） | 18 passed / 1 failed，同为 `spec/miniapp-private-files` 的两条 RFC 2119 警告 |
| `check-api-docs-counts.py` | 通过 | 通过（「API 文档的路径与操作计数与生成物一致」） |

`miniapp-private-files` 的失败断言与本次改动无关，且改前改后文本相同（我只在其规格里核对现状，没有编辑该文件）：

- `requirements[2]`「不可猜测标识不等于匿名授权」缺 SHALL/MUST
- `requirements[4]`「用途绑定的通用字节上传入口」缺 SHALL/MUST

两条都是「要求标题里没有 RFC 2119 关键词」的措辞警告，与路径无关。若要消掉，是在这两段正文补 SHALL/MUST 的措辞改动，属独立的小修，未纳入本次路径同步。

## 6. 提交

分支 `awsl1414/w8-spec-sync`，改动文件 7 个：4 个主规格、`docs/api/README.md`、`docs/wiki/content.md`、`docs/miniapps/precision-speed/community-media-contract.md`。未触碰 `docs/api/api-design.yaml`、`src/**`、`tests/**` 与主工作树。

`report/report.md` 按交付要求重写为本阶段报告，原 W5 报告仍在版本库里（`dev@409ab97:report/report.md`），需要时可直接取回。
