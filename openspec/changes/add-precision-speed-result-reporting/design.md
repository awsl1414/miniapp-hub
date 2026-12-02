# Design

## Context

候选与测速传输由测速变更约定；本域消费标准平台应用和当前会话事实，读数仍是用户设备报告。旧 CloudBase 与已有本机记录不是新 Hub 权威。

**2026-12-02 合同修订（用户最终决定）**：私有上报属于服务条款范围内、履行服务所必需，默认开启且不要求逐轮同意。**是否接收上报由部署配置 `reporting_enabled` 决定，用户无权关闭**；只有公开上榜需要逐条明确确认。用途登记、隐私告知与数值政策的数据库行全部取消，改为配置项；旧的登记表、同意端点和 `consentRevision` 一并作废。用户级上报开关（`GET/PUT /me/results/reporting` 与 `precision_speed_result_reporting_prefs` 表）同样作废。

## Goals / Non-Goals

分别保护本机、私存、榜单、匿名比较和社区附件；不是测速代理、跨账号通用同步或通用排行榜。无需真实节点即可验证成果域。生产放行只由配置开关和正式隐私政策决定，不再依赖逐应用登记行。

## Decisions

- **上报零登记**：合格轮次默认私有上报，不查用途表、不查告知版本；没有用户级上报状态，接收与否只看部署配置 `reporting_enabled`。
- **上榜与比较用配置开关**：`leaderboard_enabled`、`comparison_enabled` 默认对外提供（D-10：不拿开关表达功能是否存在）；仅在某个部署确实要隐藏时由运维在 `settings.products.precision_speed.results` 下显式置 `false`。不是数据库行，也不是用户开关。
- **数值政策用配置项 + 代码默认值**：保留期、提交时限、时钟偏差、凭证/票据/回执期限都是配置；节点/方法登记与读数上限删除，读数上限沿用现有采集 `Budget`。
- **隐私告知不单独持久化**：上报依据服务条款与产品隐私政策，上榜依据运维配置开关；不再有 `/results/reporting-notice`。
- **不新增用户级持久状态**：上报偏好不落库；部署开关只在启动配置里。
- 事务最终复核部署配置；动作幂等索引、摘要与归属、公开投影在独立应用域持久管理。服务不可达不代表明确拒绝；客户端始终能看本机当次。

## Risks / Trade-offs

游客凭证丢失即不可恢复服务端归属；认领要仍能证明原游客、当前会话、精确轮次和逐条明确确认，不静默认领。部署关停上报、私有删除、单条撤榜、本机清除和帖子撤回是不同动作。备份物理清除不由即时逻辑断读承诺；客户端加载失败不能把旧列表当成当前证据。配置开关的关闭是全局运维动作，必须保留已公开者的撤回权与本人读删权，不能因关榜困住用户数据。

## Migration Plan

项目未发布，直接替换合同：迁移 `m20261202_030000_precision_speed_result_reporting_prefs` 删除 `precision_speed_result_notices`、`precision_speed_result_purposes`、`precision_speed_result_policies`、`precision_speed_result_registrations` 四张表，并移除私有结果行上的 `consent_generation`、`consent_revision` 列。用户开关作废后再加一笔可回退迁移 `m20261202_040000_drop_precision_speed_result_reporting_prefs`：`up` 删除 `precision_speed_result_reporting_prefs`（只存用户偏好、无外键引用，删表即可），`down` 按原定义重建。已按旧 030000 建过表的库因此收敛到同一结构。旧记录不补传、不双写、不迁旧云权属。启动时严格反序列化配置，未知键或越界值直接拒启；缺省值由代码提供。上报开关是部署设置，不影响 `enabled` 装配、测速与社区。前端独立验证本仓适配与页面后退云，不做跨仓回环。

## Configuration

`settings.products.precision_speed.results`，与 `candidates`/`catalog`/`health` 同级；`serde(deny_unknown_fields)` 严格反序列化，缺省值即下表默认。

