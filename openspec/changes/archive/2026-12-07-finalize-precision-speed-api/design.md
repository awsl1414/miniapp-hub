# Design

## Context

precision-speed 的 HTTP 接口由四组控制器和两份 DTO 树分别演进：公开读取、成绩与榜单、社区文字、
社区配图与举报。四组在不同阶段交付，各自形成了命名、分页、错误、幂等和认证的局部约定。
用户已裁定若干产品规则（全量上报、显式选择必传、测速完即上传、30 天保留、新数值上限、前端只读预算、
Web 预览配齐配置），但实现与设计文档之间仍有缺口。本变更只改设计与规格，不改实现代码。

## Goals / Non-Goals

- Goals：给出一份可盲接的唯一契约；把四组的通用约定统一成一套；列出与当前代码的全部差距并按批次实施。
- Non-Goals：不实现接口；不重新设计平台通用接口；不改变用户已裁定的产品规则；不引入兼容分支。

## Decisions

### D1 唯一来源

`openspec/changes/finalize-precision-speed-api/contract.md` 是唯一规范来源。
`docs/miniapps/precision-speed/api-contract.md` 是面向实现的索引与差距参考，只引用、不重定义。
理由：OpenSpec 变更记录设计动机与验收，契约本体需要一处可逐条引用的规范文本；docs 页面向实现者，
需要快速索引和当前差距。两份文件职责不同，避免同一规范在两处维护。

### D2 operationId 统一前缀

全部 precision-speed 操作以 `precisionSpeed` 开头；社区段保留 `precisionSpeedCommunity` 子前缀。
平台通用操作沿用平台裸动词命名。
理由：多小程序后端里 operationId 必须全局唯一；产品前缀避免未来接入新小程序时与通用动词冲突，
也让生成的客户端按产品分组。

### D3 分页统一

所有列表返回 `{items,nextCursor,asOfMs}`；`limit` 1–50 默认 20；`nextCursor` 始终存在、末页为 `null`；
游标是 base64url(JSON) 不签名令牌，作用域绑定；话题搜索是搜索，返回 `items/asOfMs/exactTopicId`，没有 `nextCursor`。
理由：四组原本已有两种分页协议（平台 `Page<T>` 的页码协议与 precision-speed 的游标协议），
precision-speed 内部又出现 `limit` 上限 20/50 混用、话题搜索缺 `asOfMs`。统一到游标协议后，客户端只需一个分页器。

### D4 错误统一

`code` 收敛为 13 个闭集取值；域内细分放进 `details.kind`；字段问题放进 `details.issues[]`；
能力未交付统一 `501 not_implemented`；冲突统一 `409 conflict` + `kind`。
理由：现状是成绩用具体 409 码（`idempotency_conflict` 等），社区用通用 `conflict` + `details.kind`；
社区把「能力未交付」放在 `422 not_implemented`，成绩放在 `501`；游标错误一边 `invalid_input` 一边 `cursor_invalid`。
统一后客户端按状态码分支、按 `kind` 细分，不再需要记住两套码表。

### D5 幂等与并发

除 `PUT /me/results/{resultId}` 用资源 id 作幂等键外，所有写操作要求规范小写 UUID v4 的 `Idempotency-Key`；
有正文时版本前置条件放正文，无正文的 `DELETE` 放请求头；删除 `X-Mutation-Started-At-Ms`。
理由：社区允许任意 1–128 可打印字符的动作键，成绩要求规范 UUID v4；社区用客户端动作时间头做窗口，
成绩用服务端时钟加 `receipt_ttl_ms`。统一到「服务端时钟 + 规范 UUID」后，动作窗口只有一处表达，
客户端也不能用任意字符串污染幂等索引。

### D6 认证声明

三个安全方案：`sessionBearer`（A）、`precisionGuest`（G）、`imageTicket`；AG 用 `sessionBearer` 加认领专用头；
公开读取声明匿名或可选 A；图票端点只认单值 Bearer 图票。
理由：成绩设计已经区分 A/G/AG，但 OpenAPI 只声明了 `sessionBearer`，游客路径未发布；
社区公开读取与话题搜索的 `security` 声明不一致。统一声明后，客户端和 OAS 生成器能直接看出每个操作的凭据要求。

