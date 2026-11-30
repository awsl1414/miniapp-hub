# Design

## Context

[B1 主规格](../../specs/precision-speed-community/spec.md)记录已验受控文字、作者与维护；标准启动不装配。R7 将正式 Hooks 与 T1 接入并切换 HTTP 合同，接下来才是 B2–B4 的新增行为；下表是规划/映射，不是当前路由表。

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
- 不引入排行写入、节点探测、测速调度或生产切换作业；不修改已有会话合同。目标包与受控目标候选只消费 Hub，不实现旧信封、DTO 或业务路由兼容。

## Decisions

### Hub HTTP 合同与历史操作对照

下表均相对 `/api/v1/apps/{app}/community`；`A`=可匿名（有效应用会话才附本人标记；无效会话当游客、依赖故障不伪装成游客），`U`=当前应用用户，`O`=仅本人、外人隐藏为 `404`，`M`=当前应用维护角色。`imageGrant(report)` 如同旧实现对已登录但非维护者隐藏资源并返回 `404`，维护列表/详情/处理自身则返回 `403`。响应使用 Hub DTO（camelCase、UTC 安全整数毫秒、bps/ms），不收发 RPC `ok/data` 外壳。第一列旧名称仅用于历史对照，不作为运行时适配依据。`Page<T>` 指此处的 `{items,nextCursor,asOfMs}`，不是 Hub 通用 DTO 的自动复用。路径实体 ID 为不透明字符串；可选字段除明示 `null` 外省略，布尔标志限定 `true` 时不可传 `false`。拒绝未知/重复字段和隐式类型转换。JSON 写使用 `application/json`；DELETE 无请求体。应用/能力先校验。匿名页锚点与会话页不通用。下表列操作特有拒绝，所有入口另适用统一错误段。

