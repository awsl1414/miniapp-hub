# Design

## Context

候选与测速传输由测速变更约定；本域消费标准平台应用和当前会话/有效用途事实，读数仍是用户设备报告。旧 CloudBase 与已有本机记录不是新 Hub 权威。

## Goals / Non-Goals

分别保护本机、私存、榜单、匿名比较和社区附件；不是测速代理、跨账号通用同步或通用排行榜。无需真实节点即可验证成果域，但生产不使用合成登记。

## Decisions

见下方 HTTP Contract。事务最终复核授权代次和版本；动作幂等索引/保留期限和审计、摘要与归属、公开投影在独立应用域持久管理。服务不可达不代表明确拒绝；客户端始终能看本机当次。收口前给本机记录增加已确认 Hub 作用域关联，旧本机记录无关联也不丢。

## Risks / Trade-offs

游客凭证丢失即不可恢复服务端归属；认领要仍能证明原游客、当前会话、精确轮次和明确同意，不静默认领。同意撤回、私有删除、单条撤榜、本机清除和帖子撤回是不同动作。备份物理清除不由即时逻辑断读承诺；客户端加载失败不能把旧列表当成当前证据。

## Migration Plan

未发布合同直接替换。旧记录不补传、不双写、不迁旧云权属。用隔离专库与合成声明验证各路径，正式政策和登记缺失时默认闭锁新增写；在当前权限下保留读/回执/撤回/删除，不另立产品开关。前端独立验证本仓适配与页面后退云，不做跨仓回环。

## HTTP Contract

根为 /api/v1/apps/{app}/precision-speed。资源 ID、roundId 和动作键采用规范小写 UUID v4，客户端仅用经验证的宿主安全随机源生成轮次和动作键。纯匿名入口不消费会话，客户端不带身份。一律 HTTPS、no-store、可信 x-request-id；沿用 {code,message,details}，无安全细节为 null，消费端严格核必要字段并接受相容新增字段。

**统一错误**：语法无效 JSON、畸形查询编码或损坏 HTTP 报文给 400 bad_request；语法有效但重复成员（含嵌套）、未知字段、类型/值域/前置头或语义输入不符，给 422 invalid_input；禁止解析成会静默覆盖的 map 后再校验。此处沿受控社区“先读原始合法 JSON、再严格 DTO”的边界，不给重复成员单立业务码；重复查询键也为 422。认证失败 401 unauthorized（见下）；当前有效主体缺上报授权 403 consent_required；应用未启用/不符、资源不存在或不属于当前主体 404 not_found；409 idempotency_conflict / revision_conflict / claim_conflict / notice_changed 仅返回有权归因的冲突；资格无效按 422 invalid_input，必要时安全 details.kind=result_ineligible；429 too_many_requests 带正秒 Retry-After；503 service_unavailable 不提示盲重试。保持 413/415 原边界，不输出坏字段原值、令牌或版本归属。

**仅产品结果路由的认证**：A 是既有 Authorization: Bearer <session>，原路径与解析、挑战、登录/撤销/失效行为不变；G 是单值 Authorization: PrecisionGuest <opaque>（按认证方案规则不区分 scheme 大小写，秘密区分大小写）。令牌由本站 results/guest-credentials 签发，高熵不透明、持久但有界、绑定 Hub 环境/应用 UUID/游客主体，仅证明身份。私存写意向绑定由当前同意事实签发的不透明授权代次，撤回不轮换身份凭证；不作平台会话、社区写凭证、榜单会话或请求第三方节点。G/A 路由任选其一且不得降级；AG 仅在认领预览/确认及 claim 回执用一个有效 Bearer 加单值 X-Precision-Guest-Token，不能用两个 Authorization。其它成绩路由若带单个不适用的专用头则 422；重复 Authorization、折叠列表/逗号、AG 重复或缺失专用头、错误方案、无效或跨应用凭据均 401，绝不选首值或退成游客。