| 键 | 默认 | 含义 |
| --- | --- | --- |
| `reporting_enabled` | `true` | 上报接收总开关；关闭时保存一律返回 `{outcome:"disabled"}` 且不落库，已存数据仍可读删与公开撤回。`PS_RESULTS_REPORTING` |
| `leaderboard_enabled` | `true` | 公开预览与发布总开关；关闭时不做新发布、不提供公开投影。榜单读取与本人撤回不受它影响 |
| `comparison_enabled` | `true` | 匿名比较总开关 |
| `retention_ms` | `2592000000`（30 天） | 私有成绩保留期，`retainedUntilMs = savedAtMs + retention_ms` |
| `max_submit_age_ms` | `3600000`（1 小时） | 完成时间到保存的最大时延，`now < completedAtMs + max_submit_age_ms` |
| `max_future_skew_ms` | `300000`（5 分钟） | 允许的完成时间未来偏差 |
| `guest_ttl_ms` | `86400000`（1 天） | 游客凭证有效期 |
| `claim_ticket_ttl_ms` | `86400000`（1 天） | 认领短票有效期 |
| `receipt_ttl_ms` | `604800000`（7 天） | 原动作回执可查证期 |

数值取值须为正安全整数且 `<= 2^53-1`；`retention_ms`、`max_submit_age_ms` 为 0 启动即拒。读数上限不再配置也不登记，服务端沿用采集侧 `Budget` 的额度约束，不在成绩域另立上限。

## HTTP Contract

根为 /api/v1/apps/{app}/precision-speed。资源 ID、roundId 和动作键采用规范小写 UUID v4，客户端仅用经验证的宿主安全随机源生成轮次和动作键。纯匿名入口不消费会话，客户端不带身份。一律 HTTPS、no-store、可信 x-request-id；沿用 {code,message,details}，无安全细节为 null，消费端严格核必要字段并接受相容新增字段。

**统一错误**：语法无效 JSON、畸形查询编码或损坏 HTTP 报文给 400 bad_request；语法有效但重复成员（含嵌套）、未知字段（含旧 `consentRevision`）、类型/值域/前置头或语义输入不符，给 422 invalid_input；禁止解析成会静默覆盖的 map 后再校验。重复查询键也为 422。认证失败 401 unauthorized（见下）；上榜公开未受理 403 `leaderboard_disabled`，匿名比较未受理 403 `comparison_disabled`，均为部署受理范围的运维状态，不得说成产品功能未启用；应用未启用/不符、资源不存在或不属于当前主体 404 not_found，旧 `reporting-consent`、`reporting-notice` 等已删路由同样 404；409 idempotency_conflict / revision_conflict / claim_conflict 仅返回有权归因的冲突；资格无效按 422 invalid_input，必要时安全 details.kind=result_ineligible；429 too_many_requests 带正秒 Retry-After；503 service_unavailable 仅表示依赖或配置读取失败，不提示盲重试。保持 413/415 原边界，不输出坏字段原值、令牌或版本归属。

**仅产品结果路由的认证**：A 是既有 Authorization: Bearer <session>，原路径与解析、挑战、登录/撤销/失效行为不变；G 是单值 Authorization: PrecisionGuest <opaque>（按认证方案规则不区分 scheme 大小写，秘密区分大小写）。令牌由本站 results/guest-credentials 签发，高熵不透明、持久但有界、绑定 Hub 环境/应用 UUID/游客主体，仅证明身份；只作身份，不承载上报权限。G/A 路由任选其一且不得降级；AG 仅在认领预览/确认及 claim 回执用一个有效 Bearer 加单值 X-Precision-Guest-Token，不能用两个 Authorization。其它成绩路由若带单个不适用的专用头则 422；重复 Authorization、折叠列表/逗号、AG 重复或缺失专用头、错误方案、无效或跨应用凭据均 401，绝不选首值或退成游客。

