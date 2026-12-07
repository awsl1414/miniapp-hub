# Precision Speed API 定稿参考（面向实现）

> **已归档（2026-12-07）。** 本页记录的路径、分组和操作计数已被 [`docs/api/api-design.yaml`](../../api/api-design.yaml) 取代；现行契约以设计文件和 `cargo api-docs` 生成物为准。保留此页只为追溯当时的索引结构与平台规范问题清单。

**唯一规范来源：** [`openspec/changes/finalize-precision-speed-api/contract.md`](../../../openspec/changes/archive/2026-12-07-finalize-precision-speed-api/contract.md)。
本页只做索引、审计摘要、差距概览和盲接结论，不重定义行为；与契约冲突时以契约为准。
设计动机与统一取舍见 [`design.md`](../../../openspec/changes/archive/2026-12-07-finalize-precision-speed-api/design.md)，
实现批次见 [`gaps.md`](../../../openspec/changes/archive/2026-12-07-finalize-precision-speed-api/gaps.md)。

## 一、当前状态

- 标准启动注册 **30 条路径、37 个操作**：公开读取 2、成绩 10（另有 1 个已设计）、榜单 2、社区 19 路径 / 23 操作。
- 另有 1 个已设计未注册操作（`POST /results/guest-credentials`）和 1 个已设计未交付字段（`scoreReport`）。
- 本变更只改设计与规格；实现差距按 A–G 七批在 `gaps.md` 中登记。
- 未发布，不保留旧字段、旧路径别名或按开关选实现。

## 二、端点索引

路径相对 `/api/v1/apps/{app}/precision-speed`。「认证」用契约记号：A=Bearer、G=PrecisionGuest、
AG=A+游客专用头、匿名、图票。

| 组 | 方法 + 路径 | operationId | 认证 | 幂等键 |
| --- | --- | --- | --- | --- |
| 公开 | `GET /speed-tests/candidates` | `precisionSpeedListCandidates` | 匿名 | — |
| 公开 | `GET /network-info/public-egress` | `precisionSpeedGetPublicEgress` | 匿名 | — |
| 成绩 | `POST /results/guest-credentials` | `precisionSpeedIssueGuestCredential` | 匿名 | 安全动作（无） |
| 成绩 | `GET /me/results` | `precisionSpeedListOwnResults` | A/G | — |
| 成绩 | `PUT /me/results/{resultId}` | `precisionSpeedSaveResult` | A/G | 路径 `resultId` |
| 成绩 | `GET /me/results/{resultId}` | `precisionSpeedGetOwnResult` | A/G | — |
| 成绩 | `DELETE /me/results/{resultId}` | `precisionSpeedDeleteOwnResult` | A/G | `Idempotency-Key` |
| 成绩 | `GET /me/results/{resultId}/publication-preview` | `precisionSpeedPreviewResultPublication` | A | — |
| 成绩 | `PUT /me/results/{resultId}/publication` | `precisionSpeedPublishResult` | A | `Idempotency-Key` |
| 成绩 | `DELETE /me/results/{resultId}/publication` | `precisionSpeedWithdrawResultPublication` | A | `Idempotency-Key` |
| 成绩 | `GET /me/results/receipts/{action}/{key}` | `precisionSpeedGetResultReceipt` | A/G（claim 为 AG） | — |
| 成绩 | `POST /me/results/{resultId}/claim-previews` | `precisionSpeedPreviewResultClaim` | AG | 安全动作（无） |
| 成绩 | `PUT /me/results/{resultId}/claim` | `precisionSpeedClaimResult` | AG | `Idempotency-Key` |
| 榜单 | `GET /leaderboard` | `precisionSpeedListLeaderboard` | 匿名 | — |
| 榜单 | `POST /leaderboard/comparisons` | `precisionSpeedCompareSamples` | 匿名 | 安全动作（无） |
| 社区 | `GET/POST /community/posts` | `…ListPosts` / `…CreatePost` | 匿名/可选 A；A | —；`Idempotency-Key` |
| 社区 | `GET/DELETE /community/posts/{postId}` | `…GetPost` / `…DeletePost` | 匿名/可选 A；A | —；`Idempotency-Key` + `X-Expected-Revision` |
| 社区 | `GET/POST /community/posts/{postId}/replies` | `…ListReplies` / `…CreateReply` | 匿名/可选 A；A | —；`Idempotency-Key` |
| 社区 | `POST /community/posts/{postId}/submissions` | `…RevisePost` | A | `Idempotency-Key` + 正文 `expectedRevision` |
| 社区 | `DELETE /community/replies/{replyId}` | `…DeleteReply` | A | `Idempotency-Key` |
| 社区 | `GET /community/me/posts` | `…ListMyPosts` | A | — |
| 社区 | `GET /community/me/posts/{postId}` | `…GetMyPost` | A | — |
| 社区 | `GET /community/me/drafts/{draftId}/submission` | `…GetDraftSubmission` | A | — |
| 社区 | `GET /community/me/context` | `…GetContext` | A | — |
| 社区 | `GET /community/topics` | `…SearchTopics` | 匿名/可选 A | — |
| 社区 | `GET /community/topics/{topicId}/posts` | `…ListTopicPosts` | 匿名/可选 A | — |
| 社区 | `POST /community/me/drafts/{draftId}/image-reservations` | `…ReserveImages` | A | `Idempotency-Key` |
| 社区 | `POST /community/me/drafts/{draftId}/image-reservations/{imageId}/completion` | `…CompleteImage` | A | `Idempotency-Key`（形状） |
| 社区 | `POST /community/me/drafts/{draftId}/image-cancellations` | `…CancelImages` | A | `Idempotency-Key` |
| 社区 | `POST /community/posts/{postId}/image-grants` | `…GrantImageReads` | 匿名/可选 A | 安全动作（无） |
| 社区 | `GET /community/images/{imageId}/{variant}` | `…ReadImageBytes` | 图票 | — |
| 社区 | `GET/POST /community/reports` | `…ListReports` / `…Report` | A+维护角色；A | —；`Idempotency-Key` |
| 社区 | `GET /community/reports/{reportId}` | `…GetReport` | A+维护角色 | — |
| 社区 | `POST /community/reports/{reportId}/resolution` | `…ResolveReport` | A+维护角色 | `Idempotency-Key` + 正文 `expectedTargetRevision` |

