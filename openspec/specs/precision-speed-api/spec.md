# precision-speed-api Specification

## Purpose

precision-speed 全部 HTTP 接口的统一契约：命名、字段、分页、错误与版本语义的单一规范来源。它约束实现、OpenAPI 文档、Bruno 用例与小程序调用四者一致，避免同一行为在仓库里出现第二份定义或旧字段别名。

## Requirements

### Requirement: 单一规范来源与统一命名

precision-speed 的全部 HTTP 接口 MUST 由 `openspec/changes/finalize-precision-speed-api/contract.md` 单一来源定义。
其他文档 MUST 只引用该契约，不得重定义同一行为。全部 precision-speed 操作的 `operationId` MUST 使用
`precisionSpeed.<资源>.<动作>` 点号命名空间，社区段 MUST 使用 `precisionSpeed.community` 子命名空间；JSON 字段 MUST lowerCamelCase，
请求体 MUST `deny_unknown_fields`；同一概念 MUST 只用一个字段名，结果私有版本 MUST 叫 `resultRevision`，
公开槽版本 MUST 叫 `publicationRevision`，社区帖子/回复版本 MUST 叫 `revision`。

#### Scenario: 文档与实现都以契约为准

- **WHEN** 实现、OpenAPI、Bruno 用例或前端调用与契约文本不一致
- **THEN** 以契约为准修正实现或文档，不新增第二份规范文本，也不保留旧字段别名

#### Scenario: 同名不同义的字段被拆开

- **WHEN** 客户端同时读取成绩与社区响应
- **THEN** 成绩版本字段是 `resultRevision`（不透明字符串），社区帖子版本是 `revision`（正整数），两者不得互用

### Requirement: 统一分页

所有返回 `items` 的列表 MUST 返回 `{items,nextCursor,asOfMs}`；`limit` MUST 为 1–50、默认 20；
`nextCursor` MUST 始终存在、末页为 `null`；`asOfMs` MUST 始终存在。游标 MUST 是 base64url(JSON) 不签名令牌，
MUST 绑定列表作用域；作用域不符、超长或损坏 MUST 返回 `422 invalid_input` 且 `details.kind = "cursor_invalid"`。
话题搜索是搜索而非分页列表，MUST 返回 `items`、`asOfMs`、`exactTopicId`，MUST NOT 返回 `nextCursor`。

#### Scenario: 末页与坏游标

- **WHEN** 客户端读到最后一页，或回传一个属于别的列表的游标
- **THEN** 末页 `nextCursor` 为 `null`；坏游标返回 `422 invalid_input` 且 `details.kind = "cursor_invalid"`，
  客户端从首屏重读

#### Scenario: 话题搜索带快照时点

- **WHEN** 客户端调用 `GET /community/topics?query=…`
- **THEN** 响应含 `items`、`asOfMs`、`exactTopicId`，不含 `nextCursor`；`limit` 接受 1–50、默认 20

### Requirement: 统一错误信封与状态映射

所有错误响应 MUST 为 `{code,message,details}`，`code` MUST 取自契约 1.4 的闭集。冲突 MUST 用
`409 conflict` 加 `details.kind`；字段问题 MUST 用 `422 invalid_input` 加 `details.issues[]`；
能力未交付 MUST 用 `501 not_implemented`；审核拒绝 MUST 用 `422 content_rejected`；
`Issue` MUST 为 `{field,reason,index?,key?}`，查询问题 `field = "query"` 并带 `key`。
`Retry-After` MUST 只随 `429` 出现；`405` MUST 带 `Allow`。

#### Scenario: 能力未交付与输入错误分开

- **WHEN** 客户端在发帖请求里携带尚未交付的 `scoreReport`
- **THEN** 返回 `501 not_implemented`，`details.issues[]` 回显 `{field:"scoreReport",reason:"unsupported"}`，
  不返回 `422 invalid_input`，不静默丢弃字段

#### Scenario: 冲突细分

- **WHEN** 写操作的同键请求摘要不同，或版本前置条件不匹配
- **THEN** 分别返回 `409 conflict` 且 `details.kind` 为 `idempotency_conflict` 或 `revision_conflict`