**挑战与客户端／OAS**：A 或 AG 401 仅 WWW-Authenticate: Bearer（AG 的缺/坏游客证据不触发自动登录或自动补签，须在原确认页处理）；任选 A/G 若已清楚选择 A 则保留原 Bearer challenge，已选 G 则仅 PrecisionGuest，缺头或无法选择时同时声明两个挑战（独立 header 值或等价列表）。登录专用路由收到 G 也是 401 Bearer。客户端依原请求模式区分 G 与 A/AG，游客失效只回到本机/重新获取凭证，不清账号会话、不触发现有登录拦截器；账号原登录/撤销流程照旧，失败不重放写。OAS 仅成绩标准路由新建 http scheme precisionGuest；A/G 用并列 Security Requirement（OR），AG 用原 bearer 与仅用于认领的 header apiKey 置于同一 requirement（AND）；匿名 security: []，未交付不发布。不得修改平台共用 auth、OAS Bearer 或其他路径。

| Method / Path | operationId | 权限 | 请求 → 成功响应 |
| --- | --- | --- | --- |
| POST `/results/guest-credentials` | `issuePrecisionResultGuestCredential` | 匿名，无账号头 | 无正文 → 201 `{guestToken,expiresAtMs}`；只为本应用、不可预测、可撤销，无轮次和权限来自客户端 |
| PUT `/me/results/{resultId}` | `savePrecisionResult` | G/A | `SaveBody`，轮次即幂等键；200 首写/同键同摘要均 `Receipt` 含 `{resultId,revision,retainedUntilMs,comparisonKey}`；部署关停上报时 200 `{outcome:"disabled"}` 且不落库、不占原动作键 |
| GET `/me/results` | `listOwnPrecisionResults` | G/A | `limit` 默认 20、1–50，`cursor` 可选 → 200 `{items:[PrivateResult],nextCursor,asOfMs}`，按 `completedAtMs DESC,resultId DESC`，每页重验本人、未到期 |
| GET `/me/results/{resultId}` | `getOwnPrecisionResult` | G/A | 无 → 200 `PrivateResult` |
| DELETE `/me/results/{resultId}` | `deleteOwnPrecisionResult` | G/A | `X-Expected-Revision` + 动作键 → 200 `Receipt`，同事务退出私读、榜单、对比；不承诺备份物理消除 |
| POST `/me/results/{resultId}/claim-previews` | `previewPrecisionResultClaim` | AG | 无正文 → 201 `{claimToken,expiresAtMs,resultId,revision,summary,retainedUntilMs}`，仅已有未过期同应用游客成绩、当前会话；客户端确认 UI 展示当前账号目标与历史留存，不批量 |
| PUT `/me/results/{resultId}/claim` | `claimPrecisionResult` | AG | `{claimToken}` + 动作键 → 200 `Receipt`；短票绑定应用、游客、原结果版、当前精确会话及该账号，取这些资格和领取期限最早；同票原动作才可查验/重放 |
| GET `/me/results/{resultId}/publication-preview` | `previewPrecisionResultPublication` | A | 无 → 200 `{resultId,publicationRevision,state,publicItem,eligible,expiresAtMs}`；不可发布时 `publicItem:null`；`leaderboard_enabled=false` 时 403 `leaderboard_disabled`；此接口不发布 |
| PUT `/me/results/{resultId}/publication` | `publishPrecisionResult` | A | `{expectedPublicationRevision}` + 动作键 → 200 `Receipt`，含 `{resultId,publicationRevision,state,expiresAtMs}`；仅确认预览中的同一版及固定公开范围；`leaderboard_enabled=false` 时 403 `leaderboard_disabled` |
| DELETE `/me/results/{resultId}/publication` | `withdrawPrecisionResultPublication` | A | `X-Expected-Publication-Revision` + 动作键 → 200 `Receipt`，含相同状态字段；已撤回/未公开按当前版幂等无副作用，不能撤掉未知新版；**关榜后仍可用**，用于撤下已公开的本人成绩 |
| GET `/me/results/receipts/{action}/{key}` | `getPrecisionResultReceipt` | 原 G/A；claim 用原 AG | `action=save|delete|claim|publish|unpublish`，save 的 key 为 roundId，其他为原 `Idempotency-Key` → 200 `Receipt` 或 200 `{action,key,outcome:"unresolved"}`，后者不证明未提交；已作废的 `reporting` 与其他未列动作同为 422；普通 404 不解释为确定失败 |
| GET `/leaderboard` | `listPrecisionLeaderboard` | 匿名 | 榜单读取不因部署参数闭锁；`limit`/`cursor` → 200 `{items:[PublicItem],nextCursor,asOfMs}`，`completedAtMs DESC,publishedAtMs DESC,publicationId DESC` |
| POST `/leaderboard/comparisons` | `comparePrecisionLeaderboardSamples` | 匿名 | `comparison_enabled=false` 时 403 `comparison_disabled`；启用时 `{summary,comparisonKey?}` → 200 `{asOfMs,sampleCount,downloadPercentile,uploadPercentile}`；无写入、不缓存，使用 POST 避免读数或私有排除键进入 URL |

