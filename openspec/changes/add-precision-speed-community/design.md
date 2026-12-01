# Design

## Context

冻结 Hub `f045c4d6e3175130f2d76e297a39abb35c3f20e6`、小程序 `6865ea3aebac498e31776fd14485d4cf461085c6`。Hub B1 主规格是受控文字和维护；`src/app.rs` 的标准启动仅在已注入 `Community::get` 时挂载，旧根及 OpenAPI 的 16 个受控方法不证明标准可达。小程序实际社区／维护页面仍通过 `cloudRuntime`、旧 DTO 及旧 COS/字节 HTTP；见 API 的历史对照。历史 R7/B2 候选仅证明固定组合，历史文字／作者和话题回环保留原证据，均不计本轮进度。

## Goals / Non-Goals

- 复用当前应用和会话，完整映射现有业务语义；以稳定 HTTP 资源和隔离测试支撑分批交付。
- 不把 CloudBase 令牌、用户键、持久表或客户端运行态当作 Hub 兼容接口；不引入新认证栈、通用存储/审核框架或预测式扩展点。
- 不引入排行写入、节点探测、测速调度或生产切换作业；不修改已有会话合同。目标包与受控目标候选只消费 Hub，不实现旧信封、DTO 或业务路由兼容。

## Decisions

### R7 首发：标准文字、回复和作者（12 个操作）

R7 仅下表前 12 个 method/path，包含 `GET /me/context`；这是待实现的标准路由，不是已发布列表。公开列表、帖详情和回复列表为可选 Bearer，只在没有 Authorization 时匿名；其余必须有当前应用 Bearer。认证失败响应 `401 unauthorized`、`WWW-Authenticate: Bearer`（无第二挑战）、`details:null`；成绩 `PrecisionGuest` 或认领专用头不授社区访问权、不加入社区安全方案，客户端不发。未知、停用、错产品先为 `404`；依赖故障后不降级。`canModerate:false` 是 R7 标准文字组合没有可信维护的真实投影；不是新配置项。

R7 的写端取得受信 `EnabledApp` 和联属的 `Authenticated`，域使用 `SubmissionInput::{First,Revision}`、`RevisionMode::{RetryUnchanged,Revise}` 和平台 `TextSafety`，标题/正文场景 3，回复场景 2。文本提供方暂不可用映射 `503 service_unavailable`（仅已归因审核才附 `details.kind=review_unavailable` 和安全问题），拒绝为 `422 content_rejected`。最终事务按 R2 复核当前会话，撤销先赢时无内容/计数/回执，失败关门。游标密钥、身份解析与标准绑定归共享装配；不把 `Community::controlled` 或旧路由包装成正式组合。

R7 请求和响应不含 `202` 或富字段。主规格中的「公开帖子、回复与分页」及「社区写入的当前会话」保留（含全部原场景），本增量不重复声明。首提/重提仅当新首做公开 `201`、同版公开重放 `200`；R7 作者摘要及草稿可报告私有拒绝或审核暂不可用。只有明确列出的供消费字段；`revisionDraft` 只在可修订版本需要原草稿标识时出现。其余表项是后续计划，不上架、不出正式 OpenAPI，也未冻结未来端口的生产资格。

### R7 领域交接：已验与未验

固定 Hub `f045c4d6e3175130f2d76e297a39abb35c3f20e6` 的后续隔离领域交接 `ps-r7-core.yNpSZrwS/REPORT.md`：合成会话/T1 和隔离 PG 的文字 10/10、合成案件 4/4，另投稿单测 2/2。独立迁移验证旧 pending 整条 DDL 拒绝且库存不变、干净库存禁止文字 pending；举报状态不改。验证了两种模式、两类原动作归因、同稿异键、提交会话撤销两序、回执回滚及 R7-D 两锁序；发帖/回复在等待后重验动作窗，回复跨七天等号零写。并发跨回执保留截止没有独立压力验证；删帖/维护沿用旧动作锁，不代签全动作和可信清扫。

独立迁移提交 `d9819169271216315d1a07f18ae112324005ee63` 不含注册；尾序须协调。`domain-core.patch` / `domain-tests.patch` 须随新组合导入；`fixture-only-wire.patch` 仅复验、不得合入，使用旧根的合成装配和旧可选认证。标准 Hooks、新根、认证挑战、真实 T1/微信、Bruno/OpenAPI、正式维护/清扫/媒体、生产库存/停写及真机均未验；不因交接勾任务。历史 P2 头像项 408≠204 的失败仍保留，未重跑，不将它计为本领域验证。

### Hub HTTP 合同与历史操作对照