### Requirement: 统一幂等与并发

除 `PUT /me/results/{resultId}` 用路径 `resultId` 作幂等键外，所有写操作 MUST 带规范小写 UUID v4 的
`Idempotency-Key`；非规范值 MUST `422`。同键同摘要 MUST 返回原效果（首次 `201` 的重放为 `200`），
同键异摘要 MUST `409 conflict` + `idempotency_conflict`。有正文时版本前置条件 MUST 放正文；
无正文的 `DELETE` MUST 放请求头。服务端 MUST NOT 接受 `X-Mutation-Started-At-Ms`。

#### Scenario: 重放与改摘要

- **WHEN** 客户端用同一 `Idempotency-Key` 重发同一请求，或改掉请求内容重发
- **THEN** 前者得到原效果（创建重放为 `200`），后者得到 `409 conflict` + `idempotency_conflict`

#### Scenario: 无正文删除的版本前置

- **WHEN** 客户端删除本人成绩或帖子
- **THEN** 分别用 `X-Expected-Result-Revision`、`X-Expected-Revision` 传当前版本，版本不符得到
  `409 conflict` + `revision_conflict`

### Requirement: 认证方案与挑战

OpenAPI MUST 声明 `sessionBearer`、`precisionGuest`、`imageTicket` 三个安全方案。A/G 路由 MUST 任选其一且不降级；
缺凭据的 401 MUST 声明 `Bearer` 与 `PrecisionGuest`（已知模式时可只声明对应项）；AG MUST 用 A 加
`X-Precision-Guest-Token`；公开读取 MUST 声明匿名或可选 A，带无效 A MUST `401`；图票端点 MUST 只认单值
`Bearer <imageTicket>`，失败空体且不发挑战。

#### Scenario: 游客与账号不互相降级

- **WHEN** 游客路由收到无效的 `PrecisionGuest`，或账号路由收到 `PrecisionGuest`
- **THEN** 分别 `401` 且不退回匿名、不把游客当账号；挑战按 1.3 声明

#### Scenario: 公开读取带无效账号

- **WHEN** 匿名可读的榜单或社区列表带了无效 `Authorization: Bearer`
- **THEN** 返回 `401 unauthorized`，不静默按匿名返回

### Requirement: 全量上报与显式选择

所有用户（含游客）的合格成绩 MUST 上报。`PUT /me/results/{resultId}` MUST 接受
`intent: "auto"|"explicit"`，缺省 `auto`。`reporting_enabled` 默认 `true`，用户无权关闭；
`auto` MUST 受该开关约束，关闭时 MUST 返回 `Receipt` 的 `disabled` 变体且不写任何行、不占原动作键；
`explicit` MUST 绕过该开关，但仍 MUST 受数值上限、未来偏差和提交窗约束。

#### Scenario: 部署关闭只拦自动上报

- **WHEN** `reporting_enabled = false` 时分别提交 `intent:"auto"` 与 `intent:"explicit"`
- **THEN** 前者返回 `{outcome:"disabled",action:"save",key:"<resultId>"}` 且不落库；后者正常写入并返回 `applied` 回执

#### Scenario: 显式记录仍要合格

- **WHEN** `intent:"explicit"` 的记录超出 30 天提交窗或读数超过上限
- **THEN** 返回 `422 invalid_input` 且 `details.kind = "result_ineligible"`，不因显式而放宽资格

### Requirement: 提交窗等于保留期

成绩保留期 MUST 为 `retention_ms`（默认 30 天）。提交时间窗 MUST 等于保留期：
`now < completedAtMs + retention_ms`。配置 MUST NOT 再有 `max_submit_age_ms`；写入该键 MUST 被配置预检拒绝。
`retainedUntilMs` MUST 等于 `savedAtMs + retention_ms`。

#### Scenario: 提交窗与保留期同源

- **WHEN** 部署只配置 `retention_ms`，客户端提交一轮 29 天前完成的成绩
- **THEN** 仍在提交窗内并保存；`retainedUntilMs = savedAtMs + retention_ms`；配置里写 `max_submit_age_ms` 启动即失败