## DTO 与资格

- `SaveBody={summary}`；只接受该字段，出现 `consentRevision` 或其他未知字段即 422。`Summary={nodeId,methodId,completedAtMs,downloadBps,uploadBps,latencyMs}`；ID 1–128 ASCII `[A-Za-z0-9._-]`，网络读数采用正安全整数 bit/s（应用层有效字节 ×8 /有效秒，取最接近整数，半数向上）、延迟为非负整数毫秒（同取舍），完成时间为从轮次设备取得的 Unix 毫秒安全整数；小程序仅在展示时换 Mbps 或 MB/s 与取舍小数，百分位用登记的原始 bit/s 整数。不收网络制式、原 IP、设备/用户标识、网络标识、原始流量或候选内容。完成时间须不晚于 `now+max_future_skew_ms` 且满足 `now < completedAtMs+max_submit_age_ms`；且部署配置 `reporting_enabled` 为真（关闭时不开事务、直接返回 `{outcome:"disabled"}`）。数值上限按采集 `Budget`，不另设登记上限。上述指标为设备报告，不是服务端测速证明。
- **上报开关是部署配置**：`reporting_enabled`（默认 `true`）决定 Hub 是否接收新轮次；没有用户级开关，`GET/PUT /me/results/reporting` 与 `precision_speed_result_reporting_prefs` 已删除（路由 404，表由 040000 迁移撤除）。关闭后 Hub MUST NOT 保存新轮次，到达的保存返回 200 `{outcome:"disabled"}`，不落库、不报错、不占原动作键；同一轮次重试得到同一结论。关闭不删除既有私存、不自动撤榜、不影响已另行公开的帖子与本人读删；重新开启不补传关闭期间的轮次。客户端不得自行改写这一状态。
- `PrivateResult={resultId,roundId,revision,summary,savedAtMs,retainedUntilMs,publication,comparisonKey}`，`publication={state:"notPublished"|"published"|"withdrawn"|"expired",publicationId,publicationRevision,expiresAtMs}`，无相应事实的 ID/截止为 null。登录者从本人列表按 `publicationId` 对照榜单，不在匿名榜单标出本人或附版本。`PublicItem={publicationId,nodeId,nodeLabel,methodId,completedAtMs,downloadBps,uploadBps,latencyMs,publishedAtMs,expiresAtMs,source:"userShare"}`，无 roundId、主体、设备或网络字段。`Receipt={action,key,outcome:"applied",appliedAtMs,result}` 为原主体可见的最小回执；delete 的 result 只含 `{resultId}`；save 在部署关停上报时为 `{outcome:"disabled"}`；claim 为 `{resultId,revision,retainedUntilMs,comparisonKey}`。无权、已删除/到期的旧敏感回执不再回传摘要或键，原动作有权且仍在回执窗口时可降到脱敏 `{action,key,outcome:"applied",appliedAtMs,result:null}`；其余 unresolved/404，客户端不得据此复活旧状态。`revision` ≤128 ASCII token，不透明私存版本，认领、私有删除改变有效权属/版本；`publicationRevision` 是独立不透明上榜并发令牌，写入仍最终核本人和私存有效性，发布或撤榜不改该私存令牌。两者不互用，也不是社区帖的正安全整数 revision。公开投影同版等价动作不刷新发布时刻。
- 成绩域不为上报、上榜或比较保存用途/节点/方法登记行；读数上限由采集 `Budget` 约束，口径与时间窗由本变更固定。社区自行管理独立附件用途登记，候选 ID、握手/测速成功、其他资格、旧清单/CloudBase 都不替代。私存 `retainedUntilMs=savedAtMs+retention_ms`（配置收短时不续期）；期满等号立即断读及公开，清理由可信有界作业另行完成。上榜固定截止 `completedAtMs+168h`，撤回再发不延长；私有保留提前结束也立即退出；发布/撤回/删除与榜单及比较投影同事务。`leaderboard_enabled=false` 时公开投影不对外提供，已公开记录保留可撤回状态；恢复开关后按原截止与状态继续，不自动重发。页面以服务端状态为准，失败保留本机，未知不假显示原操作成功。
- 比较不要求保存、登录、开启上报或上榜；仅在用户主动查看比较并明示会发送本轮摘要后执行，拒绝则零请求。仅核 `summary`、数值及 168h 时窗，且 `comparison_enabled=true`；查询按同 app/node/method、当前有效的公开投影，在同一读快照中计算；匿名排除凭据 `comparisonKey` 是私存确认后才发给本人的高熵不透明用途键，仅绑定该应用、该结果和不可变摘要，只能从聚合中排除该本轮，不用于读写其它资源，匹配失败返回 422 通用 `invalid_input` 不暴露主体；未保存/未发布的本轮无样本可排，曾确认私存的本轮必须传键，未确认且不能排除已从其他端发布时先查原回执、显示不可比较，不用匿名公开 ID 猜排。少于 20：两百分位 `null`；否则各为 `floor(100 * strictlyLower/sampleCount)`，平分占分母；榜单退出的记录下一次查询不计。聚合响应不含私有或单条样本。客户端展示时清除已到期旧项，查询失败旧列表/比例标上次查询，不声称已离线验证当前可见性。