| 历史 CloudBase 操作 | Hub 方法与路径 | 权限、输入 | 成功输出及状态 / 特有拒绝 |
| --- | --- | --- | --- |
| `community.list` | `GET /posts` | A；`category?,cursor?,limit?` | `200 Page<PostSummary>`；仅公开；无结果为空页。 |
| `community.post` | `GET /posts/{postId}` | A；路径帖 ID | `200 PostDetail`；非公开/不存在 `404`。 |
| `community.replies` | `GET /posts/{postId}/replies` | A；路径帖 ID、`cursor?,limit?` | `200 Page<Reply>`；父帖当前公开才返回，隐藏父帖 `404`。 |
| `community.submitPost`（首发） | `POST /posts` | R7 仅接 `draftId,category,title,body`；B2/B3/B4 逐项加入真实字段 | 首次公开 `201`，公开重放 `200`，B3 持久待审才返回 `202`；驳回或不可用仅本人可查。 |
| `community.submitPost`（重提） | `POST /posts/{postId}/submissions` | R7 只接 `mode:"retryUnchanged"` 与 `expectedRevision`，或 `mode:"revise"`、`expectedRevision` 与已交付编辑字段；本人及同稿复验 | 从已保存的不可用快照原样重审；被驳回版须修订被拒字段。模式入摘要，拒绝旧或混合形态；只有 B3 交付持久待审后才有 202。 |
| `community.createReply` | `POST /posts/{postId}/replies` | U；`{body}`，主帖当前公开 | `201`（重放 `200`）`{reply,replyCount}`；文字审核后写入，父帖或重放对应回复已隐藏 `404`。 |
| `community.deletePost` | `DELETE /posts/{postId}` | O；查询 `expectedRevision` 必传（正安全整数的十进制形式），`unpublishedOnly=true` 可选 | `200 {removed:true}`，回执重放同结果；版本或未公开条件冲突 `409`；非本人/缺失 `404`。已下架可在匹配版本且未限定 `unpublishedOnly` 时删除，保留案件证据引用。 |
| `community.deleteReply` | `DELETE /replies/{replyId}` | O；只需路径 ID，不伪造 RPC 没有的版本 | `200 {removed:true}`；同作者对已删除项无新增副作用；下架后本人仍可删，但不可改写既有案件结论。 |
| `community.mine` | `GET /me/posts` | U；`cursor?,limit?` | `200 Page<AuthorSummary>`，无删除项，发布时间不是此视图的排序键。 |
| `community.myPost` | `GET /me/posts/{postId}` | O；路径帖 ID | `200 AuthorDetail`；下架仅 `{postId,title,submittedAtMs,revision,state}`，删除或非本人 `404`。 |
| `community.draftStatus` | `GET /me/drafts/{draftId}/submission` | U；本人草稿键 | `200 {post:null\|{postId,revision,submittedAtMs,state,publishedAtMs?}}`；未提交/已删除无有效提交，同名的他人草稿不泄漏。 |
| `community.topicSearch` | `GET /topics` | A；`query?,limit?`（1–20，默认 20），无 cursor | `200 {items:[{topicId,name,publicPostCount}],exactTopicId?}`；非法查询 `422`，扫描预算不足 `503`，不伪造空结果。 |
| `community.topicPosts` | `GET /topics/{topicId}/posts` | A；路径 ID 与 `cursor?,limit?` | `200 Page<PostSummary> + {topic:{topicId,name,publicPostCount}}`；未知 `404`，已知零帖是 `200` 空页。 |
| `community.reserveImages` | `POST /me/drafts/{draftId}/image-reservations` | U；`images:[{localImageId,sizeBytes,mime}]`，0–9、每草稿最多九个有效槽位 | `200 {slots:[{localImageId,imageId,expiresAtMs,uploaded,uploadUrl?,formFields?}]}`；表单仅随首次确认提交返回；原键重放只查原批次，全部已就绪才 `200` 且不发地址或表单，混合或已关闭见下方恢复规则。跨草稿／账号不可见。 |
| `community.completeImage` | `POST /me/drafts/{draftId}/image-reservations/{imageId}/completion` | O；双路径，不传对象键；空 JSON `{}` | `200 {imageId,state:'ready',expiresAtMs}`；无权限 `404`，无效字节或租约按错误段。 |
| `community.cancelImages` | `POST /me/drafts/{draftId}/image-cancellations` | U；`{imageIds}`，本草稿未绑定批次 | `200 {cancelledImageIds}`，仅确认实际标记可清理的槽位，跳过已绑定或无可撤销的项，不泄漏他人槽位。 |
| `community.imageGrant` | `POST /posts/{postId}/image-grants` | `public:A` / `mine:O` / `report:M`；`imageIds`（1–9 个不同 ID）、`variant:thumb\|full`,`view:public\|mine\|report`；仅 `report` 要求 `reportId` | `201 {token,expiresAtMs,images:[{imageId,url}]}`；没有动作键，重试只另发短授权；错版、未绑定和案件无同帖证据 `404`。案件授权针对帖子举报而非其回复举报。 |
| `community.report` | `POST /reports` | U；`{targetType:post\|reply,targetId,reason:spam\|personalInfo\|inappropriate\|other}` | `201 {result:'submitted',reportId}`，重放/重复 `200` 且区分原 `submitted` 与新动作 `duplicate`；首次对隐藏目标 `404`、对本人 `403`。 |
| `moderation.reports` | `GET /moderation/reports` | M；`state?:pending\|processed,cursor?,limit?` | `200 Page<ReportItem>`；已到证据保留期的案件不可读。 |
| `moderation.report` | `GET /moderation/reports/{reportId}` | M；路径 ID | `200 ReportDetail`；未知/已到期 `404`；B3 交付后按权限及当前证据返回 `imageIds`，并非全部关联图片；此前不返回该字段。 |
| `moderation.takeDown` | `POST /moderation/reports/{reportId}/resolution` | M；`{expectedTargetRevision}` | `200 {reportId,state:'processed',outcome:'takenDown'\|'targetRemoved',processedAtMs}`；未处理且仍存在的目标变版 `409`，已处理返回原结论。 |
| 图片字节（非 RPC） | `GET /images/{imageId}/{variant}` | 单个 `Authorization: Bearer <image grant>`，不读会话头之外的凭据 | `200 image/jpeg` 或 `image/png`，无重定向；失效或不可见 `404`，存储暂不可用 `503`；所有响应 `Cache-Control: private, no-store`。此 `404` 无 bearer 挑战。 |
| 微信回调（非 RPC、不相对社区前缀） | `GET/POST /webhooks/wechat/apps/{app}` | 唯一 A2 安全 JSON 入口；M1 尚未注册，B3 不自建回调 | GET 挑战可回显；启用的媒体消费者在 M1 正式接线后按持久确认协议收件，不在回调发布。 |
| Hub 适配辅助读取（非旧社区 RPC） | `GET /me/context` | U；只读社区资料/当前应用维护能力，不改 `/me` | `200 {nickname:null\|string,canModerate:boolean}`；未有内容昵称为 `null`；客户端结合现有 `/me` 或登录响应的 UUID 锁定本人草稿，不能用昵称或 bearer 作长期账号键。 |