**挑战与客户端／OAS**：A 或 AG 401 仅 WWW-Authenticate: Bearer（AG 的缺/坏游客证据不触发自动登录或自动补签，须在原确认页处理）；任选 A/G 若已清楚选择 A 则保留原 Bearer challenge，已选 G 则仅 PrecisionGuest，缺头或无法选择时同时声明两个挑战（独立 header 值或等价列表）。登录专用路由收到 G 也是 401 Bearer。客户端依原请求模式区分 G 与 A/AG，游客失效只回到本机/重新明确授权，不清账号会话、不触发现有登录拦截器；账号原登录/撤销流程照旧，失败不重放写。OAS 仅成绩标准路由新建 http scheme precisionGuest；A/G 用并列 Security Requirement（OR），AG 用原 bearer 与仅用于认领的 header apiKey 置于同一 requirement（AND）；匿名 security: []，未交付不发布。不得修改平台共用 auth、OAS Bearer 或其他路径。

| Method / Path | operationId | 权限 | 请求 → 成功响应 |
| --- | --- | --- | --- |
| GET `/results/reporting-notice` | `getPrecisionResultReportingNotice` | 匿名 | 无 → 200 `Notice`（有合规政策才可用） |
| POST `/results/guest-credentials` | `issuePrecisionResultGuestCredential` | 匿名，无账号头 | `{noticeVersion}`（仅在已读告知并明确同意后请求；不代替授权同意写入）→ 201 `{guestToken,expiresAtMs}`；只为本应用、不可预测、可撤销，无轮次和权限来自客户端 |
| GET `/me/results/reporting-consent` | `getPrecisionResultReportingConsent` | G/A | 无 → 200 `Consent` |
| PUT `/me/results/reporting-consent` | `grantPrecisionResultReportingConsent` | G/A | `{noticeVersion,expectedRevision}` + 动作键 → 200 `Receipt`（`result: Consent`）；仅明确同意操作 |
| DELETE `/me/results/reporting-consent` | `withdrawPrecisionResultReportingConsent` | G/A | `X-Expected-Revision` + 动作键 → 200 `Receipt`（`result: Consent`，状态 withdrawn），先停发再请求，失联标未确认 |
| PUT `/results/{roundId}` | `savePrecisionResult` | G/A | `SaveBody`，轮次即幂等键；201 首写/200 同键同摘要，均 `Receipt` 含 `{resultId,revision,retainedUntilMs,comparisonKey}` |
| GET `/me/results` | `listOwnPrecisionResults` | G/A | `limit` 默认 20、1–50，`cursor` 可选 → 200 `{items:[PrivateResult],nextCursor,asOfMs}`，按 `completedAtMs DESC,resultId DESC`，每页重验本人、未到期 |
| GET `/me/results/{resultId}` | `getOwnPrecisionResult` | G/A | 无 → 200 `PrivateResult` |
| DELETE `/me/results/{resultId}` | `deleteOwnPrecisionResult` | G/A | `X-Expected-Revision` + 动作键 → 200 `Receipt`，同事务退出私读、榜单、对比；不承诺备份物理消除 |
| POST `/me/results/{resultId}/claim-previews` | `previewPrecisionResultClaim` | AG | 无正文 → 201 `{claimToken,expiresAtMs,resultId,revision,summary,retainedUntilMs}`，仅已有未过期同应用游客成绩、当前会话；客户端确认 UI 展示当前账号目标与历史留存，不批量 |
| PUT `/me/results/{resultId}/claim` | `claimPrecisionResult` | AG | `{claimToken}` + 动作键 → 200 `Receipt`；短票绑定应用、游客、原结果版、当前精确会话及该账号，取这些资格和领取期限最早；同票原动作才可查验/重放 |
| GET `/me/results/{resultId}/publication-preview` | `previewPrecisionResultPublication` | A | 无 → 200 `{resultId,publicationRevision,state,publicItem,eligible,expiresAtMs}`；不可发布时 `publicItem:null`，仍可识别可撤回的已公开版；此接口不发布 |
| PUT `/me/results/{resultId}/publication` | `publishPrecisionResult` | A | `{expectedPublicationRevision}` + 动作键 → 200 `Receipt`，含 `{resultId,publicationRevision,state,expiresAtMs}`；仅确认预览中的同一版及固定公开范围 |
| DELETE `/me/results/{resultId}/publication` | `withdrawPrecisionResultPublication` | A | `X-Expected-Publication-Revision` + 动作键 → 200 `Receipt`，含相同状态字段；已撤回/未公开按当前版幂等无副作用，不能撤掉未知新版 |
| GET `/me/results/receipts/{action}/{key}` | `getPrecisionResultReceipt` | 原 G/A；claim 用原 AG | `action=save|consent-grant|consent-withdraw|delete|claim|publish|unpublish`，save 的 key 为 roundId，其他为原 `Idempotency-Key` → 200 `Receipt` 或 200 `{action,key,outcome:"unresolved"}`，后者不证明未提交；普通 404 不解释为确定失败 |
| GET `/leaderboard` | `listPrecisionLeaderboard` | 匿名 | `limit`/`cursor` 如上 → 200 `{items:[PublicItem],nextCursor,asOfMs}`，`completedAtMs DESC,publishedAtMs DESC,publicationId DESC` |
| POST `/leaderboard/comparisons` | `comparePrecisionLeaderboardSamples` | 匿名 | `{summary,comparisonKey?}` → 200 `{asOfMs,sampleCount,downloadPercentile,uploadPercentile}`；无写入、不缓存，使用 POST 避免读数或私有排除键进入 URL |