两仓引用本表同版；以 `C=/api/v1/apps/{app}/precision-speed/community` 为根，删旧 Hub `/api/v1/apps/{app}/community/*`，不设别名、`/v2`、云 RPC 或旧 DTO。`{app}` 是路由键，不是内部 UUID、微信 AppID 或产品名。只有标准装配下显式 `product: precision-speed` 且应用 `enabled` 时可达，缺绑定、停用、未知或错产品统一 `404`（先于解析凭据）；能力故障在受影响入口闭锁，不新增配置子开关，也不因无有效测速候选禁用社区。分批列出的接口是实施计划，不宣称已发布；只有标准装配已交付操作进入公开 OpenAPI，失效依赖不能使正确产品路由暗中消失或换后端。每个操作给稳定唯一 `operationId`（如 `precisionSpeedCommunityListPosts`）。

#### 资源与现行行为对照

权限：`A`=可选当前应用会话，**仅无 Authorization 才按游客规则**；显式无效/多值/逗号折叠/错方案/跨应用 `401`，依赖失败不降级。`P`=纯匿名，不解析会话；`U`=当前应用有效会话；`O`=本人，非本人隐藏；`M`=当前同应用维护者。`T`=仅图片票，不接受会话凭据作为票。`W`=两个动作头。路径均相对 C，表中无列出的请求体/查询参数不接收；`S` 见 DTO。基线 Hub 旧路径的 16 项是受控注册，不是下面的目标发布表。

| 旧前端 RPC / 其他调用 | 基线 Hub | 目标 method/path | 权限 / 输入 → 结果 |
|---|---|---|---|
| `community.list` | 同方法相对旧根 | GET `/posts` | A；`category?,cursor?,limit?` → `200 Page<PostSummary>` |
| `community.post` | 同上 | GET `/posts/{postId}` | A → `200 PostDetail`；只当前公开，否则 `404` |
| `community.replies` | 同上 | GET `/posts/{postId}/replies` | A；`cursor?,limit?` → `200 Page<Reply>`；父隐藏 `404` |
| `community.submitPost` 首提 | 要求 `imageIds:[]`；可进旧状态 | POST `/posts` | U+W；R7 仅 `{draftId,category,title,body}` → S，公开首做 `201`、公开同版重放 `200`；后续 B3 独立交付持久待审 `202` |
| `community.submitPost` 重提 | 旧重复正文和 `retryUnchanged?:true` | POST `/posts/{postId}/submissions` | O+W；互斥 `mode` 分支只含适用字段 → 同 S；过版 `409` |
| `community.createReply` | 同方法相对旧根 | POST `/posts/{postId}/replies` | U+W；`{body}` → `201/200 {reply,replyCount}`；父或旧回复不可见 `404` |
| `community.deletePost` | 同方法；不要把旧下架行为当目标 | DELETE `/posts/{postId}` | O+W；`expectedRevision` 正安全整数十进制、可选 `unpublishedOnly=true`，无体 → `200 {removed:true}`；过版/不满足限定 `409` |
| `community.deleteReply` | 同方法相对旧根 | DELETE `/replies/{replyId}` | O+W；无体、无版本 → `200 {removed:true}`；不重复减计或改案件 |
| `community.mine` | 同方法相对旧根 | GET `/me/posts` | U；`cursor?,limit?` → `200 Page<AuthorSummary>` |
| `community.myPost` | 同上，旧富占位 | GET `/me/posts/{postId}` | O → `200 AuthorDetail`；已删 `404`，下架仅最小元数据 |
| `community.draftStatus` | 同方法相对旧根 | GET `/me/drafts/{draftId}/submission` | U → `200 {post:S\|null}`；只读取本人当前非删除版，不能证明原动作 |
| 无；旧云身份代供 | 同方法相对旧根 | GET `/me/context` | U → `200 {nickname:string\|null,canModerate:boolean}`；仅 UI 提示，不授权；账号 UUID 从当前根平台会话契约，不新增字段 |
| `community.topicSearch` | 无 | GET `/topics` | P；`query?,limit?` 1–20 默认 20，无游标 → `200 {items:TopicCount[],exactTopicId?}`；预算不足 `503` |
| `community.topicPosts` | 无 | GET `/topics/{topicId}/posts` | A；`cursor?,limit?` → `200 Page<PostSummary> & {topic:TopicCount}`；已知零帖空页，未知 `404` |
| `community.reserveImages` | 无 | POST `/me/drafts/{draftId}/image-reservations` | U+W；`{images:[{localImageId,sizeBytes,mime,replacesImageId?}],expectedRevision?}` → `200 {slots:[{localImageId,imageId,expiresAtMs,uploaded,uploadUrl?,formFields?}]}`；见下文 |
| 旧 COS multipart | F1 平台入口已存在，社区未接 | POST 应用根 `/private-file-uploads/{upload}`（不是 C） | 单一 multipart `uploadGrant` 在前、唯一 `file` 在后；无会话 Bearer；`204` 仅暂存完成，非封存，平台原错误合同保留 |
| `community.completeImage` | 无 | POST `/me/drafts/{draftId}/image-reservations/{imageId}/completion` | O+W；`{}` → `200 {imageId,state:"ready",expiresAtMs}`；无任意 key/URL |
| `community.cancelImages` | 无 | POST `/me/drafts/{draftId}/image-cancellations` | U+W；`{imageIds}` → `200 {cancelledImageIds}` 仅确认精确未绑定槽的关闭；不泄漏异主或撤销已绑定槽 |
| `community.imageGrant` | 无 | POST `/posts/{postId}/image-grants` | `public:A/mine:O/report:M`；无动作头；`{imageIds,variant:"thumb"\|"full",view:"public"\|"mine"\|"report",reportId?}`（仅 report 必传）→ `201 {token,expiresAtMs,images:[{imageId,url}]}`；错范围/凭证依据不足 `404`（合法但非维护者申请案件图也 `404`） |
| 旧 `GET /v1/community/image/{imageId}/{variant}` | 无 | GET `/images/{imageId}/{variant}` | T；仅单个 `Authorization: Bearer <image grant>` → `200 image/jpeg\|image/png`；无挑战 `404` 或暂时 `503`，不重定向、不缓存 |
| `community.report` | 同方法相对旧根，受控 | POST `/reports` | U+W；`{targetType:"post"\|"reply",targetId,reason:"spam"\|"personalInfo"\|"inappropriate"\|"other"}` → `201 {result:"submitted",reportId}`，同键 `200 submitted`、另键重复 `200 duplicate` 原举报 ID；自报 `403`、首次非公开 `404` |
| `moderation.reports` | 同方法相对旧根，受控 | GET `/moderation/reports` | M；`state?:pending\|processed,cursor?,limit?` → `200 Page<ReportItem>` |
| `moderation.report` | 同方法相对旧根，带空 `imageIds` | GET `/moderation/reports/{reportId}` | M → `200 ReportDetail`；到期/不可见 `404`；只给对应版的最小案件证据 |
| `moderation.takeDown` | 同方法相对旧根，受控 | POST `/moderation/reports/{reportId}/resolution` | M+W；`{expectedTargetRevision}` → `200 {reportId,state:"processed",outcome:"takenDown"\|"targetRemoved",processedAtMs}`；未处理仍存在且变版 `409`，已处理/同案其他举报返回原结论 |
| 旧 `GET/POST /wechat/message` | 标准 A2，候选 M1 未交付 | `GET/POST /webhooks/wechat/apps/{app}`（服务间，不是 C） | 唯一 A2 接收；独立内部 `/internal/wechat-media-review/{ticket}` 只供微信短期临用；沿平台 wire，客户端零请求；回调 ACK 只确认持久收件 |

