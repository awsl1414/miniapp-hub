# Precision Speed HTTP 契约（唯一来源）

本文件是 precision-speed 全部 HTTP 接口的**唯一规范来源**。实现、OpenAPI、Bruno 用例、前端调用和
`docs/miniapps/precision-speed/api-contract.md` 都 MUST 以本文件为准；其他文档只做索引与解读，出现分歧以本文件为准。

- 范围：`src/miniapps/precision_speed/` 暴露的接口，以及它们对平台通用接口的**依赖引用**。
- 不在范围：`src/platform/` 的接口设计。平台接口只引用，不在此重定义；平台规范问题记入
  [`docs/miniapps/precision-speed/api-contract.md`](../../../docs/miniapps/precision-speed/api-contract.md)。
- 语言：正文用简体中文，规范关键词保留 `MUST`／`MUST NOT`／`SHALL`。

## 0. 契约状态

标准启动共注册 **30 条路径、37 个操作**。另有 1 个已设计未注册的操作（游客凭证签发）和 1 个已设计未交付的请求字段（`scoreReport`）。
下表是本契约覆盖的全部操作；「状态」列区分已注册与已设计。表中操作数合计 38，其中 37 个已注册、1 个已设计。

| 组 | 路径 | 操作数 | 状态 |
| --- | --- | --- | --- |
| 公开读取 | `/speed-tests/candidates`、`/network-info/public-egress` | 2 | 已注册 |
| 成绩 | `/results/guest-credentials`、`/me/results**` | 11 | 10 已注册，1 已设计 |
| 榜单 | `/leaderboard`、`/leaderboard/comparisons` | 2 | 已注册 |
| 社区 | `/community/**` | 23 | 已注册 |

所有路径相对 `/api/v1/apps/{app}/precision-speed`。`{app}` 是显式绑定 `product: precision-speed` 的启用应用键；
未知、停用或未绑定本产品的应用一律 `404 not_found`，且先于凭据判定。

## 1. 通用约定

### 1.1 传输与响应头

- 一律 HTTPS。请求与响应 `Content-Type: application/json`，字节端点除外。
- 所有响应 `Cache-Control: no-store`。
- 平台中间件为每个响应写 `x-request-id`。公开入口（候选、公网自查）不继承调用方的 `x-request-id`，
  由平台补发；其余接口继承调用方提供的值，缺失时补发。
- 成功响应是**裸对象**，不包 `{data:...}`。唯一的带标签联合是 `Receipt`（见 1.9）。
- 未声明的查询键 MUST 返回 `422 invalid_input`，并在 `details.issues[].key` 回显原始键名，不给任何前缀开特例。

### 1.2 命名

- 路径：小写 kebab-case，资源集合用复数，当前主体用 `me`。本契约的路径已经满足，不再新增别名。
- `operationId`：全部 precision-speed 操作以 `precisionSpeed` 开头；社区段再带 `Community` 子前缀。
  平台通用操作沿用平台自己的裸动词命名，不受本规则影响。
- 字段名：JSON 一律 lowerCamelCase。请求体 `deny_unknown_fields`；未知字段 MUST `422 invalid_input`。
- 枚举值：lowerCamelCase（如 `networkExperience`、`personalInfo`、`notPublished`），`Control` 的 `kind` 用 kebab-case。
- 同一个概念只用一个字段名：
  - 结果私有版本：`resultRevision`（不透明字符串）。
  - 公开槽版本：`publicationRevision`（不透明字符串）。
  - 社区帖子／回复自身版本：`revision`（正整数）。
  - 榜单公开项：`PublicItem`；帖子附件快照：`attachment`。两者不共用 DTO。

### 1.3 认证

四类凭据，声明方式固定：

| 记号 | 凭据 | OpenAPI 方案 | 401 挑战 |
| --- | --- | --- | --- |
| A | `Authorization: Bearer <session>` | `sessionBearer`（http bearer） | `WWW-Authenticate: Bearer` |
| G | `Authorization: PrecisionGuest <opaque>` | `precisionGuest`（http，scheme 名 `PrecisionGuest`） | `WWW-Authenticate: PrecisionGuest` |
| AG | A + `X-Precision-Guest-Token: <opaque>` | `sessionBearer` + 认领专用 `apiKey` 头，置于同一 requirement | `WWW-Authenticate: Bearer` |
| 图票 | `Authorization: Bearer <imageTicket>` | `imageTicket`（apiKey header `Authorization`） | 不返回挑战，空体 |

规则：

- A/G 路由**任选其一**，不降级：带 A 就按 A 解析，带 G 就按 G 解析；凭据无效 MUST `401`，不得退回匿名。
- A/G 路由同时带两个 `Authorization` 值、逗号折叠、未知 scheme、跨应用凭据，MUST `401`。
- 缺少凭据时，A/G 路由的 401 MUST 同时声明 `Bearer` 与 `PrecisionGuest` 两个挑战（两个 header 值或等价列表）。
  已知调用方使用哪种模式时，可只声明对应挑战。
- AG 路由只接受 A 加专用头；缺专用头、重复专用头或专用头不属于该游客 MUST `401`，不得自动补签或自动登录。
- 匿名入口（候选、公网自查、榜单、匿名比较）不解析认证信息。
- 社区公开读取（帖子列表/详情/回复、话题搜索与话题帖子）声明 `security((), ("sessionBearer"=[]))`：匿名可用；带 A 时解析并返回
  `mine` 等视角字段；带无效 A MUST `401`，不静默降级为匿名。
- 图票端点只认单值 `Bearer <imageTicket>`；拿会话凭据冒充按 `401` 空体处理；票与图不匹配按 `404` 空体处理。

各操作的认证见第 2–5 节。

### 1.4 错误信封

所有错误响应：

```json
{ "code": "string", "message": "string", "details": null }
```

`details` 只允许三种形态：`null`、`{ "issues": [Issue] }`、`{ "kind": "string" }`，后两者可同时出现。

`Issue`：

```json
{ "field": "string", "reason": "unknown|invalid|length|rejected|unavailable|unsupported", "index": 0, "key": "string" }
```

