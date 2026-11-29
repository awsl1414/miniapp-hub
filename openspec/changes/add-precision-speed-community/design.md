# Design

## Context

Hub `dev@68ab7ae` 的 `miniapp-sessions` 已有登录、本人身份查询、当前会话撤销、应用绑定、可复用的 `Sessions::resolve` / `EnabledApp::find` 和统一错误。会话响应无昵称或维护角色，`EnabledApp::find` 只返回用户 ID；令牌是 Hub Bearer，不具有旧云调用的每次宿主账号配对语义。`src/miniapps/precision_speed/mod.rs` 没有社区实现。

参考小程序仓库 `28f9f49`，取证路径均相对该仓库：

| 证据 | 观察结果 |
| --- | --- |
| `openspec/changes/add-mini-program-experience/specs/network-community/spec.md`、同变更 `cloud-delivery.md` 的社区合同、事务、分页、审核和留存 | 20 个 RPC 业务操作与独立字节/微信回调入口。历史 ADR 的交付矩阵不能当成当前运行状态；最终字段以 `shared/cloud/{community,community-author,topics,media,moderation}.ts` 和服务为准。例：新增与重提共一个 RPC，未公开删除有 `unpublishedOnly`，原样重试/复用附件有专门标志。 |
| `server/modules/{community,community-author,moderation,community-topics,community-media,community-media-review}/`、`server/adapters/cloudbase/{business,media-http}/` | 已有文字和富内容 RPC 装配、状态/投影/幂等、主题聚合、处理租约、验签收件和按次授权，不只是接口草案。纯文字装配拒绝富字段；完整装配以注入能力扩展。Hub 不复制部署包。 |
| `src/pages/{community,moderation}/`、`src/features/{community,community-author,community-hashtags,community-media,moderation}/`、`src/platform/wechat/community-*.ts` | 页面/工厂已经分离传输；作者草稿和写确认使用旧昵称及会话标识识别账号；举报按钮依赖 `canModerate`。图片经宿主上传/下载及预览。适配须同时接社区身份，不能只替换 URL。 |
| `tests/{community-text,community-author,cloud-community-route,moderation,cloud-topics,cloud-media-http,community-media-server,community-media-review,community-media-wechat}/`，配图/话题变更的 `tasks.md` | 代码和本地回归证据覆盖隐私、计数、回滚、乱序和微信宿主替身；上游记录部分 DevTools 沙箱/构建通过。现有文档只证明历史上能列出目标环境；目标微信审核、对象权限、跨实例、iOS/Android 及当前生产开启状态皆未独立核验。本变更不访问云或真机。旧游客 RPC 仍经微信可信宿主校验，Hub 匿名 GET 不具备该前置条件，因此不依赖微信上下文限频或访问保护。旧字节路径是 `GET /v1/community/image/{imageId}/{variant}`，旧回调是 `GET/POST /wechat/message`，不由客户端请求 Hub 回调。 |

## Goals / Non-Goals

- 复用当前应用和会话，完整映射现有业务语义；以稳定 HTTP 资源和隔离测试支撑分批交付。
- 不把 CloudBase 令牌、用户键、持久表或客户端运行态当作 Hub 兼容接口；不引入新认证栈、通用存储/审核框架或预测式扩展点。
- 不引入排行写入、节点探测、测速调度或生产切换作业；不修改已有会话合同或客户端默认路径。

## Decisions

### HTTP 合同与 RPC 映射

下表均相对 `/api/v1/apps/{app}/community`；`A`=可匿名（有效应用会话才附本人标记；无效会话当游客、依赖故障不伪装成游客），`U`=当前应用用户，`O`=仅本人、外人隐藏为 `404`，`M`=当前应用维护角色。`imageGrant(report)` 如同旧实现对已登录但非维护者隐藏资源并返回 `404`，维护列表/详情/处理自身则返回 `403`。响应在保留 RPC 业务字段名（camelCase、UTC 安全整数毫秒、bps/ms）的同时去掉 RPC `ok/data` 外壳；JSON DTO 不是数据库行。`Page<T>` 指此处的 `{items,nextCursor,asOfMs}`，不是 Hub 通用 DTO 的自动复用。路径实体 ID 为不透明字符串；可选字段除明示 `null` 外省略，布尔标志限定 `true` 时不可传 `false`。拒绝未知/重复字段和隐式类型转换。JSON 写使用 `application/json`；DELETE 无请求体。应用/能力先校验。匿名页锚点与会话页不通用。下表列操作特有拒绝，所有入口另适用统一错误段。