#### DTO、重放和错误

- JSON camelCase，不用 `ok/data` 外壳；布尔、枚举、数值严格类型，未知/重复请求键和隐式转换拒绝；拒绝 last-wins；只在明确允许处接受 `null`，其余可选字段省略。响应解码校验必需字段和状态配对、允许新增兼容字段，不接受旧信封。所有序列化时刻 UTC 安全整数毫秒；revision 正安全整数；ID 不透明、不解析所有权。类别 `networkExperience|broadbandPlan`；文字保持裁剪 NFC 后标题 1–40、正文 1–1000、回复 1–500 扩展字素及基线输入字节/标量限额；T1 帖/新话题场景 3、回复场景 2。DTO 不含 OpenID、bearer、对象键等。
- `Page<T>={items:T[],nextCursor:string|null,asOfMs}`；除话题搜索外 limit 1–50 默认 20。游标不透明签名，有效期 30 分钟，绑定 app、读者/游客、查询与排序；公开帖与话题降序 `(publishedAtMs,id)`、作者降序 `(submittedAtMs,id)`、回复升序 `(publishedAtMs,id)`、举报降序 `(reportedAtMs,id)`。最多扫描页长 5 倍，锚定页时刻而非承诺数据库快照；每页重验当前可见性。切主体/筛选重置首屏；非法或错用 `422 cursor_invalid`。
- `PostSummary={postId,category,title,excerpt,nickname,publishedAtMs,replyCount,mine?}`；仅当本人发 `mine:true`。`PostDetail` 加 `body,revision`；后述富投影独立追加。`Reply={replyId,nickname,body,publishedAtMs,mine?:true}`。`AuthorSummary={postId,title,revision,submittedAtMs,state}`；`AuthorDetail` 对非下架版加 `category,body,publishedAtMs?,issues?,revisionDraft?:{draftId}` 及已交付富内容，下架严格只有摘要的五字段。`S={postId,revision,submittedAtMs,state,publishedAtMs?}`；published 要有发布时刻；`state=published|rejected|reviewUnavailable|takenDown`，仅媒体有 `pending`。拒绝/不可用不是成功 HTTP，保留可查私有快照。读不分配昵称；首次实际授权写下由服务端分配应用内昵称，客户端不能用作授权或账号 key。
- R7 的 create 只收四字段；revise 为 `{"mode":"retryUnchanged","expectedRevision":n}` 或 `{"mode":"revise","expectedRevision":n,...至少一个已交付编辑字段}`；传 `draftId`、旧布尔、混合形状、尚未交付的富字段（含 `[]/null`）均 `422`。原样只重审 `reviewUnavailable` 保存版；拒绝态修订要改对应原因字段且是有意义的规范变更，缺省字段继承原版。公开、删除、下架、待审不成为重提目标。R7 不返回固定空富占位或文字 `202`；待审约束限纯文字阶段，B3 迁移显式约束待审必有真实组，不把老 pending 猜成媒体或改举报 pending。
- `Topic={topicId,name}`、`TopicCount=Topic+publicPostCount`；create/revise `topics?:Array<{topicId}|{name}>` 最多 5 个；显式 `[]` 清空，省略修订继承。去开头一个 `#`、裁剪并归并空白、NFC、固定 Unicode/拉丁折叠向量，2–20 字素、文字/数字/空格/连字符且至少一字或数字；按规范键首次位置去重，错误按原输入序号。摘要 `topics` 最多 2 且 `remainingTopicCount` 为其余数量；详情 `topics` 全部有序，无 `moreTopics` 或剩余数量；当 B2 已打开真实投影时旧无关联是 `[]`/0。搜索精确/前缀/包含，空查按最近仍公开，字面匹配；包含候选预算 400+1，不完全则 `503`，不骗成空页。首次公开同事务链接话题和计数，下架/删除同事务解除；`#` 正文只是 UI 选题入口。
- B3 的 `imageIds?` 为有序不同 ID，最多 9；空数组为明确无图（修订可用来清图），省略修订继承，清除/替换需再次确认；复用未变化的精确绑定，不以客户端 ID 推断归属。媒体交付后作者及公开概要加 `imageCount` 和非零时的 `coverImageId`；公开详情/可读作者详情加全序 `imageIds`。旧文字帖子无图；下架仅五字段。作者未公开版只返回该版可复核的净化候选 ID/首图（本机预览另存于草稿）；任何无精确当前版私有引用的项不签票，不因为原对象可寻而读出。
- `ReportItem={reportId,targetType,preview,reason,reportedAtMs,state,outcome?}`；`ReportDetail=ReportItem+{targetRevision,body,postId?,category?,title?}`，帖案必有 `postId`；媒体交付后仅帖案可附同版有效 `imageIds`。不得给举报者、跨应用、去权维护者、回复举报的父帖配图、私有成绩原件或其他案件。多举报 ID 与共享案件是不同实体；每举报人每目标一次，帖子和回复分别聚合；删除/下架与案件结论、计数、审计竞争有唯一结果，不扫全部回复；保留证据直到各自可信截止，查询即时失效不等清理。
- `W`: 单值 `Idempotency-Key` 为 1–128 个无空白 ASCII 可打印字符，`X-Mutation-Started-At-Ms` 是十进制 UTC 安全整毫秒。原窗 7 天，容许最多超前 5 分钟，既有普通回执保留 30 天并有界清理；到期不能换键重发。预留替换归因的清理须保留已用键/前槽不可首做的不变量（不能套普通清理扩权）。先验当前权限，摘要绑定 app、主体、动作/资源、开始时点、规范输入和前置条件，媒体另外绑原会话及代次。首提和重提共用 submit 键域，原版与回执同事务，不存历史内容；同版有效才复映原结果，升版 `409 conflict/submission_superseded`，旧回执无版 `409 conflict/action_unattributed`（`details` 只含 `kind`，不修填），下架/删/不可见 `404`。同草稿另键不创建别名。回复终态拒绝不重审，暂不可用只许有效原条件、原键、再次确认且父仍公开时重审。GET 和图 grant 不带 W，无条件重试不获新增写权。
- 错误 `{code,message,details}`（无安全细节时 `details:null`）、可信 `x-request-id`、默认 `Cache-Control:no-store`。坏 JSON 语法、坏查询编码或损坏报文 `400 bad_request`；合法但重复 JSON 成员（含嵌套）、重复查询键、未知字段、版本/查询/动作头或语义输入 `422 invalid_input`，图片 `422 media_invalid`、附件 `422 invalid_score`、审核拒绝 `422 content_rejected`；可公开 `details.issues=[{field,index?,reason}]`（零基位置，枚举字段和理由 `invalid|unsupported|length|rejected|unavailable`，不透提供方数据）。`401 unauthorized` 仅带 `WWW-Authenticate: Bearer`；`403 forbidden` 只给可披露的角色/自身举报拒绝；`404 not_found` 隐藏错资源；`409 conflict|request_expired|upload_expired`；`413/415` 保持平台错误；`429 too_many_requests` 带正秒 Retry-After；`503 service_unavailable` 仅审核故障已获安全归因时加 `details:{kind:"review_unavailable",issues}`。408/500/502/503/504、断连或畸形成功都不能凭空判定写成败。字节路径及内部/微信、F1 各保留既有协议例外（社区图字节失效/不可见/坏对象为空体无挑战 404，短暂依赖为空体 503，`private, no-store`，无重定向）。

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
| 帖子/回复及作者 `posts`：帖子版本、回复与计数、草稿归属、昵称、社区附件快照与确认归因 | `publicPost/Replies/list`、`ownerPost/mine/draftStatus`、`requirePublicParent`、`inspectTarget`、`publish/remove/replyIn(tx)`；只读作者/公开/目标快照 | 接收平台认证结果。帖子可见性和作者校验只在此模块定义，派生 `mine` 同源；唯一维护 `replyCount` 和父帖是否公开。附件模块化在 `posts/attachment.rs`，依赖小型只读成绩当前本人事实端口及域内独立登记，不依赖测速探测/调度或排行。 |
| `topics`：规范名称、话题 ID、公开关联与计数、有序候选/投影 | `prepareSelections`、`linkPublished/unlinkIn(tx)`、`search/feed` | 准备阶段做名称规范化；新名称审核走 moderation 的窄文本审核口；聚合读用 posts 公共投影核对父帖，当版发布/移除由 workflow 调用，话题模块不写帖子。为避免循环，端口输入可用最小发布时间/版本/候选值，聚合投影由 workflow 注入 `publicPost`。 |
| `media`：草稿槽位、封存与净化资产、绑定、授权摘要、回收工作 | `reserve/complete/cancel`、`bind/releaseIn(tx)`、`verifiedImages`、`grant/readBytes`、`stageReviewWorkIn(tx)` | 媒体依赖私有对象端口，由 workflow/启动层注入帖子可见性及 `moderation.evidenceForPost`；模块不读身份/案件/帖子表。自身核验绑定版本、变体、引用、对象元信息和授权有效期，只在此定义凭证授权规则；会话存活走平台端口。 |
| `moderation`：审核收件、尝试/trace、案件/举报/审计和应用维护角色 | `checkText`、`receiveVerified/applyCurrentReviewIn(tx)`、`requireMaintainer`、`reports/detail`、`closeCaseIn(tx)`、`evidenceForPost` | 校验角色仅此定义；只用 posts 的语义目标/作者/可见性，案件证据经 media 引用投影，不能自行公开/移除帖子。微信适配认证和翻译协议，审核业务只接受规范结果及对应版本。 |
| `workflow`：应用内回执和事务组合入口 | `submit/revise/reply/delete/report/takeDown/finishReview` | 控制器和后台任务调用；一个事务连接传给所有 `*In(tx)`，禁止子模块开启嵌套提交或依靠异步补偿维护计数。依赖模块单向，模块不导入 workflow；互读由组合处传入只读语义值/端口，禁止直查跨模块表。 |