- `field`：请求体字段名（camelCase）；查询串问题固定为 `"query"`。
- `key`：仅 `field == "query"` 时出现，是客户端原始查询键名。
- `index`：仅数组元素问题出现，零基。
- `reason`：`unknown` 未声明键；`invalid` 取值非法或重复；`length` 长度越界；`rejected` 审核拒绝；
  `unavailable` 审核不可用；`unsupported` 能力未交付。

`code` 是闭集，一个 HTTP 状态只对应下列取值：

| HTTP | `code` | 含义 | 客户端文案 | 恢复动作 |
| --- | --- | --- | --- | --- |
| 400 | `bad_request` | JSON 语法或查询编码损坏 | 请求格式错误，请重试 | 修正请求 |
| 401 | `unauthorized` | 缺凭据或凭据无效 | 请先登录 | 登录或重新获取游客凭证 |
| 403 | `forbidden` | 无权限（维护角色、举报自己的内容） | 无权执行此操作 | 隐藏该动作 |
| 404 | `not_found` | 应用或资源不存在 | 内容不存在或已删除 | 返回列表 |
| 405 | `method_not_allowed` | 方法不支持 | 不支持此操作 | 修正方法 |
| 409 | `conflict` | 与当前状态冲突，见 `details.kind` | 操作与当前状态冲突，请刷新后重试 | 重新读取后重试 |
| 413 | `payload_too_large` | 请求体过大 | 内容过大 | 缩小内容 |
| 415 | `unsupported_media_type` | Content-Type 不对 | 不支持的请求格式 | 改用 `application/json` |
| 422 | `invalid_input` | 字段或取值无效，见 `details.issues`；资格判定用 `details.kind` | 填写内容有误，请检查 | 修正字段 |
| 422 | `content_rejected` | 文字未通过审核，见 `details.issues` | 内容未通过审核 | 修改文字 |
| 429 | `too_many_requests` | 触发配额 | 请求过于频繁，请稍后重试 | 等待 `Retry-After` 秒 |
| 501 | `not_implemented` | 能力尚未交付 | 该功能尚未开放 | 隐藏或禁用入口 |
| 503 | `service_unavailable` | 依赖不可用 | 服务暂不可用，请稍后重试 | 稍后重试 |

`409 conflict` 的 `details.kind` 闭集：`idempotency_conflict`、`revision_conflict`、`claim_conflict`、
`submission_superseded`、`action_unattributed`、`reservation_not_replayable`、`request_expired`、`upload_expired`。

`422 invalid_input` 的 `details.kind` 闭集：`result_ineligible`、`cursor_invalid`、`media_invalid`。

`503 service_unavailable` 的 `details.kind` 闭集：`review_unavailable`。

`details` 在 `409`、`422` 上 MUST NOT 为 `null`：

- `409` MUST 带 `details.kind`，且取值属于上面的 409 闭集。不允许「409 + 空 details」，
  也不允许把请求本身不合法的情况包装成 `409`。
- `422` MUST 二选一：带 `details.kind`（属于 422 闭集），或带非空 `details.issues[]`。
  字段级问题、`content_rejected` 属于后者。
- `409` 只用于与服务器当前状态真的冲突（版本前置不符、动作键同键异摘要、上传窗或动作窗已过、
  预留重放不可复用）。字段缺失、取值非法、清单为空或批内重复、超出批量上限都是请求本身不合法，
  MUST 用 `422 invalid_input` + `details.issues[]`。

`Retry-After` 只随 `429` 出现，值为正秒数，范围 `1..=3600`。客户端 MUST 按该值等待，
不自行缩短；缺失或越界时按 `60` 秒退避。`405` 带 `Allow` 头。

### 1.5 分页

所有返回 `items` 的列表使用同一信封：

```json
{ "items": [], "nextCursor": null, "asOfMs": 1730000000000 }
```

- `limit`：`1..=50`，默认 `20`；非法或重复 → `422 invalid_input`。
- `cursor`：不透明令牌，客户端 MUST 原样回传，不得解析。
- `nextCursor`：字段**始终存在**；没有下一页时为 `null`。
- `asOfMs`：字段**始终存在**，是本页读取快照的可信毫秒时点。
- 游标格式：`base64url(JSON)`，不签名；负载包含列表作用域与上一页最后位置。作用域不匹配、超长或损坏 →
  `422 invalid_input` 且 `details.kind = "cursor_invalid"`。游标只保证正确翻页，不保证旧可见性。
- 话题搜索（`GET /community/topics`）是**搜索**不是分页列表：返回 `items`、`asOfMs`、`exactTopicId`，没有 `nextCursor`。

### 1.6 幂等与并发

- 除 `PUT /me/results/{resultId}` 外，所有创建或改变持久资源的写操作 MUST 带 `Idempotency-Key`。
- `Idempotency-Key` 格式：规范小写 UUID v4。非规范 v4 → `422 invalid_input`，`details.issues[].field = "Idempotency-Key"`。
- `PUT /me/results/{resultId}` 用路径上的 `resultId`（轮次 UUID）作为幂等键，不再要求 `Idempotency-Key`。
- 重放语义：同键 + 同请求摘要 → 返回原效果（首次 `201` 的创建重放为 `200`）；同键 + 不同摘要 →
  `409 conflict` 且 `details.kind = "idempotency_conflict"`；未知键 → 正常执行。
- 只签发能力令牌的 `POST`（游客凭证、认领预览、图票、匿名比较）是安全动作，MUST NOT 要求 `Idempotency-Key`；
  携带动作头按 `422 invalid_input` 拒绝。
- 并发前置条件：
  - 请求有正文时，版本前置条件放在正文：`expectedPublicationRevision`、`expectedRevision`、`expectedTargetRevision`。
  - 请求无正文时（`DELETE`），版本前置条件放在请求头：`X-Expected-Result-Revision`、
    `X-Expected-Publication-Revision`、`X-Expected-Revision`。
  - 前置版本不匹配 → `409 conflict` 且 `details.kind = "revision_conflict"`。