`…` 均为 `precisionSpeedCommunity`。

## 三、配置对应

| 契约字段 | 配置键 | 默认 |
| --- | --- | --- |
| `budget.downloadMaxBytes` | `settings.products.precision_speed.budget.download_max_bytes` | 10000000000 |
| `budget.uploadMaxBytes` | `…budget.upload_max_bytes` | 1000000000 |
| `budget.downloadMaxMs` / `uploadMaxMs` | `…budget.download_max_ms` / `upload_max_ms` | 10000 |
| `maxDownloadBps` | `…results.max_download_bps` | 8000000000 |
| `maxUploadBps` | `…results.max_upload_bps` | 800000000 |
| `maxLatencyMs` | `…results.max_latency_ms` | 6000 |
| `retentionMs`（同时是提交窗） | `…results.retention_ms` | 2592000000 |
| `maxFutureSkewMs` | `…results.max_future_skew_ms` | 300000 |
| `guestTtlMs` / `claimTicketTtlMs` / `receiptTtlMs` | `…results.guest_ttl_ms` / `claim_ticket_ttl_ms` / `receipt_ttl_ms` | 86400000 / 86400000 / 604800000 |
| `reportingEnabled` | `…results.reporting_enabled` | `true` |

已删除：`max_submit_age_ms`（提交窗等于 `retention_ms`）。前端只读候选下发的 `budget`，不写死上限。

## 四、统一规范审计（摘要）

