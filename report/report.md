# W8b · 剩余文档路径同步与规格警告

基线 `dev@4a50340`（含 W1–W8 全部批次），作业分支 `awsl1414/w8b-docs`，worktree 内作业，未触碰主工作树。

## 结论速览

| 项 | 结果 |
| --- | --- |
| `docs/wiki/privacy.md` 旧 `/me/*` | 19 处改到 `/platform/*`；另改 1 处 `$API/privacy-notice`；头像流程从「预留 + 直传 + 单独 completion」收成「预留 + 一次 `PUT`」 |
| `docs/miniapps/precision-speed/api-integration-audit.md` | 任务列出的第 24、25、60、61、62、96 行全改；同表第 23、59 行的会话路径也已失效，一并改准（见第 2 节） |
| `docs/miniapp-platform-roadmap.md:33` | `/me/profile-data` → `/platform/privacy/data`，反例 `/me/personal-data` 保留 |
| `miniapp-private-files` 两条 RFC 2119 警告 | 在需求正文补英文 `SHALL`，未改需求标题 |
| `make spec-check` | 改前 18 passed / 1 failed（19 items），改后 **19 passed / 0 failed** |
| `check-api-docs-counts.py` / `check-api-design.py` | 两次都通过，计数与设计核对仍归零 |

## 1. `docs/wiki/privacy.md`

`$API` 仍是 `http://127.0.0.1:5150/api/v1/apps/example`，未改。改动按出现顺序，行号为改后行号。

| 行 | 旧 | 新 | 依据 |
| --- | --- | --- | --- |
| 24 | `$API/privacy-notice` | `$API/platform/privacy/notice` | `NOTICE_PATH`（`profile_privacy.rs:36`）、`platform.privacy.readNotice` |
| 25、27 | `$API/me/privacy-consents` | `$API/platform/privacy/consents` | `CONSENTS_PATH`（`:38`）、`platform.privacy.listConsents` / `grantConsent` |
| 30、32 | `$API/me/profile` | `$API/platform/profile` | `PROFILE_PATH`（`:37`）、`platform.profile.read` / `patch` |
| 35 | `.../me/privacy-consents/nickname` | `.../platform/privacy/consents/nickname` | `PURPOSE_PATH`（`:39`）、`platform.privacy.withdrawConsent` |
| 37、45、47 | `$API/me/profile-data` | `$API/platform/privacy/data` | `DATA_PATH`（`:40`）、`platform.privacy.copyData` / `eraseData` |
| 40 | 正文「副本和擦除请使用 `/me/profile-data`」 | `/platform/privacy/data` | 同上 |
| 79 | `$API/me/privacy-consents` | `$API/platform/privacy/consents` | 同第 25 行 |
| 81 | `$API/me/profile` | `$API/platform/profile` | 同第 30 行 |
| 84 | `$API/me/profile/avatar-uploads` | `$API/platform/avatar/uploads` | `RESERVE_PATH`（`avatar_http/avatar_http.rs:14`）、`platform.avatar.reserveUpload` |
| 87-89 | 第二次 curl 走默认 `POST`、无 Bearer | `-X PUT` 并带 `Authorization: Bearer` | `COMPLETE_PATH`（`:15`）、`platform.avatar.completeUpload` 只注册 `put`，且 handler 内 `authenticate(...)` 要求同应用会话 |
| 90-91（删除） | `ID=$(...)` + `POST $API/me/profile/avatar-uploads/$ID/completion` | 删除：`uploadUrl` 即完成端点，一次 `PUT` 同时暂存、净化封存并送审 | `avatar_http.rs:60-67` 把 `uploadUrl` 拼成 `/api/v1/apps/{key}/platform/avatar/uploads/{id}`，注释「字节直接提交到本组的完成端点」 |
| 94 | 「预留为 `201`，F1 上传为 `204`；完成为 `202`」 | 「预留为 `201`；随后向返回的 `uploadUrl` 发一次 `PUT`，直接返回 `202`」 | 同上；Bruno `post-avatar-upload.bru` 断言该 `PUT` 为 `202` |
| 97 | `DELETE /me/profile/avatar`、`DELETE /me/privacy-consents/avatar` | `DELETE /platform/avatar`、`DELETE /platform/privacy/consents/avatar` | `AVATAR_PATH`（`:16`）、`platform.avatar.delete` |
| 132 | `POST /api/v1/apps/example/me/phone-verifications` | `POST /api/v1/apps/example/platform/phone/verifications` | `VERIFY_PHONE_PATH`（`:42`）、`platform.phone.verify` |
| 140 | `GET /me/profile-data`、`DELETE /me/phone`、`DELETE /me/privacy-consents/phone` | `GET /platform/privacy/data`、`DELETE /platform/phone`、`DELETE /platform/privacy/consents/phone` | `PHONE_PATH`（`:43`）、`platform.phone.unlink` |