帖子公开/末图通过事务复核同版本、绑定与审核结果，组合作者版本、已有附件确认的可见投影、话题和回执状态（末图公开不再登记新轮次）；删除/下架组合父子可见规则、话题计数、图片撤权/清理意图、案件结论/审计。举报读当前可见性和不同作者，创建举报、幂等回执及共享案件；自删会关闭待处理案件而不覆盖既有结论。回复提交、回复移除与父帖以同一父帖行串行，不扫全体回复更新。事务外完成审核/网络和 CPU 解码；先登记工作或对象写意图，提交时复核版本/状态/尝试；数据库事务冲突有限重试（不重复网络调用），回滚不公开或越权，外部重复只可能产生可回收对象/不受信结果。按固定顺序锁父帖、目标、关联及案件（话题多键按规范键排序），逐条约束应用 ID，并在收尾时核对能并发失效的输入。

PostgreSQL 使用应用作用域复合键、组合 FK/唯一约束（跨应用引用、同用户同草稿、同键回执、同目标举报、同名话题）、非负计数检查；版本和时间用能容纳安全整数的类型。索引匹配公开分类/全量、按父帖回复、按作者、按案件/状态、话题关联的排序及工作领取/到期；有小量活跃查询时可选部分索引，验证本地隔离库查询计划/符合键集扫描，不默认全表扫或 N+1。清理分批、按版本和租约释放，查询立即按失效时间拒绝，不等清理。应用只由服务访问，不授予小程序直连权限。持久化模型独立于客户端 JSON，生产不可逆迁移不在本计划。