完整表见 [`design.md`](../../../openspec/changes/archive/2026-12-07-finalize-precision-speed-api/design.md#统一规范审计)。摘要：

| 维度 | 统一结果 |
| --- | --- |
| operationId | 全部 `precisionSpeed*`，社区带 `Community` 子前缀 |
| 分页 | `{items,nextCursor,asOfMs}`；`limit` 1–50 默认 20；末页 `nextCursor:null`；坏游标 `422` + `kind:"cursor_invalid"` |
| 错误 | 13 个闭集 `code`；冲突 `409 conflict`+`kind`；未交付 `501 not_implemented`；`Issue={field,reason,index?,key?}` |
| 幂等 | 除 save 用 `resultId` 外均 `Idempotency-Key`（规范 UUID v4）；有正文版本前置在正文，`DELETE` 在头 |
| 时间 | 全部 `*Ms`，安全整数毫秒 |
| 认证 | `sessionBearer` / `precisionGuest` / `imageTicket`；A/G 不降级；公开读可选 A |
| 信封 | 裸对象；成绩域写操作统一 `Receipt{outcome:applied|unresolved|disabled}`，社区域用 `200/201/202` 区分重放/新建/待审 |
| 单位 | 速率 `*Bps`（bit/s），字节 `*Bytes`，时长 `*Ms`；结果版本 `resultRevision` |

## 五、实现差距（按批次）

完整清单与文件行号见 [`gaps.md`](../../../openspec/changes/archive/2026-12-07-finalize-precision-speed-api/gaps.md#实施差距清单)。

| 批次 | 主题 | 代表差距 |
| --- | --- | --- |
| A | 数值与配置（已交付 `86c2bb6`） | 预算 10,000,000,000／1,000,000,000 B，总量 11,000,000,000 B；读数上限 8,000,000,000／800,000,000 bit/s；提交窗等于 `retention_ms` |
| B | `intent`（已交付 `d8f9618`） | `SaveBody` 带 `intent: auto\|explicit`；显式记录绕过部署开关但仍受资格判定 |
| C | 游客凭证与认证（已交付 `cd63c46`） | `POST /results/guest-credentials` 匿名签发；`Authorization: PrecisionGuest` 双认证；认领已实现 |
| D | 附件 `scoreReport`（已交付 `8221776`） | 成绩域狭接口 + 提交校验 + 公开 `attachment` 快照；快照不可变 |
| E | 错误与响应（已交付 `34e8fb0`） | 409 统一 `conflict`+`kind`；社区未交付 `501`；`disabled` 为 `Receipt` 变体；话题搜索带 `asOfMs` |
| F | 命名与幂等（已交付 `0d82f2f`） | 动作键 UUID v4；删 `X-Mutation-Started-At-Ms`；`resultRevision`；`CursorPage` |
| G | OpenAPI/Bruno/文档 | `openapi.json`、Bruno 断言、README/wiki/配置参考未同步 |

## 六、前端盲接自检

| 场景 | 仅凭契约能否完成 | 说明 |
| --- | --- | --- |
| 测速结束 → 保存成绩 | 能 | 候选 `budget`、`Summary` 单位、`intent`、`disabled`、`result_ineligible` 均有定义；账号路径可直接实现，游客路径先取凭证 |
| 选中记录 → 作为附件发帖 | 能 | `resultRevision` 来源、`scoreReport` 形状、`revision_conflict`、`attachment` 投影、未交付 `501` 都明确 |
| 游客取凭证 → 保存 → 登录 → 认领 | 能 | 凭证头、挑战、短票、`claim_conflict`、首个绑定不可改绑都写明 |
| 读榜单 → 分页 | 能 | `limit/cursor/nextCursor/asOfMs`、排序键、匿名、无节点字段 |
| 错误码 → 用户文案 | 能 | 契约 1.4 逐行给出 HTTP、`code`、含义、文案、恢复动作；`kind` 闭集另列 |

## 七、需用户裁决的事项

| # | 事项 | 契约采用的推荐值 |
| --- | --- | --- |
| U0 | T79 曾按 1 GiB/100 MiB 合入，本契约按 10,000,000,000 B/1,000,000,000 B 定稿 | 以契约为准，批次 A 已按契约替换 T79 默认值（`86c2bb6`） |
| U1 | `intent:"explicit"` 是否也绕过 30 天提交窗 | 只绕过 `reporting_enabled`，资格判定仍适用 |
| U2 | 删除 `X-Mutation-Started-At-Ms` | 删除，服务端时钟 + `receipt_ttl_ms` |
| U3 | 结果版本改名 `revision`→`resultRevision`、删除头改 `X-Expected-Result-Revision` | 采用 |
| U4 | operationId 全局加 `precisionSpeed` 前缀 | 采用 |
| U5 | 409 顶层码统一为 `conflict` + `kind` | 采用 |
| U6 | 游客凭证与认领短票 TTL 保持 1 天 | 保持 |

## 八、平台通用接口的规范问题（只记录，不改）

| # | 问题 | 位置 | 影响 |
| --- | --- | --- | --- |
| P1 | 平台 `Page<T>` 页码协议与产品游标协议并存 | `src/dtos/common.rs` | 客户端需两个分页器 |
| P2 | 查询错误 `{field:"query",key,reason}` 与正文 `{field,reason,index?}` 两种子形态 | `src/platform/query.rs` | 客户端需兼容可选 `key` |
| P3 | `ApiError.details` 是 `unknown`，无共享 `Issue` schema | `src/dtos/common.rs` | OpenAPI 丢失 `issues[]` 结构 |
| P4 | 没有产品自定义安全方案的注册点 | `src/openapi.rs` | `precisionGuest` 只能逐路径声明 |
| P5 | `Page<T>` 与产品游标页同名 | `src/dtos/common.rs` | 生成 schema 需消歧名 |
| P6 | 公开入口不继承 `x-request-id`，其它接口继承 | `src/middleware/access_log.rs` | 跨入口日志关联不一致 |
| P7 | 私有文件上传是 multipart、无 Bearer、`204` 只表示暂存 | `src/controllers/platform/private_files.rs` | 社区配图需两段式实现 |

## 九、相关文档

- 使用说明：[`docs/wiki/precision-speed.md`](../../wiki/precision-speed.md)
- 接口总览：[`docs/api/README.md`](../../api/README.md)
- 现有接入报告：[`api-integration-audit.md`](../../miniapps/precision-speed/api-integration-audit.md)
- 设计决策记录：[`decisions-2026-12-02.md`](../../miniapps/precision-speed/decisions-2026-12-02.md)