改后核对过的实现细节（每段 curl 的路径、方法、头逐条对过 handler 与 `openapi.json`）：

- `/platform/privacy/notice` 只有应用解析、无 `sessionBearer`，示例不带 Bearer 正确；其余本人入口都要 Bearer，示例都带。
- `POST /platform/avatar/uploads` 只接受单个 `application/json`（不接受媒体类型参数、不接受查询键），示例的 `-H 'Content-Type: application/json'` 与之一致。
- `PUT /platform/avatar/uploads/{uploadId}` 是 multipart、先 `uploadGrant` 后 `file`，除表单凭据外还要同应用会话 Bearer（`avatar_http.rs:92`），所以第二次 curl 补了 `Authorization` 头。
- `DELETE /platform/privacy/data` 仍需 `X-Confirm-Erase: profile-privacy`，示例未动。
- 三个 `sh` 代码块都用 `bash -n` 做了语法检查；块 3 依赖块 1 的 `API`/`TOKEN`，与改前一致。

未做真机/真实服务验证：跑通需要隔离 PostgreSQL、微信凭据与私有盘。可执行性的依据是 `docs/api/openapi.json`、`docs/api/api-design.yaml`（`1232` 行明确 reserve 返回的地址是 `PUT /platform/avatar/uploads/{uploadId}` 的表单上传），以及 Bruno 用例 `tests/bruno/platform/profile_privacy/post-avatar-reserve.bru`（`POST /platform/avatar/uploads` → `201`）与 `post-avatar-upload.bru`（`PUT {{avatarUploadPath}}` → `202`）。这两条用例用的正是本页示例的同一 URL 与同一方法。

## 2. `docs/miniapps/precision-speed/api-integration-audit.md`

| 行 | 旧 | 新 |
| --- | --- | --- |
| 24 | `GET /privacy-notice`、`GET/PATCH /me/profile`、`GET/POST /me/privacy-consents`、`DELETE /me/privacy-consents/{purpose}`、`GET/DELETE /me/profile-data`、`POST /me/phone-verifications`、`DELETE /me/phone` | 同序改到 `/platform/privacy/notice`、`/platform/profile`、`/platform/privacy/consents`、`/platform/privacy/consents/{purpose}`、`/platform/privacy/data`、`/platform/phone/verifications`、`/platform/phone` |
| 25 | `POST /me/profile/avatar-uploads`、`POST /me/profile/avatar-uploads/{id}/completion`、`GET/DELETE/HEAD /me/profile/avatar` | `POST /platform/avatar/uploads`、`PUT /platform/avatar/uploads/{uploadId}`、`GET/DELETE/HEAD /platform/avatar` |
| 60 | 同第 24 行的资料与隐私组 | 同第 24 行 |
| 61 | `POST /me/phone-verifications`、`DELETE /me/phone` | `POST /platform/phone/verifications`、`DELETE /platform/phone` |
| 62 | 同第 25 行的头像组 | 同第 25 行 |
| 96 | `**成立。** /me/profile-data` | `**成立。** /platform/privacy/data` |

计数（「19 路径 / 24 操作」「19 条路径、24 个操作」「16 个受控操作」等）一字未动。

`HEAD /platform/avatar` 保留：`platform.avatar.head` 仍是导出操作，只是固定返回 `405`（`avatar_http.rs:112-121`、`openapi.json` 的 `head` 项），所以「`GET/DELETE/HEAD`」这种路径枚举写法继续成立。

### 超出任务列举行、但属同一失效的三处，已一并改准

这三处与任务列出的行在同一张表、同一类缺陷（叙述 Hub 后端现役路径），留着会让表格声称存在已 404 的路由：