| CloudBase V1 RPC | Hub 方法与路径 | 权限、输入 | 成功输出及状态 / 特有拒绝 |
| --- | --- | --- | --- |
| `community.list` | `GET /posts` | A；`category?,cursor?,limit?` | `200 Page<PostSummary>`；仅公开；无结果为空页。 |
| `community.post` | `GET /posts/{postId}` | A；路径帖 ID | `200 PostDetail`；非公开/不存在 `404`。 |
| `community.replies` | `GET /posts/{postId}/replies` | A；路径帖 ID、`cursor?,limit?` | `200 Page<Reply>`；父帖当前公开才返回，隐藏父帖 `404`。 |
| `community.submitPost`（首发） | `POST /posts` | U；`draftId,category,title,body,imageIds,topics?,scoreReport?` | 首次公开 `201`，处理中 `202`；确认重放返回当前公开版 `200` 或当前 pending `202`。输出 `{postId,revision,submittedAtMs,state,publishedAtMs?}`；拒绝/不可用私有版本走错误；草稿键冲突 `409`。 |
| `community.submitPost`（重提） | `POST /posts/{postId}/submissions` | O；同首发字段加 `expectedRevision,reuseConfirmedAttachment?,retryUnchanged?`；`postId` 只在路径 | 新版本已公开 `201`、pending `202`，重放同首发；必须同原 `draftId`。仅 `rejected` 可修订，`reviewUnavailable` 只能按已保存的语义原样重试（首选 `retryUnchanged:true`；旧客户端未传标志但规范负载摘要一致也可接纳）；显式原样须保持分类、标题、正文和图片顺序，不传 `topics`、`scoreReport` 或复用标志，以已确认内容为准；显式复用与新报告互斥。已删除/下架/旧版本或模式不符拒绝，不复活。 |
| `community.createReply` | `POST /posts/{postId}/replies` | U；`{body}`，主帖当前公开 | `201`（重放 `200`）`{reply,replyCount}`；文字审核后写入，父帖或重放对应回复已隐藏 `404`。 |
| `community.deletePost` | `DELETE /posts/{postId}` | O；查询 `expectedRevision` 必传（正安全整数的十进制形式），`unpublishedOnly=true` 可选 | `200 {removed:true}`，回执重放同结果；版本或未公开条件冲突 `409`；非本人/缺失 `404`。已下架可在匹配版本且未限定 `unpublishedOnly` 时删除，保留案件证据引用。 |
| `community.deleteReply` | `DELETE /replies/{replyId}` | O；只需路径 ID，不伪造 RPC 没有的版本 | `200 {removed:true}`；同作者对已删除项无新增副作用；下架后本人仍可删，但不可改写既有案件结论。 |
| `community.mine` | `GET /me/posts` | U；`cursor?,limit?` | `200 Page<AuthorSummary>`，无删除项，发布时间不是此视图的排序键。 |
| `community.myPost` | `GET /me/posts/{postId}` | O；路径帖 ID | `200 AuthorDetail`；下架仅 `{postId,title,submittedAtMs,revision,state}`，删除或非本人 `404`。 |
| `community.draftStatus` | `GET /me/drafts/{draftId}/submission` | U；本人草稿键 | `200 {post:null\|{postId,revision,submittedAtMs,state,publishedAtMs?}}`；未提交/已删除无有效提交，同名的他人草稿不泄漏。 |
| `community.topicSearch` | `GET /topics` | A；`query?,limit?`（1–20，默认 20），无 cursor | `200 {items:[{topicId,name,publicPostCount}],exactTopicId?}`；非法查询 `422`，扫描预算不足 `503`，不伪造空结果。 |
| `community.topicPosts` | `GET /topics/{topicId}/posts` | A；路径 ID 与 `cursor?,limit?` | `200 Page<PostSummary> + {topic:{topicId,name,publicPostCount}}`；未知 `404`，已知零帖是 `200` 空页。 |
| `community.reserveImages` | `POST /me/drafts/{draftId}/image-reservations` | U；`images:[{localImageId,sizeBytes,mime}]`，0–9、每草稿最多九个有效槽位 | `200 {slots:[{localImageId,imageId,expiresAtMs,uploaded,uploadUrl?,formFields?}]}`；仅未封存发受限表单，旧请求重放复核租约；跨草稿/账号不可见，限额/签名过期按错误段。 |
| `community.completeImage` | `POST /me/drafts/{draftId}/image-reservations/{imageId}/completion` | O；双路径，不传对象键；空 JSON `{}` | `200 {imageId,state:'ready',expiresAtMs}`；无权限 `404`，无效字节或租约按错误段。 |
| `community.cancelImages` | `POST /me/drafts/{draftId}/image-cancellations` | U；`{imageIds}`，本草稿未绑定批次 | `200 {cancelledImageIds}`，仅确认实际标记可清理的槽位，跳过已绑定或无可撤销的项，不泄漏他人槽位。 |
| `community.imageGrant` | `POST /posts/{postId}/image-grants` | `public:A` / `mine:O` / `report:M`；`imageIds`（1–9 个不同 ID）、`variant:thumb\|full`,`view:public\|mine\|report`；仅 `report` 要求 `reportId` | `201 {token,expiresAtMs,images:[{imageId,url}]}`；没有动作键，重试只另发短授权；错版、未绑定和案件无同帖证据 `404`。案件授权针对帖子举报而非其回复举报。 |
| `community.report` | `POST /reports` | U；`{targetType:post\|reply,targetId,reason:spam\|personalInfo\|inappropriate\|other}` | `201 {result:'submitted',reportId}`，重放/重复 `200` 且区分原 `submitted` 与新动作 `duplicate`；首次对隐藏目标 `404`、对本人 `403`。 |
| `moderation.reports` | `GET /moderation/reports` | M；`state?:pending\|processed,cursor?,limit?` | `200 Page<ReportItem>`；已到证据保留期的案件不可读。 |
| `moderation.report` | `GET /moderation/reports/{reportId}` | M；路径 ID | `200 ReportDetail`；未知/已到期 `404`；按权限及当前证据返回 `imageIds`，并非全部关联图片。 |
| `moderation.takeDown` | `POST /moderation/reports/{reportId}/resolution` | M；`{expectedTargetRevision}` | `200 {reportId,state:'processed',outcome:'takenDown'\|'targetRemoved',processedAtMs}`；未处理且仍存在的目标变版 `409`，已处理返回原结论。 |
| 图片字节（非 RPC） | `GET /images/{imageId}/{variant}` | 单个 `Authorization: Bearer <image grant>`，不读会话头之外的凭据 | `200 image/jpeg` 或 `image/png`，无重定向；失效或不可见 `404`，存储暂不可用 `503`；所有响应 `Cache-Control: private, no-store`。此 `404` 无 bearer 挑战。 |
| 微信回调（非 RPC） | `GET, POST /wechat-callback` | GET `signature,timestamp,nonce,echostr`；POST 安全模式 JSON 和 `msg_signature,timestamp,nonce`；严格验签解密、接收应用、限制体积和字段 | GET 成功 `200 text/plain` 原样回显且无写入；POST 有效媒体事件持久去重后 `200 text/plain` `success`，其他已认证事件可安全确认；验签/接收方错 `403`，格式错 `400`，存储故障 `503` 不确认。无会话挑战。 |
| Hub 适配辅助读取（非旧社区 RPC） | `GET /me/context` | U；只读社区资料/当前应用维护能力，不改 `/me` | `200 {nickname:null\|string,canModerate:boolean}`；未有内容昵称为 `null`；客户端结合现有 `/me` 或登录响应的 UUID 锁定本人草稿，不能用昵称或 bearer 作长期账号键。 |