- 服务端不再接受客户端动作时间头 `X-Mutation-Started-At-Ms`；动作窗口由服务端时钟与 `receipt_ttl_ms` 决定。

### 1.7 时间与单位

- 所有时间戳是 Unix epoch **毫秒**，安全整数 `0..=9007199254740991`，字段名以 `Ms` 结尾。
- 速率字段以 `Bps` 结尾，单位是 **bit/s**；这是既有契约，不改名。
- 字节数、字节预算字段以 `Bytes` 结尾，单位是字节。
- 时长字段以 `Ms` 结尾，单位是毫秒。
- 分数读数由设备报告，不是服务端测速证明；展示层换算 Mbps 或 MB/s。

### 1.8 数值常量与配置对应

| 契约常量 | 值 | 配置键 | 环境变量 |
| --- | --- | --- | --- |
| `budget.downloadMaxMs` | 10000 | `settings.products.precision_speed.budget.download_max_ms` | `PS_BUDGET_DOWNLOAD_MAX_MS` |
| `budget.uploadMaxMs` | 10000 | `…budget.upload_max_ms` | `PS_BUDGET_UPLOAD_MAX_MS` |
| `budget.downloadMaxBytes` | 10000000000 | `…budget.download_max_bytes` | `PS_BUDGET_DOWNLOAD_MAX_BYTES` |
| `budget.uploadMaxBytes` | 1000000000 | `…budget.upload_max_bytes` | `PS_BUDGET_UPLOAD_MAX_BYTES` |
| `budget.totalMaxBytes` | 11000000000 | 由两个方向相加，不单独配置 | — |
| `budget.selectionMaxMs` | 1200 | 代码常量 | — |
| `budget.selectionMaxRequests` | 1 | 代码常量 | — |
| `maxDownloadBps`（异常判定） | 8000000000 | `…results.max_download_bps` | `PS_RESULTS_MAX_DOWNLOAD_BPS` |
| `maxUploadBps`（异常判定） | 800000000 | `…results.max_upload_bps` | `PS_RESULTS_MAX_UPLOAD_BPS` |
| `maxLatencyMs` | 6000 | `…results.max_latency_ms` | `PS_RESULTS_MAX_LATENCY_MS` |
| `retentionMs` | 2592000000（30 天） | `…results.retention_ms` | `PS_RESULTS_RETENTION_MS` |
| `maxFutureSkewMs` | 300000（5 分钟） | `…results.max_future_skew_ms` | `PS_RESULTS_FUTURE_SKEW_MS` |
| `guestTtlMs` | 86400000（1 天） | `…results.guest_ttl_ms` | `PS_RESULTS_GUEST_TTL_MS` |
| `claimTicketTtlMs` | 86400000（1 天） | `…results.claim_ticket_ttl_ms` | `PS_RESULTS_CLAIM_TTL_MS` |
| `receiptTtlMs` | 604800000（7 天） | `…results.receipt_ttl_ms` | `PS_RESULTS_RECEIPT_TTL_MS` |
| `reportingEnabled` | `true` | `…results.reporting_enabled` | `PS_RESULTS_REPORTING` |

- 预算换算：`downloadMaxBytes = maxDownloadBps × 10 s ÷ 8`，`uploadMaxBytes = maxUploadBps × 10 s ÷ 8`。
- **提交时间窗就是保留期**：`now < completedAtMs + retentionMs`。不再存在 `max_submit_age_ms` 配置键。
- 前端 MUST NOT 在代码里写死预算上限，只读候选下发的 `budget` 执行；用户看到的读数保持 Mbps，由前端换算。
- 所有部署档（本地、预览、生产、Web 预览）MUST 配齐同一组 `settings.products.precision_speed` 键，不搞平台特殊化。

### 1.9 共享 DTO

`Summary`（请求）：

```json
{ "nodeId": "a1", "methodId": "m1", "completedAtMs": 1730000000000,
  "downloadBps": 100000000, "uploadBps": 20000000, "latencyMs": 20 }
```

- `nodeId`、`methodId`：`^[A-Za-z0-9._-]{1,128}$`。
- `completedAtMs`、`latencyMs`：`0..=2^53-1`；`downloadBps`、`uploadBps`：`1..=2^53-1`。
- 不接受网络制式、IP、设备/用户标识、原始流量或候选内容。

`SummaryView`：与 `Summary` 同字段，作为响应投影。

`CursorPage<T>`：`{ items: T[], nextCursor: string|null, asOfMs: int }`。

`Receipt`（**成绩域**写操作的成功回执；社区域写操作返回领域对象，不包 `Receipt`）：

```json
{ "outcome": "applied", "action": "save", "key": "<uuid>", "appliedAtMs": 1730000000000, "result": {} }
{ "outcome": "unresolved", "action": "save", "key": "<uuid>" }
{ "outcome": "disabled", "action": "save", "key": "<uuid>" }
```

- `action`：`save|delete|claim|publish|unpublish`。
- `key`：save 用轮次 UUID；其余用原 `Idempotency-Key`。
- `result`：只在 `applied` 出现，可以是 `null`（原主体已无权查看时脱敏）。客户端 MUST NOT 把 `null` 当失败。
- `disabled` 只用于 save，表示部署未接收本轮上报，未写入任何行。

`Issue`：见 1.4。

### 1.10 应用绑定与能力门

- 所有操作先解析 `{app}` 绑定；未绑定 `product: precision-speed` → `404`。
- 社区整组 `/community/**` 受部署开关 `settings.products.precision_speed.community.enabled` 控制（默认 `true`）；
  关闭时这些路径不注册，返回 `404`。候选、成绩、榜单不受该开关影响。
- 成绩域需要独立部署秘密 `results_deployment_env`；缺失时成绩路由不装配，相关路径 `404`。
- 社区需要独立游标签名秘密；存在启用的 precision-speed 应用而秘密缺失时拒绝启动。

## 2. 公开读取

### 2.1 `GET /speed-tests/candidates` — `precisionSpeedListCandidates`

- 认证：匿名（不解析认证信息）。
- 查询：`has_system_proxy`（可选布尔，缺省未知）、`use_ip_hint`（可选布尔，缺省 `false`）。其他键 `422`。
- 成功 `200`：`CandidatePublication`。