## 原动作、开关与存储边界

- 起测前固定当前部署、应用、主体、本机凭证实例和 `roundId`；上报默认开启，不固定告知或同意代次。异步派发及采用结果前复核同一上下文；用户关闭上报后，在途轮次只保留本机，不补传。换号或无法复原的重启只保留本机测量。已出站原请求的迟到回执不贴到新作用域。
- 保存按主体行锁串行化，在最后争用锁之后取可信时点，核主体、部署配置、原槽和期限。部署开关关闭时在开事务前就返回 `{outcome:"disabled"}`，不落库、不报错，也无需与并发写竞争；同一轮仍然幂等。后端不能从完全重构的合法请求辨别原设备轮次，不做全局轮次索引，不新增签票、身份字段或保存 API。
- 除匿名发票和只读预览外的显式动作需要动作键；签发凭据如响应未知，不返回/查找原游客秘密、不自动重签，孤儿凭据没有记录并按 TTL 清理；用户可明确重新开始，绝不替换已有已知游客主体。凭证在 Hub/应用 UUID/环境隔离，存有限期限的不透明高熵凭证与服务端摘要，按部署环境发行空间隔离，永不在 URL/日志；不可用时只用本机，不能重建原归属。游客关闭上报后拒绝新写/重试，已有未到期成绩可读删或明确认领（产品告知此区别）；认领不重传、不重新公开，首个有效账号绑定永久不可改绑。认领后 G 不再读删该成绩，只在原 AG 窗口查原动作，其他账号即使拿到相同游客凭据也不能改绑。
- 结果写以 (应用, 原签发主体, roundId) 定位，认领只改变当前所有者，不改变原幂等归属；同轮同规范摘要在部署接收上报时重放，异摘要冲突，客户端同轮不因登出/换号或认领向新主体重写；服务器不会拿别的主体相同 roundId 推断归属或向其泄露原结果。保存回执查询复验配置与记录自身窗口；认领后原 G 不再领到可读私有 resultId/键。显式动作以 (应用, 原主体, 动作, 原键) 占位并绑定原资源/请求摘要及必要精确会话；先验证原资格和作用域，同键等价返回原效果，不再执行，不同意图冲突。版本变更、部署关停、删除/到期与事务效果排序；拒绝与完成回执不是同一状态；游标 opaque、完整性保护，绑定 app、读者/匿名投影、排序和查询，换作用域拒绝，不固定旧可见性。限额按应用/可验证主体/动作，匿名瞬时保护不得成为身份资料。
- 未确认只查原 `GET receipts` 或仍具原条件时有界同键重放；私传可以在部署接收上报时自动重试，认领/上榜/删除须重新确认仍是原动作才可重放，同版本变化则新预览新动作，不得把未知当未写。退出/换号/作用域变化丢弃确认与待发送；清理后保留最小防重墓碑至原允许写窗关闭，动作到期不复活。停新收/新发布时不试可能首次落地的写，已确认权限下保留读、查原回执、撤回、删除及到期。配置的具体值可按部署调整，但须在启动时通过严格校验；缺失用代码默认值，未知键或非法值拒启。成绩候选不依赖测速目录新鲜、真实节点或社区可用。
- 社区只传 `attachment:{resultId,expectedRevision}`。此 `expectedRevision` 是上游私有 `revision` 不透明令牌（1–128 ASCII `[A-Za-z0-9._-]`），不解析为数字，不与帖外层 `expectedRevision` 或榜单令牌混用。成绩狭接口在同事务给当前同应用已登录本人提供仍有效、未删未过期私存 `{resultId,revision}`、权威规范 `Summary`、稳定摘要及口径版本；不读、不接客户端自报附件结果，也不从榜单、本机、候选或游客凭据推定。最终复核当前会话/私存/期限，与认领、删除串行。跨应用、非本人或无记录不交事实，当前版本冲突只给有权本人，依赖故障不降级。社区掌管独立附件登记、确认和同版存储/公开；按自身登记裁剪固定快照 `attachment:{source:"userShared",nodeLabel,downloadBps,uploadBps,latencyMs}`，没有成绩或轮次 ID、网络制式、IP、设备、原报告或额外字段。榜单继续独立使用 `source:"userShare"`；未上榜不妨碍合法附帖，上榜不授附件权。已另行公开的帖子快照不因撤榜、私存到期/删除或清本机而回写；帖子与榜单独立行权。