公共投影 `PostSummary={postId,category,title,excerpt,nickname,publishedAtMs,replyCount,topics,moreTopics,imageCount,coverImageId?,mine?}`，有更多隐藏标签时 `moreTopics` 是余数、否则 `false`；`PostDetail` 补 `body,imageIds,revision,attachment?`，替换为全量顺序话题，仍沿用 RPC 的摘要 `moreTopics` 值，不据此裁剪详情标签；`Reply={replyId,nickname,body,publishedAtMs,mine?}`。`AuthorSummary={postId,title,revision,submittedAtMs,state,imageCount?,coverImageId?}`，只有下架省图计数；`AuthorDetail` 非下架补 `category,body,imageIds,topics,attachment?`，已发布补 `publishedAtMs`、私有驳回/暂不可用补 `issues,revisionDraft?`。`ReportItem={reportId,targetType,preview,reason,reportedAtMs,state,outcome?}`，`ReportDetail` 补 `targetRevision,imageIds,postId?,category?,title?,body?`，被清理的证据不返回。附件固定 `{nodeLabel,source:'userShared',downloadBps,uploadBps,latencyMs,networkType}`；不返回节点未登记元数据、报告原件、设备型号、IP、OpenID、库字段或对象键。公开首图仅下载 `thumb`；文本、标签、图片和附件各有独立投影，客户端保留原有显示/排序语义。