## DTO 与资格

- `Notice={purpose:"precision-speed-result-reporting",noticeVersion,recipient,purposeText,fields,retentionMs,withdrawalText,deletionText}`；`fields` 只列 Summary 字段。`Consent={state:"notGranted"|"granted"|"withdrawn",revision,noticeVersion,grantedAtMs,expiresAtMs}`；无授权时各时刻 null；声明换版或期限等号不有效。授权 revision 不透明，后端代次单调变动；无记录也提供稳定初始 revision。授权动作加 `Idempotency-Key`，显式确认，脚本不得自动授予；删同意不删既有私存、不自动撤榜、不影响已另行公开的帖子。暂定单独产品用途，不把成绩纳入 `/me/profile-data`，消费平台当前会话/隐私事实，不改公共会话协议。
- `Summary={nodeId,methodId,completedAtMs,downloadBps,uploadBps,latencyMs}`；`SaveBody={summary,consentRevision}`。ID 1–128 ASCII `[A-Za-z0-9._-]`，网络读数采用正安全整数 bit/s（应用层有效字节 ×8 /有效秒，取最接近整数，半数向上）、延迟为非负整数毫秒（同取舍），完成时间为从轮次设备取得的 Unix 毫秒安全整数；小程序仅在展示时换 Mbps 或 MB/s 与取舍小数，百分位用登记的原始 bit/s 整数。除业务明示的 canonical 字段外拒绝其他请求字段，不收网络制式、原 IP、设备/用户标识、网络标识、原始流量或候选内容。服务端上限按已核准登记的 `maxDownloadBps/maxUploadBps/maxLatencyMs`，完成时间须不晚于 `now+maxFutureSkewMs` 且在 `[grantedAtMs, now+maxFutureSkewMs]`，并满足 `now < completedAtMs+maxSubmitAgeMs`；当前授权与完成时有效同一代次都要求，客户端只从本轮开始已知授权上下文发送，不补传授权前旧轮；政策按绝对时钟与事务最终复核，不因断网/回拨复活。上述指标为设备报告，不是服务端测速证明。
- `PrivateResult={resultId,roundId,revision,summary,savedAtMs,retainedUntilMs,publication,comparisonKey}`，`publication={state:"notPublished"|"published"|"withdrawn"|"expired",publicationId,publicationRevision,expiresAtMs}`，无相应事实的 ID/截止为 null。登录者从本人列表按 `publicationId` 对照榜单，不在匿名榜单标出本人或附版本。`PublicItem={publicationId,nodeId,nodeLabel,methodId,completedAtMs,downloadBps,uploadBps,latencyMs,publishedAtMs,expiresAtMs,source:"userShare"}`，无 roundId、主体、设备或网络字段。`Receipt={action,key,outcome:"applied",appliedAtMs,result}` 为授权可见的原效果最小回执；delete 的 result 只含 `{resultId}`；授权动作为 `Consent`；claim 为 `{resultId,revision,retainedUntilMs,comparisonKey}`。无权、已删除/到期的旧敏感回执不再回传摘要或键，原动作有权且仍在回执窗口时可降到脱敏 `{action,key,outcome:"applied",appliedAtMs,result:null}`；其余 unresolved/404，客户端不得据此复活旧状态。`revision` ≤128 ASCII token，不透明私存版本，认领、私有删除改变有效权属/版本；`publicationRevision` 是独立不透明上榜并发令牌，写入仍最终核本人和私存有效性，发布或撤榜不改该私存令牌。两者不互用，也不是社区帖的正安全整数 revision。公开投影同版等价动作不刷新发布时刻。
- 成绩域按上报、上榜及匿名比分别登记同应用节点/方法，口径/时间/读数范围显式；社区自行管理独立附件用途登记，候选 ID、握手/测速成功、其他资格、旧清单/CloudBase 都不替代登记。私存 `retainedUntilMs=savedAtMs+retentionMs`（可因合规收短，不续期）；期满等号立即断读及公开，清理由可信有界作业另行完成。上榜固定截止 `completedAtMs+168h`，撤回再发不延长；私有保留提前结束也立即退出；发布/撤回/删除与榜单及比较投影同事务。页面以服务端状态为准，失败保留本机，未知不假显示原操作成功。
- 比较不要求保存、登录、同意私传或上榜；仅在用户主动查看比较并明示会发送本轮摘要后执行，拒绝则零请求。仅核 `summary` 的独立比较登记、数值及 168h 时窗；查询按同 app/node/method、当前有效的公开投影，在同一读快照中计算；匿名排除凭据 `comparisonKey` 是私存确认后才发给本人的高熵不透明用途键，仅绑定该应用、该结果和不可变摘要，只能从聚合中排除该本轮，不用于读写其它资源，匹配失败返回 422 通用 `invalid_input` 不暴露主体；未保存/未发布的本轮无样本可排，曾确认私存的本轮必须传键，未确认且不能排除已从其他端发布时先查原回执、显示不可比较，不用匿名公开 ID 猜排。少于 20：两百分位 `null`；否则各为 `floor(100 * strictlyLower/sampleCount)`，平分占分母；榜单退出的记录下一次查询不计。聚合响应不含私有或单条样本。客户端展示时清除已到期旧项，查询失败旧列表/比例标上次查询，不声称已离线验证当前可见性。