### D7 回执统一

成绩域写操作成功返回 `Receipt`，`outcome ∈ {applied,unresolved,disabled}`；`disabled` 只用于 save。
社区域写操作返回各自领域对象，用 `200/201/202` 区分重放、新建与待审，不包 `Receipt`。
理由：现状 save 返回 `Receipt` 或裸 `{outcome:"disabled"}`，两种形状没有共同判别字段；
社区已经用状态码表达重放与新建，套一层 `Receipt` 只会重复同一信息。统一后，成绩域一个判别联合，
社区域一个状态码规则。

### D8 字段命名

结果私有版本改名 `resultRevision`；公开槽版本保留 `publicationRevision`；社区帖子/回复版本保留数值 `revision`；
时间统一 `*Ms`，速率统一 `*Bps`（bit/s），字节统一 `*Bytes`。
理由：`revision` 在成绩 DTO 里是不透明字符串、在社区 DTO 里是正整数，同名不同类型最容易误用。
按资源改名为 `resultRevision` 后，每个名字只有一个类型。

### D9 不暴露节点

榜单 `PublicItem` 与帖子附件 `attachment` 都不含节点字段；`source` 统一为 `userShare`。
理由：用户裁定 D-06「榜单不暴露节点，小程序没有任何地方要暴露测速节点」。旧设计文档里的
`nodeId`/`nodeLabel` 与附件 `source:"userShared"` 作废。

### D10 附件字段

发帖与修订使用 `scoreReport: {resultId, expectedRevision}`；`expectedRevision` 是该成绩的 `resultRevision`；
公开投影只给 `attachment` 快照。
理由：任务把该字段命名为 `scoreReport`；旧设计文档的 `attachment` 字段名作废。
`expectedRevision` 复用成绩的私有版本，不引入第二套令牌。

### D11 数值与配置

预算下行 10,000,000,000 B、上行 1,000,000,000 B、合计 11,000,000,000 B；
异常判定 `max_download_bps = 8,000,000,000`、`max_upload_bps = 800,000,000`；
提交时间窗等于 `retention_ms`，删除 `max_submit_age_ms`。
理由：用户裁定。预算与速率上限满足 `bytes = bps × 10 s ÷ 8`，前端只读 Hub 下发的 `budget`。

### D12 `intent` 只拦开关

`intent = "auto"`（缺省）受 `reporting_enabled` 约束；`intent = "explicit"` 不受开关约束，但仍受
数值上限、未来偏差和 30 天提交窗约束。
理由：用户裁定「用户显式选择的记录必定上传，不受开关约束」。开关只表达部署是否接收自动上报，
不改变一条记录自身的资格判定。

### D13 POST 状态码

首次创建或首次签发令牌 `201`；重放或只改变既有状态 `200`；带图待审 `202`。
理由：现状预留配图返回 `200`，图票和认领预览返回 `201`，社区发帖 `201/200/202`。统一规则后，
客户端可以按状态码区分「新资源」与「重放」。

## 统一规范审计

「现状 → 统一为 → 理由 → 影响面」。影响面分前端、后端、已发布数据；项目未发布，已发布数据一栏均为「无」。