```json
{
  "version": 1,
  "snapshotVersion": "string",
  "asOfMs": 1730000000000,
  "expiresAtMs": 1730000060000,
  "candidates": [
    {
      "id": "string", "label": "string", "operator": "string|null",
      "province": "string|null", "city": "string|null", "adapterId": "string",
      "expiresAtMs": 1730000060000,
      "socketUrl": "wss://…", "downloadUrl": "https://…", "uploadUrl": "https://…",
      "control": { "kind": "https-request|socket", "url": "https://…" },
      "budget": {
        "selectionMaxMs": 1200, "selectionMaxRequests": 1,
        "downloadMaxMs": 10000, "uploadMaxMs": 10000,
        "downloadMaxBytes": 10000000000, "uploadMaxBytes": 1000000000,
        "totalMaxBytes": 11000000000
      }
    }
  ]
}
```

- `candidates`：1–6 个，同一发布代内按目录成员原始顺序排列、按实际 WSS 目的地去重；上限只描述下发条数，由客户端选站阶段的探测预算决定、与目录成员数无关，不按名次挑选，选站排序由客户端完成；只下发已获准且受支持的适配器。
- `control.kind = "socket"` 时没有 `url`；`https-request` 时有。
- 隐式 `HEAD` 保留状态与响应头，无正文。
- 错误：`400 bad_request`、`404 not_found`、`422 invalid_input`、`429 too_many_requests`、`503 service_unavailable`。
- 前端 MUST 按 `budget` 执行「时长或流量先到先停」，不得自设上限。

### 2.2 `GET /network-info/public-egress` — `precisionSpeedGetPublicEgress`

- 认证：匿名（不解析认证信息）。
- 查询：不接受任何键；带任何查询键 `422`，`details.issues[].key` 回显键名。
- 成功 `200`：`{ "ipAddress": "203.0.113.7" }`。
- 只描述 Hub 本次连接观测到的规范化公网单播地址，不代表设备网卡地址或可达性。
- 隐式 `HEAD` 执行同样校验并消耗同一配额，无正文。
- 错误：`400`、`404`、`405`（`Allow: GET, HEAD`）、`422`、`429`、`503`。

## 3. 成绩

根为 `/api/v1/apps/{app}/precision-speed`。成绩域依赖平台会话（A）和本域游客凭证（G）。

### 3.1 `POST /results/guest-credentials` — `precisionSpeedIssueGuestCredential`

- 认证：匿名，无账号头。
- 请求体：无。
- 成功 `201`：`{ "guestToken": "<opaque>", "expiresAtMs": 1730086400000 }`。
- `guestToken` 是 32 字节随机秘密的 base64url（43 字符，仅 `[A-Za-z0-9_-]`），无结构、不可解析。
  绑定 Hub 环境、应用 UUID 和游客主体；只证明身份，不承载上报权限。客户端 MUST 原样保存与回传，
  MUST NOT 解析、比较或推断其内容。
- 不可预测、可撤销；丢失后不可恢复原归属，不返回、不查找、不自动重签旧秘密。
- 错误：`404 not_found`、`429 too_many_requests`、`503 service_unavailable`。
- 已实现（批次 C）。携带任何动作头（如 `Idempotency-Key`）按 `422 invalid_input` 拒绝，见 1.6。

### 3.2 `GET /me/results` — `precisionSpeedListOwnResults`

- 认证：A/G。
- 查询：`limit`、`cursor`。
- 成功 `200`：`CursorPage<PrivateResult>`，按 `completedAtMs DESC, resultId DESC`。
- 每页重验本人、未到期、未删除；换账号重放游标只看到自己的行。
- 错误：`401`、`404`、`422`（含 `cursor_invalid`）、`503`。

`PrivateResult`：

```json
{
  "resultId": "<uuid>", "roundId": "<uuid>", "resultRevision": "opaque",
  "summary": { "nodeId": "a1", "methodId": "m1", "completedAtMs": 1730000000000,
               "downloadBps": 100000000, "uploadBps": 20000000, "latencyMs": 20 },
  "savedAtMs": 1730000000000, "retainedUntilMs": 1732592000000,
  "publication": { "state": "notPublished|published|withdrawn|expired",
                   "publicationId": "<uuid>|null",
                   "publicationRevision": "opaque|null",
                   "expiresAtMs": 1730604800000|null },
  "comparisonKey": "opaque"
}
```

- `roundId` 只用于原动作键，不进入公开投影。
- 列表项里的 `publication` 为 `null` 表示未公开；非 `null` 时 `expiresAtMs` **恒存在**，
  是该条公开的到期时刻（自完成或撤回起 168 小时），到点即退出榜单与比较样本。
- `comparisonKey` 是私存确认后发给本人的高熵不透明键，只用于从匿名比较中排除本轮。

### 3.3 `PUT /me/results/{resultId}` — `precisionSpeedSaveResult`

- 认证：A/G。
- 路径 `resultId`：轮次 UUID，同时是幂等键。
- 请求体：

```json
{ "summary": { … }, "intent": "auto|explicit" }
```

- `intent` 缺省 `"auto"`。
- 成功 `200`：`Receipt<SaveReceipt>` 或 `Receipt` 的 `disabled` 变体。
  - **首次保存与重放都是 `200`**，不用 `201` 区分：`resultId` 由客户端生成且本身就是幂等键，
    服务端只判断「这一轮是否已写入」，`Receipt.appliedAtMs` 已表达是否新写入。再加状态码区分
    只会让客户端多一条没有可执行差异的分支。

`SaveReceipt`：`{ "resultId": "<uuid>", "resultRevision": "opaque", "retainedUntilMs": 1732592000000, "comparisonKey": "opaque" }`。

受理规则：

- `intent = "auto"`：`reportingEnabled = false` 时 MUST 返回 `{outcome:"disabled",action:"save",key:"<resultId>"}`，
  不写任何行、不占原动作键；重试得到同一结论。