## 原动作、授权与存储边界

- 起测前固定当前部署、应用、主体、本机凭证实例、已确认同意代次及期限、`roundId` 和回调代号；异步派发及采用结果前复核仍为同一上下文。晚授、撤后再授、换号或无法复原的重启只保留本机测量。已出站原请求可能仍以原授权完成，不能将其迟到回执贴到新作用域。
- 保存与撤回按同一权威同意事实串行化，在最后争用锁之后取可信时点，核主体、政策、登记、当前授权、原槽和期限。对外同意代次按部署、应用、主体及用途隔离，不直接暴露可能跨主体相等的计数。无有效同意给 `403 consent_required`，当前有权但带其他代次给 `422 invalid_input`，不查错误令牌归属。历史授予回执不能恢复当前同意，只能重新读取当前事实。后端不能从完全重构的合法请求辨别原设备轮次，不做全局轮次索引，不新增签票、身份字段或保存 API。

- 除匿名发票和只读预览外的显式动作需要动作键；签发凭据如响应未知，不返回/查找原游客秘密、不自动重签，孤儿凭据没有同意也无记录并按 TTL 清理；用户可明确重新开始首次授权，绝不替换已有已知游客主体。凭证在 Hub/应用 UUID/环境隔离，存有限期限的不透明高熵凭证与服务端摘要，按部署环境发行空间隔离，永不在 URL/日志；不可用时只用本机，不能重建原归属。游客授权撤回拒绝新写/重试，已有未到期成绩可读删或明确认领（产品告知此区别）；认领不复制授权、不重传、不重新公开，首个有效账号绑定永久不可改绑。认领后 G 不再读删该成绩，只在原 AG 窗口查原动作，其他账号即使拿到相同游客凭据也不能改绑。
- 结果写以 (应用, 原签发主体, roundId) 定位，认领只改变当前所有者，不改变原幂等归属；同轮同规范摘要在仍有效的原授权下重放，异摘要冲突，客户端同轮不因登出/换号、重新授权或认领向新主体重写；服务器不会拿别的主体相同 roundId 推断归属或向其泄露原结果。保存回执查询也复验当前原授权代次；认领后原 G 不再领到可读私有 resultId/键。显式动作以 (应用, 原主体, 动作, 原键) 占位并绑定原资源/请求摘要/授权代次及必要精确会话（撤回同意的确认响应丢失仍可按原有效身份查原撤回；授权已被此次动作撤回不构成查证障碍）；先验证原资格和作用域，同键等价返回原效果，不再执行，不同意图冲突。版本变更、撤权、删除/到期与事务效果排序；拒绝与完成回执不是同一状态；游标 opaque、完整性保护，绑定 app、读者/匿名投影、排序和查询，换作用域拒绝，不固定旧可见性。限额按应用/可验证主体/动作，匿名瞬时保护不得成为身份资料。
- 未确认只查原 `GET receipts` 或仍具原条件时有界同键重放；私传可以在原授权内自动重试，认领/上榜/撤回/删除须重新确认仍是原动作才可重放，同版本变化则新预览新动作，不得把未知当未写。退出/换号/作用域变化丢弃确认与待发送；清理后保留最小防重墓碑至原允许写窗关闭，动作到期不复活。停新收/新发布时不试可能首次落地的写，已确认权限下保留读、查原回执、撤回、删除及到期。生产政策/额度的具体值（notice、`retentionMs`、授权/凭证/票据/动作查证期限、保存时窗与时钟偏差、登记上下限和限流）须受批准输入，缺失拒绝新增，不能把夹具值上生产。成绩候选不依赖测速目录新鲜、真实节点或社区可用。
- 社区只传 `attachment:{resultId,expectedRevision}`。此 `expectedRevision` 是上游私有 `revision` 不透明令牌（1–128 ASCII `[A-Za-z0-9._-]`），不解析为数字，不与帖外层 `expectedRevision` 或榜单令牌混用。成绩狭接口在同事务给当前同应用已登录本人提供仍有效、已确认、未删未过期私存 `{resultId,revision}`、权威规范 `Summary`、稳定摘要及登记口径版本；不读、不接客户端自报附件结果，也不从榜单、本机、候选或游客凭据推定。最终复核当前会话/私存/期限，与认领、删除串行。跨应用、非本人或无记录不交事实，当前版本冲突只给有权本人，依赖故障不降级。社区掌管独立附件登记、确认和同版存储/公开；按自身登记裁剪固定快照 `attachment:{source:"userShared",nodeLabel,downloadBps,uploadBps,latencyMs}`，没有成绩或轮次 ID、网络制式、IP、设备、原报告或额外字段。榜单继续独立使用 `source:"userShare"`；未上榜不妨碍合法附帖，上榜不授附件权。已另行公开的帖子快照不因撤榜、私存到期/删除或清本机而回写；帖子与榜单独立行权。