R7 文字投影仅保留已交付字段及当前受众所需状态；不返回固定空的图、话题、附件与待审投影。B2 增加按序 `topics` 及非负 `remainingTopicCount`；B3 加已授权的净化图和真实候选；B4 才增加 `attachment` 裁剪快照（不含报告原件、设备型号、IP、OpenID 或对象键）。各批按实际域投影和受影响调用方同步 OpenAPI。

动作请求通过 `Idempotency-Key`（不透明 1–128 字节可打印 ASCII、无空白）和 `X-Mutation-Started-At-Ms`（十进制 Unix 毫秒）分别携带动作标识和用户确认开始时间。除授权和回调，表中所有写均必传，两者不接受于 GET。以独立 `x-request-id` 关联诊断。使用业务版本而非缓存 ETag，前置条件不满足统一为 `409`；请求缺少或前置字段格式无效 `422`。重放先鉴权，负载摘要包括开始时间、路径、前置条件及规范化有业务意义的输入；不重放曾签发的过期上传 URL，也不从失败状态透出新私有内容。公开/作者/案件投影返回 `Cache-Control: no-store`。每次分页复核当前可见性，MAC 确保不可篡改，筛选与读者用不泄漏内部用户键的指纹，扫描预算最多页长 5 倍；话题搜索用字面转义并设受控候选预算，无幻读保证之外的全局快照承诺。

| HTTP / Hub `code` | 客户端处理 |
| --- | --- |
| `400 bad_request`、`413 payload_too_large`、`415 unsupported_media_type`、`422 invalid_input` / `cursor_invalid` / `invalid_score` / `media_invalid` | 报输入或协议错误；失效游标从当前作用域首屏重查。未注册的 Hub 路径返回 `404`，不切换协议。 |
| `401 unauthorized`（Bearer challenge）、`403 forbidden`、`404 not_found` | 分开处理认证、权限和不可见。公开读按当前读者重新加载首屏，不复用旧游标；依赖故障不降为游客。 |
| `409 conflict` / `request_expired` / `upload_expired` | 读回当前状态再确认，或重传受影响的未封存项；不换键补发未知动作。 |
| `422 content_rejected`、带 `details.kind=review_unavailable` 的 `503 service_unavailable` | 分开处理拒绝与审核暂不可用。`details.issues=[{field,index?,reason}]` 仅含安全字段、零基序号和允许的原因枚举。维持现行社区审核错误的安全白名单；其余 5xx 仍脱敏，不改会话响应。 |
| `429 too_many_requests`、`408 request_timeout`、`500 internal_error`、`502 bad_gateway`、`503 service_unavailable`、`504 gateway_timeout` | 限流遵守 `Retry-After`；超时、断连或不可判定回执保留原动作并同源查证。以状态和稳定码分类，响应 `Date` 或本机时间不作服务端业务时钟，分页与版本沿用 DTO 的毫秒。 |