- `intent = "explicit"`：用户显式选择的记录**必定上传**，不受 `reportingEnabled` 约束。
  游客（G）与账号（A）行为一致：游客的显式选择同样绕过开关，但仍受下面的资格约束。
- 两种 intent 都仍受资格约束：`completedAtMs <= now + maxFutureSkewMs`、
  `now < completedAtMs + retentionMs`、读数不超过 `maxDownloadBps`／`maxUploadBps`／`maxLatencyMs`。
- 保存成功时 `retainedUntilMs = savedAtMs + retentionMs`；配置收短时不续期。
- 同键同摘要重放原回执；同键异摘要 `409 conflict` + `idempotency_conflict`。
- 错误：`401`、`404`、`409`、`422`（含 `result_ineligible`）、`503`。

### 3.4 `GET /me/results/{resultId}` — `precisionSpeedGetOwnResult`

- 认证：A/G。成功 `200`：`PrivateResult`。
- 只返回当前主体、未到期、未删除的记录。
- 错误：`401`、`404`、`503`。

### 3.5 `DELETE /me/results/{resultId}` — `precisionSpeedDeleteOwnResult`

- 认证：A/G。
- 请求头：`X-Expected-Result-Revision`、`Idempotency-Key`。
- 成功 `200`：`Receipt<Deleted>`；`Deleted = { "resultId": "<uuid>" }`。
- 同事务退出私读、榜单和对比投影；不承诺备份物理消除。
- 错误：`401`、`404`、`409`（`revision_conflict`／`idempotency_conflict`）、`422`、`503`。

### 3.6 `GET /me/results/{resultId}/publication-preview` — `precisionSpeedPreviewResultPublication`

- 认证：A（游客不能公开）。
- 成功 `200`：

```json
{ "resultId": "<uuid>", "publicationRevision": "opaque",
  "state": "notPublished|published|withdrawn|expired",
  "publicItem": { "publicationId": "<uuid>", "methodId": "m1", "completedAtMs": 1730000000000,
                  "downloadBps": 100000000, "uploadBps": 20000000, "latencyMs": 20,
                  "publishedAtMs": 1730000000000, "expiresAtMs": 1730604800000,
                  "source": "userShare" } | null,
  "eligible": true, "expiresAtMs": 1730604800000 }
```

- `eligible` 是这次能否公开；`publicItem` 是当前已公开项，未公开（含首次上榜、已撤回）时为 `null`。不可发布时两者分别为 `false` 与 `null`；本接口不发布。
- 公开窗口固定为 `completedAtMs + 168h`，不因重发续期。
- 错误：`401`、`404`、`503`。

### 3.7 `PUT /me/results/{resultId}/publication` — `precisionSpeedPublishResult`

- 认证：A。
- 请求头：`Idempotency-Key`。
- 请求体：`{ "expectedPublicationRevision": "opaque" }`。
- 成功 `200`：`Receipt<PublicationChange>`；`PublicationChange = {resultId, publicationRevision, state, expiresAtMs}`。
- 只接受预览返回的同一版本；版本不符 `409 conflict` + `revision_conflict`。
- 错误：`401`、`404`、`409`、`422`、`503`。

### 3.8 `DELETE /me/results/{resultId}/publication` — `precisionSpeedWithdrawResultPublication`

- 认证：A。
- 请求头：`X-Expected-Publication-Revision`、`Idempotency-Key`。
- 成功 `200`：`Receipt<PublicationChange>`，`state = "withdrawn"`。
- 本人随时可撤回，不受任何部署配置影响；已撤回按当前版幂等无副作用。
- 错误：`401`、`404`、`409`、`422`、`503`。

### 3.9 `GET /me/results/receipts/{action}/{key}` — `precisionSpeedGetResultReceipt`

- 认证：A/G；`action = "claim"` 时为 AG（带 `X-Precision-Guest-Token`）。
- 路径：`action ∈ {save,delete,claim,publish,unpublish}`；`key` 为规范 UUID v4（save 用轮次 UUID，其余用原 `Idempotency-Key`）。
- 成功 `200`：`Receipt` 或 `{ "action": "claim", "key": "<uuid>", "outcome": "unresolved" }`。
- `unresolved` 不证明未提交；普通 `404` 也不推断确定失败。
- 未知 action → `422 invalid_input`；`reporting` 等已作废 action 同样 `422`。
- 错误：`401`、`404`、`422`、`503`。

### 3.10 `POST /me/results/{resultId}/claim-previews` — `precisionSpeedPreviewResultClaim`（已实现）

- 认证：AG。
- 请求体：无。
- 成功 `201`：

```json
{ "claimToken": "opaque", "expiresAtMs": 1730086400000, "resultId": "<uuid>",
  "resultRevision": "opaque", "summary": { … }, "retainedUntilMs": 1732592000000 }
```

- 只对「已有未过期同应用游客成绩 + 当前有效账号会话」签发；短票绑定应用、游客、原结果版和当前精确会话。
- 不批量、不自动确认。
- 错误：`401`、`404`、`409`、`503`；当前实现返回 `501 not_implemented`。

### 3.11 `PUT /me/results/{resultId}/claim` — `precisionSpeedClaimResult`（已实现）

- 认证：AG。
- 请求头：`Idempotency-Key`。
- 请求体：`{ "claimToken": "opaque" }`。
- 成功 `200`：`Receipt<ClaimAppliedView>`；`ClaimAppliedView = {resultId, resultRevision, retainedUntilMs, comparisonKey}`。
- 短票取应用、游客、原结果版、精确会话和账号这些资格的最早到期；首个有效账号绑定永久不可改绑。
- 同票原动作才可查验或重放；异摘要 `409 conflict` + `idempotency_conflict`；已属他人 `409 conflict` + `claim_conflict`。
- 错误：`401`、`404`、`409`、`422`、`503`；当前实现返回 `501 not_implemented`。

## 4. 榜单

### 4.1 `GET /leaderboard` — `precisionSpeedListLeaderboard`

- 认证：匿名（不消费会话）。
- 查询：`limit`、`cursor`。
- 成功 `200`：`CursorPage<PublicItem>`，按 `downloadBps DESC, completedAtMs DESC, publishedAtMs DESC, publicationId DESC`；上行速率只展示，不参与排序。