### 图片、微信适配和失败隔离

1. 预留 `images` 0–9，非空 `localImageId`（同稿内不透明且唯一）、正整 `sizeBytes ≤20,000,000`，`mime=image/jpeg|image/png|image/webp`；空批返回 `slots:[]` 不签发。新草稿不得带 `expectedRevision`；已提交草稿的修订预留须带当前 `expectedRevision`，由原草稿锚到同帖同版（不允许用新草稿代替）。初次真正预留当前会话、同稿、未绑定、额度、原批有序摘要与 F1 签发/回执同事务确认；`uploaded:false` 才有 `uploadUrl` 和 `formFields:{uploadGrant}`（实际同应用可信 Hub F1 地址，不采信 Host/转发或任意地址）；表单有 F1 自有截止，不靠 `expiresAtMs`（槽截止）延长，F1 原写授权最长五分钟，单次上传处理预算 60 秒，两者不能混用。按 F1 原约定受限 multipart，不用 COS；204 不是业务上传确认。封存校验声明和实际字节，按 R3 净化静态图，校正方向、限制解码、去 EXIF/GPS；格式不符、动画或坏文件拒绝，不覆盖已封存代次。完成只在原会话、同稿及当版、仍未绑定期限内确认就绪；取消只针对仍可关闭的精确未绑定槽，变更域与 F1 同事务。不要把 `ready` 当待审或已绑定。
2. 原键重放只查精确原批；全就绪未绑定为 `200 uploaded:true`（没有表单），混合 `409 conflict`、`details:{kind:"image_reservation_not_replayable",slots:[{localImageId,imageId,state:"ready"|"unsealed"|"closed",expiresAtMs?}]}`（只有 ready 带截止，原顺序）；未知则 `503`，不存在记录、错主体/会话、已绑定、变版不冒充关闭。原请求权威确认未提交且允许写，用户再次确认才可同键原样首做；可写时同键确认按上述结果收敛；停写期只读或待查，不发可能首做的 POST。替换用新确认，提交 `replacesImageId` 仅为被证实已关闭的同稿前槽，`localImageId` 沿用，前槽只产生一个后继（不接受缺证的新槽变相补发）；保留已就绪项，不续期、不重签、不转到新会话。取消未知也仅按原取消请求查证。等待/对象 I/O 后重验 app、原会话、同意用途、当前版与精确代次的最早服务端截止，等号拒绝。
3. B3 帖务编排：R2 锁内当前会话/身份/同意事实，T1 文本含话题过审后，按 `imageIds` 精确绑定已封存代次及 M1 场景 3 真实待审组/原尝试、版、摘要、不可延长的绝对边界；持久受理和回执同一提交才给 `202 pending`。原键在同一待审版本可重复 `202`，同版后来公开才 `200 published`，同版拒绝/不可用按审核错误，不以新版本伪造原确认。唯一 A2/R5 收件的合格 ACK 不代表判定，M1 原票只供声明调用；禁用通用领取对 Community 绕行。可信消费者按组精确锁和排序收敛：晚到、未知、重复不推其他版本；公开前冲突暂停，公开后的冲突只归档告警；拒绝有 `imageIds` 问题序号、超时转私有 `reviewUnavailable`，不自动重新送审；独立收敛在当前版全组有效通过复验后原子公开、计数、快照及提交事实。作者编辑可复用本稿安全仍可用的精确图（本机或净化私有图，不降级文字）。已删/下架/变版撤旧读票，回收只精确释放且不碰仍保留的案件引用。
4. 用 F1/R3 私有净化文件；thumb/full 都不是原始上传。以 DB 签发时刻为准 90 秒，绑定应用、帖子/版、图/变体集合、受众及用途，记录不可逆票据摘要，不存票明文；mine/report 另绑当前会话，report 绑确切举报 ID 和证据引用。URL 为可信配置的同源精确 GET 地址，禁止 query 带票、重定向、公有缓存或客户指定域；取字节前和移交前均重验（不跨 I/O 持长锁），复核长度/摘要/内容类型，临时下载后失败销毁，离页、切换身份、下架/去权清临时文件和引用。下架后公开及作者均无新授权，案件能与当前帖状态独立访问其保留证据；有效期等号拒绝。不能追回已批准 I/O 或已经交付的字节。
5. **真实缺口 A（作者待审图）**：旧小程序要求作者能看待审、驳回图，但现有受控 `mine` 证据只认已绑定。最小修正是在帖子持久受理时建立**私有、精确、同版的已净化引用**（与可发布绑定相区分），让本人读取端口只在当前有效私有投影读该引用；孤立 staging、未归属的候选与已下架私图不可读。缺命中就 `404`，不能把本机缩略图或受控已绑定图的通过冒充作者跨页能力。跨页读取只交当前本人会话可读的净化私有字节，不授予复用或送审权。修订只复用经 Hub 重新确认仍属同稿、当前来源版、原写会话且未过期的精确图；已失效、已释放或不能确证的项，不能无提示复用、续期或继承审核结论。确知失效的项保留原顺序并要求作者选择替换或移除；结果未知时先查原权威，不另开槽。逐条重新确认使用新审核尝试，只有作者明确移除全部图片才按纯文字提交。
6. **真实缺口 B（案件图和正式维护）**：需要组合层提供标准维护身份治理（应用内受控授予、审批/撤销/审计的事实，具体授权者由运维确认；不增客户端管理端）；应用内在每次列表、详情、动作和两次字节检查复核角色，动作末步与删权排序。维护者与 R4 专用后台授权不同：不能用用户角色发后台票，也不能用通用 Loco 调度或测试角色变真实维护权；清理/收敛仅用平台获准的固定用途、应用、期限、最终效果端口，R4 CLEAN/READ 的客服票**不**直接当社区票。举报/移除事务持久取得被举报**刊登版本**的图、变体、精确 F1 代次与独立证据保留引用，案件证据时钟和引用释放受限可信任务处理。没有这些事实前正式维护与案件图保持拒绝；不能从现有帖图、租户角色或回复的父帖凑证。作者删/R7-D 仍可独立推进，用合成旧案件核不改结论；不代签正式维护。平台须交付当前角色事实接线和正式运行资格/撤权协议，域负责案件权益、写栅栏和证据。
7. **真实缺口 C（停写与准备）**：通用 F1 上传在应用根独立注册；只撤社区路由、只清表单摘要或客户端不调用都不阻止旧已准请求领取/最终写。平台/应用交接必须证实同一权威的用途停写覆盖签发、初验后领取和对象 I/O 后最终写、所有旧写者/旧进程已退场或无法绕过；精确槽的取消只证明该槽。任何缺证不得启用真实媒体或宣称停写验收。HTTP 静态预检必须拒绝错误能力图/缺必需声明；若依赖形态有效但运行期故障，按入口闭锁 503、保留可用文字/读及测速，不能让节点端口、作业或媒体瞬态故障相互联锁。若启动编排目前必须连接某域依赖才发布全应用运行态，最短修正是严格先验声明与登记，窄依赖可用性在域启动/请求边界暴露，不把缺授权的功能当静默未挂载。本文不选择放宽任何平台声明规则。真实媒体另需 R8、私有卷、目标合法 HTTPS/微信资质；权限、保留长度只在获准后填生产值。