| # | 维度 | 现状 | 统一为 | 理由 | 影响面 |
| --- | --- | --- | --- | --- | --- |
| A1 | operationId | 成绩/榜单/公开用裸动词（`listOwnPrecisionResults`），社区用 `precisionSpeedCommunity*` | 全部 `precisionSpeed*`，社区保留 `precisionSpeedCommunity*` | 多小程序下全局唯一、按产品分组 | 前端生成客户端改名；后端注解改名；数据无 |
| A2 | 分页信封 | 成绩/榜单/社区各自 `items/nextCursor/asOfMs`；话题搜索无 `asOfMs`；平台 `Page<T>` 是页码协议 | 统一 `{items,nextCursor,asOfMs}`；话题搜索加 `asOfMs`、无 `nextCursor` | 一个分页器覆盖全部列表 | 前端加字段；后端话题搜索加字段；数据无 |
| A3 | `limit` | 成绩/社区 1–50 默认 20；话题搜索 1–20 | 全部 1–50 默认 20 | 同一参数同一范围 | 前端放宽；后端改上限；数据无 |
| A4 | `nextCursor` | 始终存在，末页 `null`（成绩/社区一致） | 保持：始终存在，末页 `null` | 客户端无需区分「缺字段」与「末页」 | 无 |
| A5 | 游标错误 | 成绩 `422 invalid_input`；社区 `422 cursor_invalid` | `422 invalid_input` + `details.kind:"cursor_invalid"` | 错误码闭集，细分放 `kind` | 前端按 `kind` 分支；后端改映射；数据无 |
| A6 | 409 码 | 成绩 `idempotency_conflict`/`revision_conflict`/`claim_conflict`；社区 `conflict`+`kind` | `409 conflict` + `details.kind` | 一个状态一个码，`kind` 可扩展 | 前端按 `kind`；后端改码；数据无 |
| A7 | 能力未交付 | 成绩 `501 not_implemented`；社区 `422 not_implemented` | `501 not_implemented`（字段级带 `issues[]`） | 未交付不是用户输入错误 | 前端按 501 隐藏入口；后端改状态码；数据无 |
| A8 | `media_invalid`/`content_rejected` | 社区把 `media_invalid` 当顶层码，`content_rejected` 当顶层码 | `media_invalid` 降为 `422 invalid_input` 的 `kind`；`content_rejected` 保留为独立码 | 前者是字段校验，后者是用户可见的审核结论 | 前端改判定；后端改映射；数据无 |
| A9 | 查询问题形态 | 平台 `details.issues[] = {field:"query",key,reason}`；社区正文 `{field,reason,index?}` | 单一 `Issue`：`{field,reason,index?,key?}`，`field=="query"` 时带 `key` | 两种形态其实是同一结构的可选字段 | 前端按可选字段解析；后端无需改平台；数据无 |
| A10 | 幂等键格式 | 成绩规范 UUID v4；社区任意 1–128 可打印字符 | 全部规范小写 UUID v4 | 统一校验、避免任意字符串进索引 | 前端生成 v4；后端改校验；数据无 |
| A11 | 动作时间头 | 社区要求 `X-Mutation-Started-At-Ms`；成绩不需要 | 删除该头，服务端时钟 + `receipt_ttl_ms` | 客户端时间不可信，动作窗口只需一处 | 前端删头；后端删解析；数据无 |
| A12 | 版本前置条件位置 | 成绩删除/撤回用头；成绩发布用正文；社区删除帖子用查询；社区修订/处置用正文 | 有正文放正文，无正文 `DELETE` 放头；社区删除帖子查询改头 | 同一规则覆盖全部写操作 | 前端改位置；后端改解析；数据无 |
| A13 | 结果版本字段名 | 成绩 `revision`（不透明字符串）；社区 `revision`（正整数） | 成绩改 `resultRevision`；社区保留 `revision` | 同名不同类型最易误用 | 前端改字段；后端改 DTO；数据无 |
| A14 | 认证声明 | 成绩只声明 `sessionBearer`；社区公开读 `security((),("sessionBearer"))`；话题搜索只 `security(())` | 三个方案，按 1.3 矩阵声明；公开读统一匿名或可选 A | 客户端和生成器能直接看出凭据 | 前端改调用；后端加 OAS 方案；数据无 |
| A15 | 成功信封 | 裸对象；save 另有一种裸 `{outcome:"disabled"}` | 裸对象；save 也走 `Receipt` 的 `disabled` 变体 | 一个判别联合 | 前端改判别；后端改序列化；数据无 |
| A16 | POST 状态码 | 预留配图 `200`；图票/认领预览 `201` | 首次创建/签发 `201`，重放/状态变更 `200`，待审 `202` | 客户端按状态码区分新资源与重放 | 前端改判定；后端改状态；数据无 |
| A17 | 公开项节点字段 | 代码无节点字段；旧设计文档有 `nodeId`/`nodeLabel` | 契约明确不含节点字段 | 用户裁定 D-06 | 前端不展示；后端不改；数据无 |
| A18 | 附件 `source` | 设计文档 `userShared`；榜单 `userShare` | 统一 `userShare` | 同一含义一个枚举值 | 前端改判定；后端改常量；数据无 |
| A19 | 附件字段名 | 设计文档 `attachment:{resultId,expectedRevision}`；代码/任务 `scoreReport` | `scoreReport:{resultId,expectedRevision}` | 任务命名优先，避免两个名字 | 前端改字段；后端改 DTO；数据无 |
| A20 | `Page` 类型名 | 平台 `Page<T>`（页码）与社区 `Page<T>`（游标）同名 | 社区改名 `CursorPage<T>` | 生成 schema 名不冲突 | 前端生成类型改名；后端改类型名；数据无 |
| A21 | `max_submit_age_ms` | 独立配置 1 小时 | 删除，提交窗 = `retention_ms` | 用户裁定「测速完即上传」 | 前端无；后端删配置；数据无 |
| A22 | 预算字节 | 下行 1 GiB、上行 100 MiB | 下行 10,000,000,000 B、上行 1,000,000,000 B | 用户裁定 | 前端按预算执行；后端改常量/配置；数据无 |
| A23 | 读数上限 | 下行/上行各 1,000,000,000 bit/s | 下行 8,000,000,000、上行 800,000,000 bit/s | 用户裁定 | 前端无；后端改默认；数据无 |
| A24 | 保存请求 | `SaveBody = {summary}` | 增加 `intent`，缺省 `auto` | 用户裁定显式选择必传 | 前端传 `intent`；后端加字段；数据无 |
| A25 | 游客凭证 | 设计有、路由无 | `POST /results/guest-credentials` | 用户裁定游客也上报 | 前端先取凭证；后端加路由；数据无 |
| A26 | 附件交付状态 | 携带即 `422 not_implemented` | 目标为可用；未交付期间 `501 not_implemented` | 能力未交付语义统一 | 前端按 501 隐藏；后端先改码后实现；数据无 |