动作请求通过 `Idempotency-Key`（不透明 1–128 字节可打印 ASCII、无空白）和 `X-Mutation-Started-At-Ms`（十进制 Unix 毫秒）承载原 `mutation`。除授权和回调，表中所有写均必传，两者不接受于 GET。以独立 `x-request-id` 关联诊断。使用业务版本而非缓存 ETag，前置条件不满足统一为 `409`；请求缺少或前置字段格式无效 `422`。重放先鉴权，负载摘要包括开始时间、路径、前置条件及规范化有业务意义的输入；不重放曾签发的过期上传 URL，也不从失败状态透出新私有内容。公开/作者/案件投影返回 `Cache-Control: no-store`。每次分页复核当前可见性，MAC 确保不可篡改，筛选与读者用不泄漏内部用户键的指纹，扫描预算最多页长 5 倍；话题搜索用字面转义并设受控候选预算，无幻读保证之外的全局快照承诺。

| HTTP / Hub `code` | 旧 RPC 适配与动作 |
| --- | --- |
| `400 bad_request`，`413 payload_too_large`，`415 unsupported_media_type`，`422 invalid_input` / `cursor_invalid` / `invalid_score` / `media_invalid` | 映射 `BAD_REQUEST` / `CURSOR_INVALID` / `INVALID_SCORE` / `MEDIA_INVALID`；从首屏重查失效游标。Hub 路径版本不支持走网关 `404`，旧适配只接受 `v:1`，其他版本本地报 `UNSUPPORTED_VERSION`。 |
| `401 unauthorized`（Bearer challenge），`403 forbidden`，`404 not_found` | 映射 `AUTH_REQUIRED` / `FORBIDDEN` / `NOT_FOUND`；公开读若发现失效不带本人标识，客户端按原规则刷新认证并从第一页重新加载，而不是重用旧游标。 |
| `409 conflict` / `request_expired` / `upload_expired` | 映射 `CONFLICT` / `REQUEST_EXPIRED` / `UPLOAD_EXPIRED`，重新读取状态后确认，或重传受影响项。 |
| `422 content_rejected`，`503 service_unavailable`（审核错误由 `details.kind=review_unavailable` 标记） | 映射 `CONTENT_REJECTED` / `REVIEW_UNAVAILABLE`；`details.issues=[{field,index?,reason}]` 使用原业务字段/零基序号和允许的原因枚举，拒绝返回原审核文本。平台中间件会归一化 5xx；B1 仅为显式白名单社区审核错误保留这一安全结构（其余 5xx 仍脱敏），不改会话响应。 |
| `429 too_many_requests`，`408 request_timeout`，`500 internal_error`，`502 bad_gateway`，`503 service_unavailable`，`504 gateway_timeout` | 限流含 `Retry-After` 并映射 `RATE_LIMITED`；其余映射 `UNAVAILABLE`，保留动作或先查草稿/目标。分类由响应状态和稳定码决定，不靠文案。适配器对 `RATE_LIMITED`、`UNAVAILABLE`、`REVIEW_UNAVAILABLE` 设 `retryable:true`，其余稳定业务错误设 `false`；传输结果未知仍视为待查证。旧样式响应的 `requestId` 取 Hub `x-request-id`，时间若适配内部需要则取响应 `Date`，缺失仅用于显示的本机时间不作为服务端业务时钟，分页及版本沿用 DTO 的实际毫秒。 |