JSON 错误沿用 `{code,message,details}`，未约定详情时 `null`。限额按应用和已认证用户／匿名应用分桶，受控配额在测试配置中固定，不信任客户端转发头，不等待或把匿名读当登录。无有效配置时社区默认关闭；未交付或未装配的路由不注册（`404`）。R7 文字发布对任何未交付富字段（含空数组或 `null`）均返回 `422 invalid_input`，不静默降级。客户端只消费已签收的 Hub 能力；关闭、缺配置或故障时不改道。R7 正式装配同步生成 OpenAPI、补 Bruno 正反例及 R7-D 序列；B1 和独立 R7-D 证据不能代签。

### 原动作与当前版本

发帖首提和重提共用原 `submit` 键作用域；按确认路径、模式、原开始时间、版本前置条件及规范用户输入计算摘要，不能从后来版本重算原样重提的摘要。动作锁及归属核对保持既有顺序。先检查原回执，再核新重提的当前版；帖子和其实际产出版本的回执同事务提交。只保存 `postId + revision` 的有类型引用，不保留历史正文或整版响应、不增加历史表。命中同版且可见时用该版重放；隐藏、下架、删除或缺目标返回 `404`。可见升版和仅存目标的旧回执分别返回 `409 conflict` 的 `details.kind="submission_superseded"` 和 `"action_unattributed"`，不返回资源、原状态或审核数据；异常的版本或损坏记录失败关闭。不生成同草稿其他首提键的别名回执，不改摘要或键空间来绕过旧占用。

同 `draftId` 或本人详情的 GET 只查当前状态，不能补证原动作。旧回执保留且不猜回填；有存量时要用原权威证据结清或保持待查，并检验关联旧窗前后、停写和同库升级。R7 的同版终态可重放；后续 B3 同版异步状态只按已签媒体合同收敛；任何改变同版含义的后续动作必须另验版本证据，不继承放宽。回复终态拒绝不重审；回复审核暂不可用允许在原窗口、原键原条件和再次确认下重审，父帖须仍公开。

### 身份、昵称和角色

沿用应用键 → 内部应用 ID → Hub 用户 UUID → 有效会话的链路。提取现有 Bearer 解析和应用解析为共用入口；应用 ID 用既有类型，媒体用最窄稳定的会话引用（可查当前存活，不能伪造、泄露或存原 bearer）；微信审核如需 OpenID，从受信的应用内身份内部只按需读取，不改公开响应，不持久化 `session_key`/UnionID，不把审核 token 作为会话状态。落代码前锁定共享文件并运行旧请求/会话回归。服务不假定 Hub bearer 绑定当前微信调用者；客户端按原 Hub 权威、应用、环境及账号分区存放，会话过期/换号清私人页和授权，显式 `wx.login`，登录成功返回确认态，不自动写。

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

R7 与 B2 直接消费平台 T1，以可信同应用主体按字段审核；帖子/新话题场景 3、回复场景 2。域不另设审核提供者端口，预算与字段/字素边界在域校验，标量/字节预算单独核对。B3 使用 R3 后的 F1 净化与代次绑定，并经 M1 消费规范媒体结果；业务只拥有草稿/帖子引用、图片额度、scope 和发布事务，不实现通用存储或协议。

社区草稿与证据期限按用途配置，不能延长平台写授权和未绑定代次期限；上传、净化、失败重试和物理清理由 F1/R3 实施。业务在短事务绑定/释放精确代次；有案证据独立保留，过期或撤销即时断读，后台由 R4 受信驱动处理。