## 前端盲接自检

判据：只读 `contract.md` 与 `docs/api/openapi.json`，不读源码，能否写出调用代码。

| 场景 | 结论 | 依据 |
| --- | --- | --- |
| 测速结束 → 保存成绩 | 能 | 候选给出 `budget` 与端点；`Summary` 字段与单位明确；`PUT /me/results/{resultId}` 的 `intent`、幂等、`disabled`、`422 result_ineligible` 都有定义；账号路径可直接实现。游客路径需先调 `guest-credentials`，契约已给形状。 |
| 选中记录 → 作为附件发帖 | 能 | `GET /me/results` 给出 `resultRevision`；`scoreReport:{resultId,expectedRevision}` 与版本冲突码明确；公开投影 `attachment` 字段明确；未交付时 `501` 的字段级 `issues[]` 明确。 |
| 游客拿凭证 → 保存 → 登录 → 认领 | 能 | `guest-credentials` → `PrecisionGuest` 保存 → `claim-previews` → `claim` 的顺序、凭据头、挑战、短票字段和冲突码都在契约里。 |
| 读榜单 → 分页 | 能 | `limit`/`cursor`/`nextCursor`/`asOfMs` 与排序键明确；匿名、无节点字段明确。 |
| 每个错误码 → 用户文案 | 能 | 1.4 的错误码表逐行给出 HTTP、`code`、含义、客户端文案和恢复动作；`kind` 闭集另列。 |

补充：契约中凡「已设计未实现」的操作都标注了当前返回（`501` 或 `404`），前端可先做能力探测或按开关隐藏，
不需要读源码判断。

## 需用户裁决的事项

以下取舍改变客户端可观察契约。契约已按推荐值写定；若用户不同意，按此表回改。