JSON 错误沿用 `{code,message,details}`，未约定详情时 `null`。限额按应用和已认证用户/匿名应用分桶，具体受控配额在测试配置钉死，不信任客户端转发头，不等待或把匿名读当登录。无有效配置则社区默认关闭；未接入阶段的路由不注册（`404`），已注册的文字发布接口对未接入的非空图片/话题或附件返回 `422 invalid_input` 及 `unsupported` 字段问题，不承诺静默降级。客户端 Hub 模式要到完整成果联验才可选用。

### 身份、昵称和角色

沿用应用键 → 内部应用 ID → Hub 用户 UUID → 有效会话的链路。提取现有 Bearer 解析和应用解析为共用入口；应用 ID 用既有类型，媒体用最窄稳定的会话引用（可查当前存活，不能伪造、泄露或存原 bearer）；微信审核如需 OpenID，从受信的应用内身份内部只按需读取，不改公开响应，不持久化 `session_key`/UnionID，不把审核 token 作为会话状态。落代码前锁定共享文件并运行旧请求/会话回归。服务不假定 Hub bearer 绑定当前微信调用者；客户端本地后端、应用、环境及账号分区存放，会话过期/换号清私人页和授权，显式 `wx.login`，登录成功返回确认态，不自动写。

新 Hub 用户不沿用旧昵称。社区 `profiles` 按 `(app_id,user_id)` 惰性分配「测速用户 + 随机短码」，与首次实际写帖/回复同一事务，应用内唯一约束，碰撞有限重取；公布时只取此处昵称，GET 不写。`GET /me/context` 可给 UI 显示和门控，未分配时客户端草稿绑定 UUID 而非昵称。Hub 注销后即使返回未知结果也清除本地旧凭据；收到重复撤销 `401` 等效本地已退出，不修改 Hub HTTP；同账号其他会话仍按平台规则处理。维护角色是同应用服务端 `maintainers` 记录，测试仅注入授权夹具，不提供自助提权 API、不导入旧角色；角色生效和撤销以当前库为准，写事务内重验并与角色行变更串行，图片每次读均复核。不使用通用 RBAC。

### 模块端口、依赖和事务所有权

按 Loco 生成组件和注册。控制器仅解析/鉴权/委托、DTO 投影输出或映射错误；模型承载数据相关规则和状态转换，SeaORM 实体生成且不出模型层。下表是最小语义端口（名字可按 Loco 命名调整），模块专属数据只由自己的模型访问。服务不读取别的模块的内部表；跨模块参数是应用作用域、语义 ID、最小只读投影或同一 Unit of Work 的短事务端口，不暴露通用 repository。模块文件 `community/{posts,topics,media,moderation}/`；`community/workflow.rs` 仅放依赖已有模块的组合事务，不能承载全部 CRUD。

| 模块 / 自有数据 | 对外端口 | 依赖方向与所有权 |
| --- | --- | --- |
| 帖子/回复及作者 `posts`：帖子版本、回复与计数、草稿归属、昵称、社区附件投影、轮次声明 | `publicPost/Replies/list`、`ownerPost/mine/draftStatus`、`requirePublicParent`、`inspectTarget`、`publish/remove/replyIn(tx)`；只读作者/公开/目标快照 | 接收平台认证结果。帖子可见性和作者校验只在此模块定义，派生 `mine` 同源；唯一维护 `replyCount` 和父帖是否公开。附件模块化在 `posts/attachment.rs`，依赖小型只读口径登记端口，不依赖测速探测/调度或排行。 |
| `topics`：规范名称、话题 ID、公开关联与计数、有序候选/投影 | `prepareSelections`、`linkPublished/unlinkIn(tx)`、`search/feed` | 准备阶段做名称规范化；新名称审核走 moderation 的窄文本审核口；聚合读用 posts 公共投影核对父帖，当版发布/移除由 workflow 调用，话题模块不写帖子。为避免循环，端口输入可用最小发布时间/版本/候选值，聚合投影由 workflow 注入 `publicPost`。 |
| `media`：草稿槽位、封存与净化资产、绑定、授权摘要、回收工作 | `reserve/complete/cancel`、`bind/releaseIn(tx)`、`verifiedImages`、`grant/readBytes`、`stageReviewWorkIn(tx)` | 媒体依赖私有对象端口，由 workflow/启动层注入帖子可见性及 `moderation.evidenceForPost`；模块不读身份/案件/帖子表。自身核验绑定版本、变体、引用、对象元信息和授权有效期，只在此定义凭证授权规则；会话存活走平台端口。 |
| `moderation`：审核收件、尝试/trace、案件/举报/审计和应用维护角色 | `checkText`、`receiveVerified/applyCurrentReviewIn(tx)`、`requireMaintainer`、`reports/detail`、`closeCaseIn(tx)`、`evidenceForPost` | 校验角色仅此定义；只用 posts 的语义目标/作者/可见性，案件证据经 media 引用投影，不能自行公开/移除帖子。微信适配认证和翻译协议，审核业务只接受规范结果及对应版本。 |
| `workflow`：应用内回执和事务组合入口 | `submit/revise/reply/delete/report/takeDown/finishReview` | 控制器和后台任务调用；一个事务连接传给所有 `*In(tx)`，禁止子模块开启嵌套提交或依靠异步补偿维护计数。依赖模块单向，模块不导入 workflow；互读由组合处传入只读语义值/端口，禁止直查跨模块表。 |