**图片预留恢复。** 同一应用、主体、原会话、目标草稿／版及有序规范输入锁定一次批量动作；业务槽、F1 预留与动作回执同事务提交。只存非秘密的原槽归因。当前授权下，查同键先核原动作再判状态。全批原槽均为当前可用、未绑定的精确代次才回 `200`，每项 `uploaded:true`、无表单、有服务端有效截止。若原批包含当前活跃未封存或已确认关闭项，回 `409 conflict`，`details` 仅含 `kind:"image_reservation_not_replayable"`、`slots:[{localImageId,imageId,state,expiresAtMs?}]`；按原批顺序，`state` 只取 `ready/unsealed/closed`，`expiresAtMs` 仅对 `ready` 必填。未封存包括暂存或封存未确认，不据此判断是否已上传；已知提交但不能安全判定具体状态时只返回脱敏 `503`、保持待查。错主体或会话、不可见目标不返回槽；已绑定或过版不伪装关闭或就绪。空批不产生槽，不重开原键。无论多久，已提交键都不能另开槽、重新签发或延长原截止；超过原窗走既有 `request_expired`。权威确认原动作未提交可在原窗内再次确认并原样执行。可归因且未绑定的旧槽通过现有取消动作关闭，域关闭与 F1 释放同事务；已取消或失效须由已确认取消或仍在原窗内的原键结果证明。取消亦未知时按原取消键查证。仅对确认已关闭的受影响项允许另行确认新预留，保留同批已就绪项；普通 `404`、无对象、客户端时钟或域状态缺失不视为关闭。停新写时只用获准的原地只读依据或保持待查，不发送可能首做的同键 POST。停用须另验旧实例和通用 F1 上传入口的旧表单领取及最终写均被阻断；不承诺追回已获准的对象写，以原持久回收处理。

B3 以场景 3 从 M1 申请媒体审核，M1 通过唯一 A2 入口持久收件，不在回调查帖或发布。域只接受当前应用、当版、当次尝试及对应代次的明确判定；先到、晚到、冲突、清理和未知不重发遵循 M1，业务事务决定公开与否。日志不记审核 URL、内容、对象键、身份或凭据。

读图授权记录 SHA 摘要和 scope、应用、帖/版、图片及变体集合；作者与案件额外绑定当前 Hub 会话引用，案件为仍有效的本应用对应帖子举报。授权与字节端共用同一判定端口；字节端在取净化对象前重新读取当前状态、会话（如需）、角色、引用及保留期，不能仅校验签名。案件证据允许查看当前仍保留的已移除目标（包括有效案件保留的证据版本），旧凭证不跟版本移动，须重新授权；原图、任意帖子或回复举报的父帖图片都不属证据。已获准的在途下载和已落设备文件不可追回；新入请求即时拒绝。使用认证响应及网关 `private, no-store`，不重定向或公有缓存。对象缺失按不可读返回，存储临时错误适用 `503`；文本/其他图片继续呈现。

### 测速附件的独立准入

用上游 `shared/cloud/community.ts` 引用的 `ScoreReportV1={v:1,roundId,nodeId,methodId,finishedAtMs,downloadBps,uploadBps,latencyMs,networkType,deviceModel?}`；只从成功且登记的本机历史生成。规范轮次为 16 随机字节、无填充 base64url；时间为正 UTC 安全整毫秒且不超服务器时钟；bps 有限正数并当版口径限幅，延迟有限 0–30000 ms，网络类型 `wifi/2g/3g/4g/5g/unknown` 与组合相符，可选型号必须为登记规范名。时间和读数未经独立验证。服务端 `(app,roundId)` 的内部作用域登记首次归属、规范摘要和接受时点，与文字和新话题审核通过后的帖子提交单事务确认（带图仍为 pending，此时登记轮次和私有快照；末图通过只释放同版公开投影）；同用户同摘要复用，冲突整笔拒绝，驳回重提可复用已确认快照。节点退役停止新接收但不覆写历史快照。原始报告仅在未解决重审核必要时最小保留。未通过版本不得投影附件到公开读。上游 `business/ranking-release.ts` 当前发布登记无活跃组合；Hub 测速 H2/H3 候选 ID/端点不等于原节点/`methodId` 或已批准计量口径。B4 只用合成登记完成；正式接收必须双方核对同版登记、协议/测量档、权限与真机证据，不能从候选转义、摘取排行或生产猜测得到。