### Requirement: 数值上限与预算下发

候选下发的 `budget` MUST 为 `downloadMaxMs=10000`、`uploadMaxMs=10000`、
`downloadMaxBytes=10000000000`、`uploadMaxBytes=1000000000`、`totalMaxBytes=11000000000`、
`selectionMaxMs=1200`、`selectionMaxRequests=1`。成绩异常判定 MUST 为
`maxDownloadBps=8000000000`、`maxUploadBps=800000000`、`maxLatencyMs=6000`。
前端 MUST NOT 写死预算上限，MUST 只按 Hub 下发的 `budget` 执行；用户可见读数保持 Mbps，由前端换算。
所有部署档（含 Web 预览）MUST 配齐同一组 `settings.products.precision_speed` 键。

#### Scenario: 预算与读数上限成对

- **WHEN** 客户端读取候选并执行测速
- **THEN** 候选 `budget` 给出 10 秒 / 10,000,000,000 B / 1,000,000,000 B / 11,000,000,000 B，客户端按「时长或流量先到先停」停止；
  超过 8,000,000,000 或 800,000,000 bit/s 的成绩被判 `result_ineligible`

### Requirement: 游客凭证与认领

系统 MUST 提供匿名 `POST /guest-credentials`，返回 `201 {guestToken,expiresAtMs}`；`guestToken` MUST 高熵、
不透明、有界、绑定 Hub 环境与应用 UUID。游客成绩 MUST 以游客主体保存，MUST 通过 `PrecisionGuest` 读取和删除。
认领 MUST 经 `POST /me/results/{resultId}/claim-preview` 与 `PUT /me/results/{resultId}/claim`，
MUST 同时具备当前账号 A、`X-Precision-Guest-Token`、短票和 `Idempotency-Key`；首个有效账号绑定 MUST 永久不可改绑。

#### Scenario: 游客先保存后认领

- **WHEN** 游客取凭证、保存成绩、随后登录并请求认领预览与确认
- **THEN** 预览返回短票与当前版；确认返回 `applied` 回执；其他账号用同一游客凭据 MUST 得到 `409 conflict` + `claim_conflict`

#### Scenario: 未交付时如实拒绝

- **WHEN** 当前部署尚未实现游客凭证或认领
- **THEN** 相关路由返回 `501 not_implemented` 或 `404`，不得伪造成功、不得把游客成绩静默归给账号

### Requirement: 发帖附件 scoreReport

发帖与修订 MUST 接受可选 `scoreReport: {resultId, expectedRevision}`；`expectedRevision` MUST 是成绩的
`resultRevision`，不解析为数字。成绩域 MUST 只向同应用、当前已登录本人、未删除未过期的私存记录提供事实。
公开投影 MUST 输出 `attachment: {source:"userShare", downloadBps, uploadBps, latencyMs}`，
MUST NOT 含结果/轮次 ID、节点、网络制式、IP 或设备。附件 MUST NOT 进入榜单或比较池；
帖子独立公开后，成绩撤榜、到期或删除 MUST NOT 回写帖子快照。

#### Scenario: 版本不符与跨应用

- **WHEN** 附件引用的成绩版本已变化，或记录不属于当前应用/本人
- **THEN** 版本变化返回 `409 conflict` + `revision_conflict`；不属于本人或跨应用按 `422 invalid_input` 拒绝，不暴露存在性

#### Scenario: 不暴露节点

- **WHEN** 读取榜单或带附件的帖子公开投影
- **THEN** 响应不含任何节点字段；`source` 统一为 `userShare`

### Requirement: 客户端可盲接

契约 MUST 让只读契约与 `docs/api/openapi.json` 的工程师写出：测速→保存、选记录→附件发帖、游客取凭证→保存→登录→认领、
读榜单→分页，以及把每个错误码映射到用户可见文案。任何需要读源码才能确定的行为 MUST 补进契约。

#### Scenario: 五个盲接场景

- **WHEN** 前端只读契约与 OpenAPI
- **THEN** 五个场景都能写出完整调用与错误处理；已设计未实现的操作有明确的当前返回与能力探测方式