帖子公开/末图通过事务复核同版本、绑定与审核结果，组合作者版本、已有附件确认的可见投影、话题和回执状态（末图公开不再登记新轮次）；删除/下架组合父子可见规则、话题计数、图片撤权/清理意图、案件结论/审计。举报读当前可见性和不同作者，创建举报、幂等回执及共享案件；自删会关闭待处理案件而不覆盖既有结论。回复提交、回复移除与父帖以同一父帖行串行，不扫全体回复更新。事务外完成审核/网络和 CPU 解码；先登记工作或对象写意图，提交时复核版本/状态/尝试；数据库事务冲突有限重试（不重复网络调用），回滚不公开或越权，外部重复只可能产生可回收对象/不受信结果。按固定顺序锁父帖、目标、关联及案件（话题多键按规范键排序），逐条约束应用 ID，并在收尾时核对能并发失效的输入。

PostgreSQL 使用应用作用域复合键、组合 FK/唯一约束（跨应用引用、同用户同草稿、同键回执、同目标举报、同名话题）、非负计数检查；版本和时间用能容纳安全整数的类型。索引匹配公开分类/全量、按父帖回复、按作者、按案件/状态、话题关联的排序及工作领取/到期；有小量活跃查询时可选部分索引，验证本地隔离库查询计划/符合键集扫描，不默认全表扫或 N+1。清理分批、按版本和租约释放，查询立即按失效时间拒绝，不等清理。应用只由服务访问，不授予小程序直连权限。持久化模型独立于客户端 JSON，生产不可逆迁移不在本计划。

### 图片、微信适配和失败隔离

只在用到外部依赖的地方定义端口：`TextReviewer` 接应用、可信提交者、审核场景及内容，返回 pass/reject/unavailable；`ImageReviewer` 接净化图的短期供应商读引用及可信身份，返回 trace；`PrivateImages` 接服务端解析的键和租约，提供表单预留、条件封存、受限读取/删除和仅对审核端的临时读取。业务逻辑不接受任意地址或公开对象策略，不用公共代理。适配器装配在 Loco 启动，优先用框架任务/存储组件可满足的能力，按需注入窄扩展；缺配置封闭失败，只有测试入口允许替身。文本用微信 V2 发帖/新话题场景 3、回复场景 2，仅明确 pass；独立预算小于请求总预算，外部异常不能回滚或污染已确认的其他内容。

预留槽位 15 分钟、表单 5 分钟、未绑定封存有效 24 小时。条件复制到服务独占目标键且先登记，不让 staging 重放覆盖封存；按真实字节解码，限像素和内存，应用方向后净化、写有界大图（最多 5 MiB）与缩略图，原始字节不作为任何范围的可读证据。持久任务以租约/attempt 领取（默认每批至多 50、单实例并行 2 图、有界退避），短暂对象故障只影响该图；过期槽位、竞争失败的对象和滞留副本清理前复核引用。未举报删除或替换内容默认 24 小时后清理；在案净化证据不因普通不可见立即删除，关闭后最长 30 天，待处理超过 7 天告警。权限即时失效，清理滞后不放行。