### 测速附件的独立准入

- 不接旧 `ScoreReportV1`、`scoreReport/scoreEvidence/reuseConfirmedAttachment`，不接受前端重报读数、原始报告/设备/网络标识、候选 ID、榜单投影、本机历史或猜关联。社区 HTTP 不新增成绩查询路由。作者经成绩工位的本人列表/详情取得确认事实；在发帖确认页预览并单独勾选附一条，提交 `attachment:{resultId,expectedRevision}`。`resultId` 是规范小写 UUID v4；`expectedRevision` 是同条私存结果的 `revision`（1–128 ASCII `[A-Za-z0-9._-]`），严格字符串，与帖子正安全整数修订、榜单 `publicationRevision` 均不同。首次省略不附；`mode:revise` 省略继承保存的已确认快照，明确 `attachment:null` 移除（仅 B4 修订容许 null），替换是新确认；原样重提只复用保存快照。附件字段与版本作为动作意图参与摘要，不能用隐式回传旧表单证据代替新确认。
- **与成绩工位锁定语义，不预判成绩公开路由、游客认领或节点协议**：成绩域提供 `inspectOwnedAttachmentCandidateIn(tx, authenticatedActor, resultId, expectedRevision)`（示例名），返回只对当前同应用已登录本人、已确认且当下可作为新引用的原记录：仍有效且未删未过期的 `{resultId,revision}`、权威规范 `Summary`、稳定摘要和登记口径版本。完成时刻是已核时间口径的设备报告，不是服务端实测；缺证、非本人、跨 app 或未确认不交事实。社区不能读成绩表、传裸 app/user 或从客户端得摘要；成绩负责人确认哪个 ID/版本字段是私存版本（不是榜单并发版本），在写事务内与成绩删改/撤权、认领串行，最末复验时钟和当前资格。摘要由成绩域规范生成、社区仅比较受信值；无稳定事实时只以合成端口测试，不允许真实 attachment，也不影响无附件发帖。
- 社区自己维护 `app,nodeId,methodId` 附件独立登记（口径版本、有效期限、值域、稳定展示标签）；候选、速度成功、可上榜或已公开一概不授资格。在同帖子提交事务验证独立资格和归因，保存关联摘要/成绩版本和最小不可变展示快照 `attachment:{source:"userShared",nodeLabel,downloadBps,uploadBps,latencyMs}`（bps/ms，按登记的整数读数范围；没有 `networkType`、硬件、IP、原始测量时间或 ID）；不混用榜单 `userShare`；撤榜不改变私存令牌。客户端仅从 Hub 投影读展示。`404` 隐藏异主/无结果；本人版冲突 `409 conflict`；确认的当前记录不符独立口径 `422 invalid_score`；暂缺可信端口 `503`。任一失败整次拒绝，不能剥离再发，回执失败整笔回滚。展示只在作者合法当前私有快照或帖的同版公开释放，不进入榜单或比较；下架后不公开，案件按最小授权留证，不需复制成绩私有原件。版定之后榜单撤回、成绩到期或清本机不改已单独分享的帖子快照（确认页须告知；删帖/下架才退帖公开；成绩删除不反向读取或改写已分离快照，异常隐私处置另授权）。待审只保存同版不可变快照、末图收敛不再查询成绩或发起公开动作。这个取代旧社区首见轮次定所有权，且与成绩的独立公开合同一致。