`PublicItem`：

```json
{ "publicationId": "<uuid>", "methodId": "m1", "completedAtMs": 1730000000000,
  "downloadBps": 100000000, "uploadBps": 20000000, "latencyMs": 20,
  "publishedAtMs": 1730000000000, "expiresAtMs": 1730604800000, "source": "userShare" }
```

- 不含主体、设备、轮次或**任何节点字段**（D-06：榜单不暴露测速节点）。
- 错误：`404`、`422`、`503`。

### 4.2 `POST /leaderboard/comparisons` — `precisionSpeedCompareSamples`

- 认证：匿名。
- 请求体：`{ "summary": { … }, "comparisonKey": "opaque" }`，`comparisonKey` 可选。
- 成功 `200`：`{ "asOfMs": 1730000000000, "sampleCount": 20, "downloadPercentile": 80, "uploadPercentile": null }`。
- 只核 `summary`、数值和 168h 时窗；按同 app/node/method 的当前有效公开投影在同一读快照中计算。
- `sampleCount < 20` 时两个百分位都为 `null`；否则各为 `floor(100 × strictlyLower / sampleCount)`，平分留在分母。
- 排除本轮时只按 `comparisonKey` 绑定的应用和摘要匹配；匹配失败 `422 invalid_input`，不暴露主体。
- 无写入、不缓存；用 POST 避免读数进入 URL。
- 错误：`422`、`404`、`503`。

## 5. 社区

根为 `/api/v1/apps/{app}/precision-speed/community`。整组受 `community.enabled` 开关控制。

共享枚举：

- `Category`：`networkExperience`、`broadbandPlan`。
- `PostState`：`pending`、`published`、`rejected`、`reviewUnavailable`、`takenDown`。
- `ReportReason`：`spam`、`personalInfo`、`inappropriate`、`other`。
- `ReportState`：`pending`、`processed`。
- `Outcome`：`takenDown`、`targetRemoved`。
- `TargetKind`：`post`、`reply`。

### 5.1 帖子与回复

| 操作 | 路径 | `operationId` | 认证 | 幂等 |
| --- | --- | --- | --- | --- |
| 列表 | `GET /posts` | `precisionSpeedCommunityListPosts` | 匿名/可选 A | — |
| 发帖 | `POST /posts` | `precisionSpeedCommunityCreatePost` | A | `Idempotency-Key` |
| 详情 | `GET /posts/{postId}` | `precisionSpeedCommunityGetPost` | 匿名/可选 A | — |
| 删除 | `DELETE /posts/{postId}` | `precisionSpeedCommunityDeletePost` | A | `Idempotency-Key` + `X-Expected-Revision` |
| 回复列表 | `GET /posts/{postId}/replies` | `precisionSpeedCommunityListReplies` | 匿名/可选 A | — |
| 回复 | `POST /posts/{postId}/replies` | `precisionSpeedCommunityCreateReply` | A | `Idempotency-Key` |
| 修订 | `POST /posts/{postId}/submissions` | `precisionSpeedCommunityRevisePost` | A | `Idempotency-Key` + 正文 `expectedRevision` |
| 删回复 | `DELETE /replies/{replyId}` | `precisionSpeedCommunityDeleteReply` | A | `Idempotency-Key` |

`GET /posts`：查询 `category`、`limit`、`cursor`；成功 `200` `CursorPage<PostSummary>`。

`PostSummary`：

```json
{ "postId": "string", "category": "networkExperience", "title": "string",
  "excerpt": "string", "nickname": "string", "publishedAtMs": 1730000000000,
  "replyCount": 0, "imageCount": 0, "coverImageId": "string",
  "mine": true,
  "topics": [{ "topicId": "string", "name": "string" }],
  "remainingTopicCount": 0 }
```

- `coverImageId` 只在 `imageCount > 0` 时出现；`mine` 只在请求带有效 A 时出现。
- `topics` 最多 2 条，`remainingTopicCount` 是未展示的剩余话题数。

`POST /posts` 请求：

```json
{ "draftId": "string", "category": "networkExperience",
  "title": "string", "body": "string",
  "topics": [{ "topicId": "string" } | { "name": "string" }],
  "imageIds": ["<uuid>"],
  "scoreReport": { "resultId": "<uuid>", "expectedRevision": "opaque" } }
```

- `title` 裁剪及 NFC 后 1–40 个扩展字素；`body` 1–1000 个扩展字素。
- `topics` 最多 5 条，省略表示不选；`imageIds` 0–9 个互不相同的已就绪槽，数组顺序即展示顺序、索引 0 为封面。
- `scoreReport` 见第 6 节。
- 成功：纯文字新内容 `201`，重放 `200`；带图待审 `202`。响应体为 `Submission`。
- `Submission = {postId, revision, submittedAtMs, state, publishedAtMs?}`。
- 错误：`401`、`409`、`422`、`501`（`scoreReport` 能力未交付时）、`503`。
  - **`scoreReport` 的未交付只用 `501 not_implemented`**，不用 `422`。`422` 表示「字段有误、修正后可重试」，
    而能力未交付无论怎么改请求都不会成功，客户端应隐藏入口而不是提示改字段。这一条取代早期设计里
    「携带即 `422 not_implemented`」的写法。

`POST /posts/{postId}/submissions` 请求：

```json
{ "mode": "retryUnchanged", "expectedRevision": 3, "imageIds": [], "scoreReport": { … } }
```

```json
{ "mode": "revise", "expectedRevision": 3, "category": "broadbandPlan",
  "title": "string", "body": "string", "topics": [], "imageIds": [], "scoreReport": { … } }
```

- `mode` 是带标签枚举，`retryUnchanged` 与 `revise` 都是合法值。
- `imageIds` 省略表示继承当前版媒体，`[]` 表示清空；`scoreReport` 同样：省略继承、`null` 清空、对象替换。
- 成功 `201`（新内容公开）或 `200`（同版重提）；带图待审 `202`。
- 版本不符 `409 conflict` + `revision_conflict`；已被新版本取代 `409 conflict` + `submission_superseded`；
  错误：`401`、`409`、`422`、`501`（`scoreReport` 未交付时）、`503`。