| 行 | 旧 | 新 | 依据 |
| --- | --- | --- | --- |
| 23 | `POST /sessions`、`GET /me`、`DELETE /sessions/current` | `POST /platform/auth/sessions`、`GET /platform/auth/me`、`DELETE /platform/auth/sessions/current` | `miniapp_sessions.rs:22-24`；W8 已按同值同步 `miniapp-sessions` 主规格 |
| 59 | 同上（第二张表的「登录、当前用户、会话撤销」行） | 同上 | 同上 |
| 24、25、23、59 的源码锚点 | `profile_privacy.rs:34-41 / #L34`、`#L48`、`avatar_http.rs:10-13 / #L10`、`miniapp_sessions.rs:21-29 / #L21`、`:21 / #L21` | `36-43 / #L36`、`#L50`、`14-16 / #L14`、`22-24 / #L22`、`:22 / #L22` | 常量块随 `/platform` 前缀加长后整体下移；改后链接指向的正是新路径常量与 `routes()` 装配 |

`GET /me` 只出现在第 23、59 行；`/me/*` 带斜杠的旧路径只在任务列出的那些行。任务给的验收 grep 里 `/me/sessions` 在仓库中并不存在（会话路径是 `GET /me` 与 `/sessions/current`），故按上述实际路径处理。

### 保留未改的三处（逐条说明）

| 位置 | 内容 | 保留理由 |
| --- | --- | --- |
| 第 3 行 | 基线说明里「`3de04f2` 资料副本与擦除迁到 `/me/profile-data`」 | 这是对某个历史提交主题的转述（该提交当时的落点就是 `/me/profile-data`，后来才由 W2 迁到 `/platform/privacy/data`）。改成新路径会篡改历史事实，因此保留。这一行是本文件里唯一还带 `/me/profile-data` 字样的地方。 |
| 第 115 行 | 「`:67-68` 用 Bearer 调用 `/me` 与 `/sessions/current`」，描述小程序仓 `transport.ts` | 描述的是**小程序仓**当前仍调用的路径，小程序尚未迁到 `/platform/auth/*`；写新路径反而与事实不符。属另一仓的待改项，不在本工位范围。 |
| 第 65、66、67 行 | `GET .../me/posts`、`GET .../me/context` | 社区的真实现役路径是 `/precision-speed/community/me/posts`、`/precision-speed/community/me/context`，这里是省略前缀的写法，不是旧平台路径。 |

## 3. `docs/miniapp-platform-roadmap.md`

第 33 行：`` `/me/profile-data` `` → `` `/platform/privacy/data` ``；同行反例「旧 `/me/personal-data` GET/DELETE 均 404 无重定向」保留，确认头、`no-store`、204 空 body 等行为描述未动。

## 4. `openspec/specs/miniapp-private-files/spec.md` 的两条 RFC 2119 警告

改前：

```text
✗ spec/miniapp-private-files
  ⚠ [WARNING] requirements[2]: Requirement "不可猜测标识不等于匿名授权" should contain SHALL or MUST (RFC 2119 best practice for English specs)
  ⚠ [WARNING] requirements[4]: Requirement "用途绑定的通用字节上传入口" should contain SHALL or MUST (RFC 2119 best practice for English specs)
Totals: 18 passed, 1 failed (19 items)
```

### 依据：`openspec/config.yaml` 原文

```yaml
context: |
  Language: zh-CN
  All artifacts must be written in zh-CN.
  Keep OpenSpec structural headings and SHALL/MUST keywords in English.
```

项目约定不是「正文用中文『必须/应』」，而是正文用中文、**规范关键词保留英文 `SHALL`/`MUST`**。所以这不是检查器与项目约定不匹配，改 `Makefile` 的 `spec-check` 或加豁免都违反约定。

### 依据：其余 18 个通过的主规格的实际写法

其余 18 个规格全部在需求**正文**里用英文 `SHALL`/`MUST`，标题一律是中文短语，例如：

- `miniapp-profile-privacy:20`「平台 SHALL 通过 GET /platform/privacy/notice 提供…」
- `miniapp-profile-privacy:11`「GET/PATCH /platform/profile SHALL 按应用和主体隔离。」
- `miniapp-sessions:35`「`POST /api/v1/apps/{app}/platform/auth/sessions` MUST 接受 …」