## 已作废的设计（2026-12-02）

原因：用户确认私有上报属服务条款所必需，默认开启即可，不要求逐轮同意；上榜与比较用运维配置开关判断，不再需要逐应用数据库审批。以下旧设计整体废弃，不再作为实现依据：

- 四张登记表 `precision_speed_result_notices`、`precision_speed_result_purposes`、`precision_speed_result_policies`、`precision_speed_result_registrations`，以及 `production/registry.rs` 的 `admission()`、`ApprovedPolicy`、`registration()` 等 DB 读取逻辑。
- 上报前必须独立同意的合同：`GET/PUT/DELETE /me/results/reporting-consent`、`GET /results/reporting-notice`、`SaveBody.consentRevision`、`403 consent_required`、`Denial::ConsentRequired/StaleConsent` 与 `ConsentState::{NotGranted,Granted,Withdrawn}`。
- 逐用途（reporting/leaderboard/comparison）分别审批、审批缺失时 `503` 闭锁新增写的做法；节点/方法登记与 `maxDownloadBps/maxUploadBps/maxLatencyMs` 服务端读数上限。
- `noticeVersion`／告知换版重确认、`409 notice_changed`。
- 用户级上报开关（2026-12-02 二次修订后作废）：`GET/PUT /me/results/reporting`、`precision_speed_result_reporting_prefs` 表、`receipts/reporting` 查证分支与 `results/preference.rs` 域模型。上报改由部署配置 `reporting_enabled` 控制，用户无权关闭。

以上内容已由本页新合同取代；历史证据保留在旧提交与验收记录中，不在本设计复述。