`DELETE /posts/{postId}`：查询 `unpublishedOnly`（可选 `"true"`）；成功 `200 { "removed": true }`。

`DELETE /replies/{replyId}`：成功 `200 { "removed": true }`。

### 5.2 作者行权

| 操作 | 路径 | `operationId` | 认证 |
| --- | --- | --- | --- |
| 我的帖子 | `GET /me/posts` | `precisionSpeedCommunityListMyPosts` | A |
| 我的帖子详情 | `GET /me/posts/{postId}` | `precisionSpeedCommunityGetMyPost` | A |
| 草稿提交状态 | `GET /me/drafts/{draftId}/submission` | `precisionSpeedCommunityGetDraftSubmission` | A |
| 社区上下文 | `GET /me/context` | `precisionSpeedCommunityGetContext` | A |

- `GET /me/posts`：`CursorPage<AuthorSummary>`；`AuthorSummary = {postId, title, revision, submittedAtMs, state}`。
- `GET /me/posts/{postId}`：`AuthorDetail` = `AuthorSummary` + 可选 `{category, body, publishedAtMs?, imageIds?, issues?, revisionDraft?}`。
- `GET /me/drafts/{draftId}/submission`：`{ "post": Submission|null }`。
- `GET /me/context`：`{ "nickname": "string|null", "canModerate": false }`；`canModerate` 读当前应用维护角色表。

### 5.3 举报与维护

| 操作 | 路径 | `operationId` | 认证 | 幂等 |
| --- | --- | --- | --- | --- |
| 举报 | `POST /reports` | `precisionSpeedCommunityReport` | A | `Idempotency-Key` |
| 举报队列 | `GET /reports` | `precisionSpeedCommunityListReports` | A + 维护角色 | — |
| 案件详情 | `GET /reports/{reportId}` | `precisionSpeedCommunityGetReport` | A + 维护角色 | — |
| 处置 | `POST /reports/{reportId}/resolution` | `precisionSpeedCommunityResolveReport` | A + 维护角色 | `Idempotency-Key` + 正文 `expectedTargetRevision` |

- `POST /reports` 请求：`{ "targetType": "post|reply", "targetId": "<uuid>", "reason": "spam" }`；
  成功 `201` 新建或 `200` 重放/重复；响应 `{ "result": "submitted|duplicate", "reportId": "<uuid>" }`；
  举报自己的内容 `403 forbidden`。
- `GET /reports`：查询 `state`、`limit`、`cursor`；`CursorPage<ReportItem>`。
- `ReportItem = {reportId, targetType, preview, reason, reportedAtMs, state, outcome?}`。
- `GET /reports/{reportId}`：`ReportDetail` = `ReportItem` + `{targetRevision, postId?, category?, title?, body}`。
- `POST /reports/{reportId}/resolution` 请求：`{ "expectedTargetRevision": 3 }`；成功 `200 Resolution`
  = `{reportId, state:"processed", outcome:"takenDown|targetRemoved", processedAtMs}`。
- 非维护者读队列/详情/处置 `403 forbidden`。

### 5.4 话题

| 操作 | 路径 | `operationId` | 认证 |
| --- | --- | --- | --- |
| 搜索 | `GET /topics` | `precisionSpeedCommunitySearchTopics` | 匿名/可选 A |
| 话题帖子 | `GET /topics/{topicId}/posts` | `precisionSpeedCommunityListTopicPosts` | 匿名/可选 A |

- `GET /topics`：查询 `query`（可选）、`limit`；成功 `200`
  `{ "items": [Topic], "asOfMs": 1730000000000, "exactTopicId": "string|null" }`；
  `Topic = {topicId, name, publicPostCount}`。搜索不返回 `nextCursor`。错误：`404`、`422`、`503`。
- `GET /topics/{topicId}/posts`：查询 `limit`、`cursor`；成功 `200`
  `{ "topic": Topic, "items": [PostSummary], "nextCursor": null, "asOfMs": 1730000000000 }`；
  已知零帖返回空页。错误：`404`、`422`、`503`。

### 5.5 配图

| 操作 | 路径 | `operationId` | 认证 | 幂等 |
| --- | --- | --- | --- | --- |
| 预留 | `POST /me/drafts/{draftId}/image-reservations` | `precisionSpeedCommunityReserveImages` | A | `Idempotency-Key` |
| 完成 | `POST /me/drafts/{draftId}/image-reservations/{imageId}/completion` | `precisionSpeedCommunityCompleteImage` | A | `Idempotency-Key`（形状） |
| 取消 | `POST /me/drafts/{draftId}/image-cancellations` | `precisionSpeedCommunityCancelImages` | A | `Idempotency-Key` |
| 图票 | `POST /posts/{postId}/image-grants` | `precisionSpeedCommunityGrantImageReads` | 匿名/可选 A | 安全动作，拒绝动作头 |
| 取字节 | `GET /images/{imageId}/{variant}` | `precisionSpeedCommunityReadImageBytes` | 图票 | — |

预留请求：

```json
{ "images": [{ "localImageId": "a", "sizeBytes": 2359296, "mime": "image/jpeg",
               "replacesImageId": "<uuid>" }],
  "expectedRevision": 3 }
```

- `images` 0–9 项；`localImageId` 1–128 字节、非空白、不含 NUL、批内唯一；`sizeBytes` 1–20000000；
  `mime ∈ {image/jpeg,image/png,image/webp}`；`replacesImageId` 可选，必须指向同草稿、同会话、同前置版、未占用的旧槽。
  超过 9 张返回 `422 invalid_input`，`details.issues[]` 为 `{field:"images",reason:"length"}`；
  替换目标不存在、错归属、已占用或已被替换返回 `422 invalid_input`，
  `details.issues[]` 为 `{field:"images",reason:"invalid",index:<零基位置>}`。
- `expectedRevision` 可选：新草稿省略；已提交草稿的修订预留必须等于当前 `revision`。
- 成功 `201`（首次签发）或 `200`（可复用原批次）：