即「中文正文 + 英文 SHALL/MUST」就是本仓库的现行写法，两条警告是真缺关键词，不是检查器误报。另外按任务要求，没有把标题改成「…SHALL…」。

### 改动（只动正文，标题未动）

`requirements[2]`（标题「不可猜测标识不等于匿名授权」）：

- 旧：「三步的授权前提是「会话 + 应用归属 + 槽位归属」三者同时成立；」
- 新：「三步 SHALL 同时要求「会话 + 应用归属 + 槽位归属」三者成立；」

`requirements[4]`（标题「用途绑定的通用字节上传入口」）：

- 旧：「私有文件的字节上传由 `PUT …/platform/files/{uploadId}` 承担：」
- 新：「私有文件的字节上传 SHALL 由 `PUT …/platform/files/{uploadId}` 承担：」
- 旧：「旧的 `POST …/private-file-uploads/{upload}` 已退役并返回 `404`，」
- 新：「旧的 `POST …/private-file-uploads/{upload}` 已退役，SHALL 返回 `404`，」

行为描述未变：规格本来就要求三步同时满足会话、应用、槽位归属，旧入口本来就返回 `404`，这两处只是把已有的规范性陈述写成 `SHALL`。改后该文件两条警告消失，其余需求与场景一字未动。

## 5. 验证

```sh
timeout 120 make spec-check 2>&1 | tail -12
timeout 120 python3 -B scripts/check-api-docs-counts.py 2>&1 | tail -3
timeout 120 python3 -B scripts/check-api-design.py 2>&1 | tail -3
```

| 检查 | 改前 | 改后 |
| --- | --- | --- |
| `make spec-check` | 18 passed / 1 failed（19 items） | **19 passed / 0 failed**（19 items） |
| `check-api-docs-counts.py` | 通过（「API 文档的路径与操作计数与生成物一致。」） | 通过，末行同样是「README 路径表覆盖客户端册全部 49 条路径」「API 文档的路径与操作计数与生成物一致。」 |
| `check-api-design.py` | 通过（66 个操作） | 通过（「API 设计与生成物一致（66 个操作）。」） |

定向验收 grep：

```sh
grep -rn "/me/profile\|/me/privacy\|/me/profile-data\|/me/phone\|/me/sessions" \
  docs/wiki/privacy.md docs/miniapps/precision-speed/api-integration-audit.md docs/miniapp-platform-roadmap.md
```

改后只在 `api-integration-audit.md:3` 命中一次，即上文第 2 节说明的历史提交转述；改前该 grep 命中 `privacy.md` 16 行、`api-integration-audit.md` 7 行、`miniapp-platform-roadmap.md` 1 行。`docs/wiki/` 与 `docs/miniapps/` 下已无其它文件写 `$API/me/*`、`$BASE/me/*` 或 `/api/v1/apps/{app}/me/*`。

## 6. 提交

分支 `awsl1414/w8b-docs`，改动 4 个文件、加上本报告：`docs/wiki/privacy.md`、`docs/miniapps/precision-speed/api-integration-audit.md`、`docs/miniapp-platform-roadmap.md`、`openspec/specs/miniapp-private-files/spec.md`。未触碰 `docs/api/api-design.yaml`、`docs/api/README.md`、`src/**`、`tests/**` 与主工作树。

`report/report.md` 按交付要求重写为本阶段报告；W8 阶段的报告仍在版本库里（`dev@4a50340:report/report.md`），需要时可直接取回。

## 7. 未处理项（只报告，未改）

- `docs/miniapps/precision-speed/api-integration-audit.md` 的基线仍是 `dev@61850c5`（小程序 `dev@6865ea3`），已明显落后于 `dev@4a50340`。更新基线需要重新核对全表，超出「只改路径」的范围。
- 同一文件第 79 行把 `PUT /precision-speed/me/results/{resultId}` 简写成 `PUT /me/results/{resultId}`。该路径本身现役（`openapi.json` 有 `/api/v1/apps/{app}/precision-speed/me/results/{resultId}` 的 `put`），只是省略了 `/precision-speed` 前缀，与本工位处理的「应用根 `/me` 已退役」不是同一件事，未动。
- `docs/wiki/content.md:19` 说字节上传「先 `uploadGrant` 后 `file` 的两段 multipart」并已改成 `PUT /platform/files/{uploadId}`，与本工位的头像写法一致，无需再改。