图片审核用微信 V2（场景 3），适配器仅提交短时净化图地址，按目标能力核验近期访问、供应商凭据和额度。沿用 35 分钟审核截止、40 分钟审核端净化图 URL 的受控等价期限。尝试记录绑定应用、帖子、revision、imageId、attempt、内容摘要及 trace。回调入口与业务会话隔离：校验官方 GET 挑战或 POST 安全模式、接收 AppID/binding 及结构，严格限制消息，不信任来源内容；POST 只写应用+trace 收件箱与冲突标记，只有提交已确认才应答；不在回调中查帖、发起新审核或发布。后台将先到收件与 trace 关联，拒绝过期、未知、错尝试及已删除/下架提交。仅 `errcode=0,version=2,suggest=pass` 可通过，`review/risky` 拒绝，其余未知结果不公开。已受理但 trace 持久化失败，不自动反复送审；同键冲突在最终发布读取时复核，已公开后的冲突只记指标和审计。清理 trace/孤立收件的脱敏记录默认 48 小时；提交者 OpenID 只临用，完结不留异步副本。日志和 trace 只用诊断号、阶段、错误类别、耗时和脱敏计数，不记签名查询、请求内容、对象键、身份/会话、凭据或 IP。

读图授权记录 SHA 摘要和 scope、应用、帖/版、图片及变体集合；作者与案件额外绑定当前 Hub 会话引用，案件为仍有效的本应用对应帖子举报。授权与字节端共用同一判定端口；字节端在取净化对象前重新读取当前状态、会话（如需）、角色、引用及保留期，不能仅校验签名。案件证据允许查看当前仍保留的已移除目标（包括有效案件保留的证据版本），旧凭证不跟版本移动，须重新授权；原图、任意帖子或回复举报的父帖图片都不属证据。已获准的在途下载和已落设备文件不可追回；新入请求即时拒绝。使用认证响应及网关 `private, no-store`，不重定向或公有缓存。对象缺失按不可读返回，存储临时错误适用 `503`；文本/其他图片继续呈现。

### 测速附件的独立准入

用上游 `shared/cloud/community.ts` 引用的 `ScoreReportV1={v:1,roundId,nodeId,methodId,finishedAtMs,downloadBps,uploadBps,latencyMs,networkType,deviceModel?}`；只从成功且登记的本机历史生成。规范轮次为 16 随机字节、无填充 base64url；时间为正 UTC 安全整毫秒且不超服务器时钟；bps 有限正数并当版口径限幅，延迟有限 0–30000 ms，网络类型 `wifi/2g/3g/4g/5g/unknown` 与组合相符，可选型号必须为登记规范名。时间和读数未经独立验证。服务端 `(app,roundId)` 的内部作用域登记首次归属、规范摘要和接受时点，与文字和新话题审核通过后的帖子提交单事务确认（带图仍为 pending，此时登记轮次和私有快照；末图通过只释放同版公开投影）；同用户同摘要复用，冲突整笔拒绝，驳回重提可复用已确认快照。节点退役停止新接收但不覆写历史快照。原始报告仅在未解决重审核必要时最小保留。未通过版本不得投影附件到公开读。上游 `business/ranking-release.ts` 当前发布登记无活跃组合；Hub 测速 H2/H3 候选 ID/端点不等于原节点/`methodId` 或已批准计量口径。B4 只用合成登记完成；正式接收必须双方核对同版登记、协议/测量档、权限与真机证据，不能从候选转义、摘取排行或生产猜测得到。

### 可替换性与 API 演进验收