| # | 事项 | 推荐 | 影响 |
| --- | --- | --- | --- |
| U0 | T79 刚按「下行 1 GiB、上行 100 MiB」合入默认值，本契约按用户裁定的「下行 10,000,000,000 B、上行 1,000,000,000 B」定稿 | 以本契约为准，批次 A 回滚 T79 的默认值与 schema 上界 | 单轮流量显著增大；节点侧需能承受 |
| U1 | `intent:"explicit"` 是否也绕过 30 天提交窗 | 只绕过 `reporting_enabled`；资格判定（数值上限、未来偏差、30 天窗）仍适用 | 若显式记录可超过 30 天，需另定保留语义 |
| U2 | 删除 `X-Mutation-Started-At-Ms` | 删除，服务端时钟 + `receipt_ttl_ms` | 社区客户端删头；动作窗口语义不变 |
| U3 | 结果版本改名 `revision`→`resultRevision`、删除头改 `X-Expected-Result-Revision` | 采用 | 成绩客户端与 Bruno 用例改名 |
| U4 | operationId 全局加 `precisionSpeed` 前缀 | 采用 | 生成客户端改名 |
| U5 | 409 顶层码统一为 `conflict` + `kind` | 采用 | 成绩客户端从具体码改为读 `kind` |
| U6 | 游客凭证与认领短票 TTL 保持 1 天 | 保持 | 产品策略；改变只影响 `guest_ttl_ms`/`claim_ticket_ttl_ms` |

## 平台通用接口的规范问题（只记录，不改）

| # | 问题 | 位置 | 影响 | 建议归属 |
| --- | --- | --- | --- | --- |
| P1 | 两套分页协议：平台 `Page<T>` 用 `page/pageSize/totalPages/totalItems`，precision-speed 用 `items/nextCursor/asOfMs` | `src/dtos/common.rs` | 客户端要为平台接口和产品接口各写一个分页器 | 平台 |
| P2 | 查询错误 `details.issues[]` 用 `{field:"query",key,reason}`，正文错误用 `{field,reason,index?}` | `src/platform/query.rs` | 同一信封两种子形态，客户端需兼容可选 `key` | 平台 |
| P3 | `ApiError.details` 是 `unknown`，没有共享的 `Issue` schema | `src/dtos/common.rs` | OpenAPI 无法表达 `issues[]` 结构，生成类型丢失 | 平台 |
| P4 | 只有 `sessionBearer` 与 `imageTicket` 两个安全方案，没有通用的产品自定义 scheme 注册点 | `src/openapi.rs` | 产品要加 `precisionGuest` 只能在自己的路径上重复声明 | 平台 |
| P5 | `Page<T>` 类型名与产品游标页同名，生成 schema 名冲突 | `src/dtos/common.rs` | 生成客户端出现 `Page_PostSummary` 之类的消歧名 | 平台 |
| P6 | 公开入口不继承调用方 `x-request-id`，其它接口继承 | `src/middleware/access_log.rs` | 客户端跨入口关联日志时行为不一致 | 平台 |
| P7 | 私有文件上传是 multipart、无 Bearer、`204` 只表示暂存 | `src/controllers/platform/private_files.rs` | 社区配图上传要按「先 grant 后 file」两段式实现，产品侧需文档化 | 平台（已引用） |

## Risks / Trade-offs

- 统一动作键为 UUID v4 会让社区客户端生成逻辑变化；但项目未发布，且规范 UUID 已在成绩路径验证。
- 删除客户端动作时间头依赖服务端时钟单调可信；服务端本来就用可信时点做写入判定，风险不新增。
- 附件 `scoreReport` 依赖成绩域与社区域的同事务狭接口；在实现前保持 `501`，不会静默丢字段。
- 预算从 1 GiB/100 MiB 改为 10 GB/1 GB 会显著增加单轮流量；这是用户裁定，客户端按 `budget` 执行，节点侧需能承受。

## Migration Plan

项目未发布，直接替换合同：删除 `max_submit_age_ms` 配置键、删除 `X-Mutation-Started-At-Ms` 解析、
把社区 `Page` 改名 `CursorPage`、把成绩 `revision` 改名 `resultRevision`。不保留旧字段或旧路径别名。
配置里再写已删除的键按未知键拒启。

## Open Questions

无。产品规则由第 4 节（任务）与 D-06/D-07/D-10 给定；本设计只处理统一与差距。