### 可替换性与 API 演进验收

1. **私有文件边界**：仅替换 F1 受控测试对象适配，复验签发、封存、净化、授权及撤销；社区代码不另建存储。F1/R3/R8 不符合真实启用条件时，B3 保持关闭。
2. **审核边界**：用平台回环替身复跑文本及异步媒体结果、冲突和错版。只允许平台变更微信协议及回调组合；不增第二路径或社区审核提供者。
3. **添加分类或另一个应用**：分类修改 `posts` 的准入枚举/筛选及 API DTO/OpenAPI及小程序分类文案，无需改话题、图片或举报事务；本次用隔离的扩展兼容夹具验证未知分类 `422`、旧分类和其游标不变。另一应用只登记自己的配置和能力路由，复用会话，按需定义自己的社区模型策略；用两个登记应用的同 OpenID 文本及相同实体 ID 夹具验证禁止跨应用读取、角色或能力授予，不提前泛化业务。

1.0 前按实际调用方直接切换合同，不增加旧 DTO、路径、信封或代理。目标客户端按原 Hub 权威、应用、环境与已验证主体隔离会话、缓存、游标和动作；不使用双后端开关或跨后端重放。

## Risks / Trade-offs

- 旧用户键是 AppID/OpenID 的单向带域 HMAC（`server/modules/identity/index.ts`），不可反解；昵称不证明归属。同一真实 AppID 不自动获得历史所有权。默认受控空库、不映射、不导入；如另行批准保留存量，仅允许旧密钥持有人在可信侧按**已认证同应用**身份重新推导旧键，或由权威映射证明，复核孤儿、冲突、未映射用户和撤回/清理义务。无可信映射时仅由另授权运维评估旧库存的只读保留，不给目标包旧云入口，绝不把历史归于任意新用户；会话、授权、回执和审核在途凭证不迁。
- 第三方结果未知、读图下架与读取并发不可追回已发字节；以当前授权读/提交为边界，未确认结果不推断成功，通过草稿、案件和同键重放查证，净化/短 TTL 缩小暴露。
- 代码和仓库记录不是目标云状态。没有可核验的生产库存、实际角色、出入口与上线证据；不能声称云已启用、无存量或可不停机切换。

## Migration Plan

用合成账号、独享 PostgreSQL 和本机回环 HTTP 分批联验 Hub-only。故障时暂停受影响的新写和无法安全推进的审核，保留版本、挂起队列及待查动作；仅从仍可用的原 Hub 以原主体当前授权只读查证。恢复时先核原状态、版本与未结清动作；证据不足保持待查，获准重放也须用户再次确认且使用原键、原开始时间、原条件及原负载。验正常、关闭、缺配置或故障均零旧云调用，保留已受理数据和私有对象，不依赖破坏性回滚。

受控通过不等于生产或真机验收。应用／审核资格、合法域名与私有对象、生产跨实例／可信作业和用户真机分别留证。旧包、权威库存、归属证明、媒体与案件、在途审核、单写切换及恢复点仅用于另授权运维，不进入目标链路。真实门未齐保持相应 Hub 能力关闭，止损按[单写切换与关停](../../../docs/miniapps/precision-speed/README.md#单写切换与关停)，不恢复旧云写入。

## Open Questions

后续验收方确认目标环境权威库存与身份映射能力、微信/对象及网关资格、保留期批准和同版成绩口径输入。它们限制真实启用，不阻塞合成数据实现；缺项与协调边界见 `dispatch-plan.md`。