1. **存储改为另一私有对象实现**：修改 `media/storage` 适配实现、启动装配与凭据配置；若签发表单字段/上传传输变更，修改小程序微信上传接缝（表单仍为合同则不改客户端）。不改帖子、作者、话题、案件或读图授权。给内存和隔离对象替身各跑同一组签发→封存→重放→净化→授权→撤销，旧 staging 改写不能透传；在无存储时文字照常，断一图不泄漏其余范围。真实替换须新证据，不承诺任意 provider 即插即用。
2. **换审核供应商**：更换文字、图片 reviewer 适配、供应商回调解析/验签及启动配置；供应商协议路径与微信兼容接口隔离，统一提交规范化结果，保留业务版本、receipt、人工案件及草稿流程。用两套注入实现复跑 pass、拒绝、超时、重复、乱序、错 revision 与并发末图；结果或失败顺序变了仍不重复发布。协议接入变化先建变更，不在本次新增第二真实提供者。
3. **添加分类或另一个应用**：分类修改 `posts` 的准入枚举/筛选及 API DTO/OpenAPI、小程序分类文案和旧 v1 映射，无需改话题、图片或举报事务；本次用隔离的扩展兼容夹具验证未知分类 `422`、旧分类和其游标不变，旧 RPC 不能解析的新枚举不向其发送。另一应用只登记自己的配置和能力路由，复用会话，按需定义自己的社区模型策略；用两个登记应用的同 OpenID 文本及相同实体 ID 夹具验证禁止跨应用读取、角色或能力授予，不提前泛化业务。

`/api/v1` 仅兼容新增可忽略字段或新资源；更名、收紧输入、枚举扩张给严格旧适配、状态或游标语义改变前另建 OpenSpec 与兼容测试，必要时独立路径版本。客户端按 `backend+app+环境+UUID` 划分会话、游标、页面缓存及动作账本，并为状态待核验的旧快照保留对应读适配；刷新、撤销和临时文件按后端清理。Hub HTTP 只在社区运行时注入，`cloudRuntime` 的其他业务（含排行）不替换。原 CloudBase 旧平坦与已包装 V1 请求、`precisionBusinessRequest` 信封、响应校验和图片域保留，用户显式确认才重试写入。双后端不共享 ID、游标、授权或令牌。

## Risks / Trade-offs

- 旧用户键是 AppID/OpenID 的单向带域 HMAC（`server/modules/identity/index.ts`），不可反解；昵称不证明归属。同一真实 AppID 不自动获得历史所有权。默认受控空库、不映射、不导入；如另行批准保留存量，仅允许旧密钥持有人在可信侧按**已认证同应用**身份重新推导旧键，或由权威映射证明，复核孤儿、冲突、未映射用户和撤回/清理义务。无可信映射时保留旧后端只读历史选项供后续决策，绝不把历史归于任意新用户；会话、授权、回执和审核在途凭证不迁。
- 第三方结果未知、读图下架与读取并发不可追回已发字节；以当前授权读/提交为边界，未确认结果不推断成功，通过草稿、案件和同键重放查证，净化/短 TTL 缩小暴露。
- 代码和仓库记录不是目标云状态。没有可核验的生产库存、实际角色、出入口与上线证据；不能声称云已启用、无存量或可不停机切换。

## Migration Plan

先迭代受控 Hub 和客户端，不改变默认设置；按同一批可识别合成用户/帖子运行两条独立后端路径，比较投影、权限与失败恢复，不共享一次写。集成验收覆盖未完动作、旧版客户端和新客户端关闭 Hub。失效时停止新 Hub 写入及受影响的审核推进，记录版本/挂起队列并保留有权限的 Hub 只读查证（必要时暂时将界面标为待查），不把已确认或结果未知的 Hub 写转送 CloudBase；新会话和新动作可走原路径，草稿解绑和重新确认后才作新动作。保留数据库和私有对象，不依赖破坏性回滚迁移；代码回退用向后兼容读取和禁用能力，前向修复前不恢复未知审核尝试。验证旧客户端、旧路由和已有页面不受影响，保留已写数据的处理人和恢复计划。

目标验收与上线分开签收：需要受权证据证明应用归属/安全模式、对象权限和域名、真机、生产脱敏库存及所有权映射、挂起状态/媒体引用校验、计数对账、版本与恢复点、回退对已接受写入的处置。未满足时保留 CloudBase 默认路径；本变更不设计或执行生产写入、不许以双写掩盖证据缺口。不停机、导入或生产开关须另立决定与回退验收。

## Open Questions

后续验收方确认目标环境权威库存与身份映射能力、微信/对象及网关资格、保留期批准和同版成绩口径输入。它们限制真实启用，不阻塞合成数据实现；缺项与协调边界见 `dispatch-plan.md`。