```json
{ "slots": [{ "localImageId": "a", "imageId": "<uuid>", "expiresAtMs": 1730000000000,
              "uploaded": false, "uploadUrl": "/api/v1/apps/{app}/private-file-uploads/{slotId}",
              "formFields": { "uploadGrant": "opaque" } }] }
```

- `uploaded = true` 表示原批次已封存，可直接绑定，此时没有 `uploadUrl`／`formFields`。
- 上传窗过期 `409 conflict` + `upload_expired`；已写入未封存的重放 `409 conflict` + `reservation_not_replayable`。

完成请求：`{}`（完全空正文 `400`，带成员 `422`）；成功 `200`
`{ "imageId": "<uuid>", "state": "ready", "expiresAtMs": 1730000000000 }`；`ready` 只表示精确代次已封存且未绑定。

取消请求：`{ "imageIds": ["<uuid>"] }`（1–9 个互不相同）；成功 `200`
`{ "cancelledImageIds": ["<uuid>"] }`。清单为空或超出 9 个返回 `422 invalid_input`，
`details.issues[]` 为 `{field:"imageIds",reason:"length"}`；批内重复返回 `422 invalid_input`，
`details.issues[]` 为 `{field:"imageIds",reason:"invalid",index:<重复项零基位置>}`；
槽被占用或错归属返回 `422 invalid_input`，`details.issues[]` 为
`{field:"imageIds",reason:"invalid",index:<零基位置>}`。整单拒绝，不返回部分 `cancelledImageIds`。

图票请求：

```json
{ "imageIds": ["<uuid>"], "variant": "thumb|full", "view": "public|mine|report", "reportId": "<uuid>" }
```

- `view = "report"` 必须带 `reportId`；其它分支带 `reportId` 为 `422`。
- 成功 `201`：`{ "token": "opaque", "expiresAtMs": 1730000000000,
  "images": [{ "imageId": "<uuid>", "url": "/api/v1/apps/{app}/precision-speed/community/images/{imageId}/{variant}" }] }`。
- 任一 `imageId` 不满足依据即整单 `404`，不做部分签发；合法但非维护者申请案件图同为 `404`。

取字节：`GET /images/{imageId}/{variant}`，`variant ∈ {thumb,full}`，`Authorization: Bearer <token>`。
成功 `200` 返回净化后的精确代次字节。失败一律空体：`400`（带查询、正文或畸形变体）、`401`（缺票/多值/错方案/会话凭据冒充）、
`404`（票过期、票与图不匹配、依据失权）、`416`（本来有权却带 `Range`）、`503`。不发挑战头。

## 6. 发帖附件 `scoreReport`

`scoreReport` 是可选请求字段，把一条本人私存成绩作为帖子附件引用。已设计，当前未交付。

- 请求形状：`{ "resultId": "<uuid>", "expectedRevision": "opaque" }`；`expectedRevision` 是该成绩的 `resultRevision`，不透明，不解析为数字。
- 成绩域 MUST 只向同应用、当前已登录本人、未删除未过期的私存记录提供事实；跨应用、非本人或无记录不返回事实。
- 版本不符只对有权本人返回 `409 conflict` + `revision_conflict`；不存在的记录按 `422 invalid_input`，不暴露存在性。
- 帖子公开投影带 `attachment` 快照：`{ "source": "userShare", "downloadBps": 100000000, "uploadBps": 20000000, "latencyMs": 20 }`。

- `source` 当前只有一个取值 `"userShare"`，是闭集；新增来源必须改契约，客户端 MUST 按未知值降级为不展示来源标签。
  - 不含 `resultId`、`roundId`、节点、网络制式、IP、设备或原报告。
  - `source` 与榜单统一为 `userShare`；旧设计里的 `userShared` 与 `nodeLabel` 作废（D-06 不暴露节点）。
- 附件不进入榜单或比较池；帖附件独立公开后，成绩撤榜、私存到期或删除不回写帖子快照。
- 未交付期间的现行行为：携带 `scoreReport` 返回 `501 not_implemented`，`details.issues[]` 回显
  `{ "field": "scoreReport", "reason": "unsupported" }`；不解析、不保存、不审核。

## 7. 与平台通用接口的依赖

本契约只引用以下平台能力，不重定义：

| 依赖 | 平台路径 | 用途 |
| --- | --- | --- |
| 会话 | `POST /api/v1/apps/{app}/sessions`、`GET /me`、`DELETE /sessions/current` | 提供 A 凭据；成绩与社区写操作依赖它 |
| 私有文件上传 | `POST /api/v1/apps/{app}/private-file-uploads/{upload}` | 社区配图预留返回的 `uploadUrl` 指向它，`formFields.uploadGrant` 是上传凭据 |
| 请求 ID | 平台中间件写 `x-request-id` | 所有错误响应可关联日志 |
| 错误信封 | `ApiError` | 本契约沿用 `{code,message,details}` |
| 查询解析 | 平台严格查询键校验 | 未声明键 `422`，`details.issues[]` 形态见 1.4 |

平台接口的规范问题只记录在 `docs/miniapps/precision-speed/api-contract.md`，不在本契约修改。

## 8. 验收与实现约束

- 本契约的每条 MUST 都 MUST 能落到 `gaps.md` 的实现批次或 Bruno 用例。
- 修改任何 `/api` 行为后 MUST 运行 `cargo api-docs` 并提交更新后的 `docs/api/openapi.json`。
- OpenAPI MUST 声明 `sessionBearer`、`precisionGuest`、`imageTicket` 三个安全方案，并按 1.3 组合。

**`precisionGuest` 的机器可读形式有已知限制**：utoipa 当前稳定版的 `HttpAuthScheme` 只有 RFC 7235
固定枚举，输出不了 `type: http, scheme: PrecisionGuest`。现行做法是声明为
`apiKey(Authorization)` 并附加 `x-http-scheme: PrecisionGuest` 扩展，同时在描述里写明实际头形状。
契约正文的语义以本节为准，OpenAPI 里的是等价表达，不是另一套协议。
- 不保留旧字段、旧路径别名或按开关选实现。