### 可替换性与 API 演进验收

1. **私有文件边界**：仅替换 F1 受控测试对象适配，复验签发、封存、净化、授权及撤销；社区代码不另建存储。缺 F1/R3/R8 权威事实时不得启用真实媒体，不添加能力开关或放宽授权。
2. **审核边界**：用平台回环替身复跑文本及异步媒体结果、冲突和错版。只允许平台变更微信协议及回调组合；不增第二路径或社区审核提供者。
3. **添加分类或另一个应用**：分类修改 `posts` 的准入枚举/筛选及 API DTO/OpenAPI及小程序分类文案，无需改话题、图片或举报事务；本次用隔离的扩展兼容夹具验证未知分类 `422`、旧分类和其游标不变。另一应用以自己的身份及显式产品绑定挂载，复用会话，按需定义自己的社区模型策略；用两个登记应用的同 OpenID 文本及相同实体 ID 夹具验证禁止跨应用读取、角色或能力授予，不提前泛化业务。

1.0 前按实际调用方直接切换合同，不增加旧 DTO、路径、信封或代理。目标客户端按原 Hub 权威、应用、环境与已验证主体隔离会话、缓存、游标和动作；不使用双后端开关或跨后端重放。

## Risks / Trade-offs

- 旧用户键是 AppID/OpenID 的单向带域 HMAC（`server/modules/identity/index.ts`），不可反解；昵称不证明归属。同一真实 AppID 不自动获得历史所有权。默认受控空库、不映射、不导入；如另行批准保留存量，仅允许旧密钥持有人在可信侧按**已认证同应用**身份重新推导旧键，或由权威映射证明，复核孤儿、冲突、未映射用户和撤回/清理义务。无可信映射时仅由另授权运维评估旧库存的只读保留，不给目标包旧云入口，绝不把历史归于任意新用户；会话、授权、回执和审核在途凭证不迁。
- 第三方结果未知、读图下架与读取并发不可追回已发字节；以当前授权读/提交为边界，未确认结果不推断成功，通过草稿、案件和同键重放查证，净化/短 TTL 缩小暴露。
- 代码和仓库记录不是目标云状态。没有可核验的生产库存、实际角色、出入口与上线证据；不能声称云已启用、无存量或可不停机切换。

## Migration Plan

Hub 先独立验证标准 R7 文字／作者，再按可信前置接话题、举报维护、私有媒体及附件。前端可按配对契约和合成请求／宿主替身独立接线，不等可达 Hub；目标包在所有消费者切换后完成 C3 源码、构建和故障闭包。无 C4 或双仓联调。停写只用获准原 Hub 原作用域读证或保持待查；没有明确归因不补发，不以旧云、兼容路由或双写回退。真实库存、合规期限、获准依赖、真实设备及写权切换另签；源码撤除不等同关闭旧权威或删除存量。

## Open Questions

协调共享标准装配/错误、T1 与游标接缝；平台提供正式维护当前角色来源与适用可信执行/撤权端口，域提供对应版 F1 证据；核作者私有已净化引用、旧写者退出及平台停写栅栏。成绩只按已冻结私存窄接口对接，不等真实节点协议或认领实现。真实保留期、媒体资格及生产权限尚未获验。
