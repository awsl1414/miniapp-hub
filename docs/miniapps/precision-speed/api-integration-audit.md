# Precision Speed 后端接口与前端接入报告

**核对日期：** 2026-12-01 21:47 CST。**举报与维护补充：** 2026-12-01 22:35 CST，基线 `dev@0f3ff07`。**维护能力声明补充：** 2026-12-02 19:47 CST，基线 `dev@d1d9a09`：`GET .../me/context` 的 `canModerate` 改读维护角色表，不再固定 `false`。**基线：** Miniapp Hub `dev@61850c5`（已含 `38dd283` 标准装配文字社区、`6a1813d` 把社区装配移到产品边界、`3de04f2` 资料副本与擦除迁到 `/me/profile-data`、`1fc2827` 拆分两册 OpenAPI、`77bd97b` 标准社区话题读、`f96e8a2` 公网出口自查），Precision Speed 小程序 `dev@6865ea3`。

**上一轮核对时的小程序主工作树有 30 项未提交改动**（`docs/product/`、`openspec/changes/adapt-community-to-miniapp-hub` 等改动文档、`src/pages/community/compose.vue`、`project.config.json`）。本报告只把它们当作只读参考，**不当作已合入**；下文的「前端现状」一律以 `dev@6865ea3` 已提交内容为准，涉及工作树时单独标注。

**本报告只回答「Hub 有哪些接口、前端接没接」**，不是规划，不是验收证明，也不替代阶段验收。发布判据见[阶段交接](stage-handoff.md)与[双仓派发计划](dispatch-plan.md)；实测条件和待用户真机项见[验收记录](verification.md)。

**未检查：** 线上/生产配置与实际生效值、在用小程序包版本、生产数据库库存与迁移状态、真实微信 AppID 与合法域名登记、真机、留存保留与擦除的实际执行。文中所有「已注册」「有接口」都是静态装配事实，不代表已在任何环境启用或通过真机验收。

**结论（基线更新）：** 本节写于 `dev@61850c5`，当时结论是「小程序侧只有匿名选站真正接到 Hub；登录、资料、社区读写、话题、配图、成绩、榜单、举报维护全部仍走原微信云开发 `precision_business`」。此后 `dev@ba9ce86` 已把成绩与榜单接成标准 HTTP（计数见后文）。小程序侧此后也推进到 `ff1fac4`：受信门控开启时历史、话题、社区文字/作者与登录会话切到 Hub R7；媒体前端仍走旧云；举报与维护 Hub 已实现 4 个标准操作（`/precision-speed/community/reports**`）、前端未接；因此「小程序侧仍未指向这些路径」只对早期基线成立，按第六节现行结论更新。社区不再是「受控注入才挂载」，也换了路径前缀，上一版报告中第二、三节关于社区可用性的判断整体作废，详见[第五节](#五与上一版报告和协调者初查的差异)。

## 一、当前标准装配的真实操作

以 [`openapi.json`](../../api/openapi.json)（标准小程序客户端册）、[`openapi-service.json`](../../api/openapi-service.json)（微信服务间回调册）和 [`routes()`](../../../src/app.rs#L219) 为准。两册均已通过 `cargo api-docs --check`（输出 `docs/api/openapi.json 已同步。` / `docs/api/openapi-service.json 已同步。`）。

- 客户端册：**49 条路径、67 个操作**，全部以 `/api/v1/apps/` 开头，由 [`tests/requests/openapi.rs`](../../../tests/requests/openapi.rs) 断言 `client.len() == 67`。
- 服务间册：**1 条路径、2 个操作**，即 `GET/POST /webhooks/wechat/apps/{app}`（[`wechat_callback.rs:17`](../../../src/controllers/webhooks/wechat_callback.rs#L17)）。
- 同一测试断言标准启动注册的方法/路径集合恰等于两册之并集（[`tests/requests/openapi.rs:100`](../../../tests/requests/openapi.rs#L100)），因此不存在「装了但没导出」或「导出了但没装」的标准路由。唯一不导出的已注册路由是微信取图内部路径 `/internal/wechat-media-review/`（[`review_url.rs:10`](../../../src/integrations/wechat/media_safety/review_url.rs#L10)，测试显式禁止导出 `/internal/` 前缀）。

| 分组 | 方法 + 路径（相对 `/api/v1/apps/{app}`） | 注册点 |
| --- | --- | --- |
| 会话 | `POST /platform/auth/sessions`、`GET /platform/auth/me`、`DELETE /platform/auth/sessions/current` | [`miniapp_sessions.rs:22-24`](../../../src/controllers/platform/miniapp_sessions.rs#L22) |
| 资料与隐私 | `GET /platform/privacy/notice`、`GET/PATCH /platform/profile`、`GET/POST /platform/privacy/consents`、`DELETE /platform/privacy/consents/{purpose}`、`GET/DELETE /platform/privacy/data`、`POST /platform/phone/verifications`、`DELETE /platform/phone` | 路径常量 [`profile_privacy.rs:36-43`](../../../src/controllers/platform/profile_privacy.rs#L36)、装配 [`routes()`](../../../src/controllers/platform/profile_privacy.rs#L50) |
| 头像 | `POST /platform/avatar/uploads`、`PUT /platform/avatar/uploads/{uploadId}`、`GET/DELETE/HEAD /platform/avatar` | [`avatar_http.rs:14-16`](../../../src/controllers/platform/profile_privacy/avatar_http.rs#L14) |
| 私有暂存 | `POST /platform/files`、`GET/PUT/POST /platform/files/{uploadId}` | [`private_files.rs:28-34`](../../../src/controllers/platform/private_files.rs#L28) |
| 精准测速公开读取 | `GET /precision-speed/candidates`、`GET /precision-speed/public-egress` | [`precision_speed.rs:20-54`](../../../src/controllers/miniapps/precision_speed.rs#L20) |
| 文字社区与配图（19 路径 / 24 操作） | `GET/POST /precision-speed/community/posts`、`GET/DELETE /precision-speed/community/posts/{postId}`、`GET/POST /precision-speed/community/posts/{postId}/replies`、`POST /precision-speed/community/posts/{postId}/revisions`、`DELETE /precision-speed/community/replies/{replyId}`、`GET/POST /precision-speed/community/reports`、`GET /precision-speed/community/reports/{reportId}`、`POST /precision-speed/community/reports/{reportId}/resolution`、`GET /precision-speed/community/me/posts`、`GET /precision-speed/community/me/posts/{postId}`、`GET /precision-speed/community/me/drafts/{draftId}/submission`、`GET /precision-speed/community/me/context`、`GET /precision-speed/community/topics`、`GET /precision-speed/community/topics/{topicId}/posts`、`POST /precision-speed/community/me/drafts/{draftId}/images`、`PUT /precision-speed/community/me/drafts/{draftId}/images/{imageId}`、`DELETE /precision-speed/community/me/drafts/{draftId}/images/{imageId}`、`POST /precision-speed/community/posts/{postId}/image-grants`、`GET /precision-speed/community/images/{imageId}/{variant}`、`DELETE /precision-speed/community/me/images/{imageId}` | [`precision_speed_community.rs:37-60`](../../../src/controllers/miniapps/precision_speed_community.rs#L37) |

两处容易误读的装配细节：

- **社区路由无条件注册，但只对声明了产品的应用生效。** [`routes()`](../../../src/app.rs#L221) 不需要「显式注入 `Community`」；应用键由 [`resolve_community`](../../../src/app.rs#L82) 交给 `ProductBindings::resolve(key, Product::PrecisionSpeed)`（[`products.rs:64`](../../../src/platform/applications/products.rs#L64)）解析，未声明 `product: precision-speed` 的键返回 `not_found`。另外只要存在启用的 precision-speed 应用，启动就要求 `community_cursor_key_env` 指向独立秘密，缺省直接拒绝启动（[`startup.rs:58-66`](../../../src/miniapps/precision_speed/startup.rs#L58)）。
- **候选与社区共用同一道产品门，但发布条件与限额各自独立。** 候选运行时的应用清单取自启用绑定里 `product: precision-speed` 的那些键（[`app.rs:147-161`](../../../src/app.rs#L147)）；旧的 `capabilities.speed_test_candidates` 开关已随 `377594e` 退役，[`Capabilities`](../../../src/platform/settings.rs#L173) 严格拒绝未知键。因此「有测速候选」与「有社区路由」需要同一绑定，但候选仍需有效发布代与合格节点，社区仍需独立游标签名秘密。

**已退役的旧路径与旧册：** 旧社区根 `/api/v1/apps/{app}/community/**` 已返回 `404`，受控社区册 `docs/api/openapi-controlled.json` 在 `38dd283` 删除。同一测试对 `/api/v1/apps/example/community/posts`、`/api/v1/apps/example/test-community-cases/reports`、`/api/v1/apps/example/test-community-cases/moderation/reports` 逐条断言 `404`（[`tests/requests/openapi.rs:106`](../../../tests/requests/openapi.rs#L106)）；`/precision-speed/community/reports` 不再是退役路径，它已是标准操作。

**举报与维护已进入标准装配。** 四个 handler 从仅测试环境可用的 `cases_fixture_routes` 移入 [`routes()`](../../../src/controllers/miniapps/precision_speed_community.rs#L37)，前缀为 `/api/v1/apps/{app}/precision-speed/community`：`POST /reports`（已登录用户举报他人公开文字）、`GET /reports`（维护者队列）、`GET /reports/{reportId}`（维护者案件详情）、`POST /reports/{reportId}/resolution`（维护者处置）。旧夹具前缀 `/api/v1/apps/{app}/test-community-cases/**` 已删除，标准装配对 `/reports` 与 `/moderation/reports` 均返回 `404`。授权只看 `precision_speed_community_moderation_maintainers` 角色表：读与处置在事务内加 `lock_shared` 判定（[`roles.rs:21`](../../../src/miniapps/precision_speed/community/moderation/roles.rs#L21)），`/me/context` 的 `can_moderate` 只读同一张表（[`roles.rs:12`](../../../src/miniapps/precision_speed/community/moderation/roles.rs#L12)），两者不再分叉。

## 二、已接入且前端已用

只有匿名选站与直连测速一项，与上一版报告一致，本轮复核仍然成立。

| 能力 | Hub 后端 | 小程序前端与验收 |
| --- | --- | --- |
| 匿名选站与直连测速 | [`GET /api/v1/apps/{app}/precision-speed/speed-tests/candidates`](../../api/openapi.json) 在标准启动注册，按 `product: precision-speed` 绑定启用，另有发布代与合格节点门；只返回通过微信双栏、端点事实与当前健康／计量筛选的候选，Hub 不承载测速字节。微信双栏（`precision_speed_domain_sync`）与健康／计量（`precision_speed_health_measure`）写入口已交付但默认关闭、只经回环替身验证；未启用或未产生有效证据时真实部署仍返回 `503`，`200` 只由隔离 Rust 用例用合成证据验证。 | 首页点「开始」或「重测」才请求候选，选定后直连同一节点测延迟、下载、上传。归属默认关闭：`readIpHintConsent: () => false`，当前构建恒定传 `use_ip_hint=false`，前端没有单轮归属选择入口。V1 首页在完整成功后自动保留本机历史（最近 100 条），不写 Hub 远端。V0 10/10，其中 8 个场景走真实回环 Hub，共 16 次候选 `GET`；微信宿主与测速站为替身。 |

> **历史快照（截至 `dev@6865ea3`）：** 下面的客户端调用链只描述该基线，用于保留发现过程。当前小程序已改用 `/api/v1/apps/{app}/precision-speed/speed-tests/candidates`（`src/platform/speed-test/candidate-source-v1.ts:58`），并非仍打退役地址。

客户端调用链（`dev@6865ea3`）：`precision-speed/src/pages/index/index.vue:13` 引入运行时 → `precision-speed/src/platform/wechat/speed-test-runtime.ts:18-22` 用 `VITE_PRECISION_SPEED_HUB_ORIGIN` / `VITE_PRECISION_SPEED_HUB_APP` 构造候选源 → `precision-speed/src/platform/speed-test/hub-candidates.ts:93` 里的 `` `${base}/api/v1/apps/${app}/speed-test-candidates` `` 就是该基线唯一一处指向 Hub 的客户端地址。Hub 侧该地址已被 `7bf820f` 改为 `/api/v1/apps/{app}/precision-speed/speed-tests/candidates`，`dev@6865ea3` 的客户端仍打这个已退役地址，会得到 `404`。该基线全仓扫描 `api/v1` 只命中这一处和第三方公网 IP 查询（`precision-speed/src/platform/speed-test/egress.ts:64`）；当前基线已另有 Hub 传输层与历史客户端，见第六节。

`VITE_PRECISION_SPEED_HUB_ORIGIN` / `VITE_PRECISION_SPEED_HUB_APP` 是无凭据的公开构建值，任一缺失或非法时测速不发请求。使用配置见[匿名选站](../../wiki/precision-speed.md#匿名选站)，实测条件见[V0 记录和待用户实测](verification.md)。

## 三、Hub 有接口，前端部分未接

Hub 侧接口都已导出到标准册；小程序按受信门控接入了一部分 Hub 路径，未门控或尚未迁移的页面仍走 `wx.cloud.callFunction({ name: 'precision_business' })`（`precision-speed/src/platform/wechat/cloud.ts:147`），传输装配在 `precision-speed/src/platform/wechat/cloud-runtime.ts:5-11`。门控开启时，历史、话题与社区文字/作者读写切到 Hub R7；媒体与举报维护的页面仍走 `cloudRuntime`（`src/features/moderation/runtime.ts:4`、`src/features/community-media/read-runtime.ts:7`），其中举报与维护 Hub 侧已有标准路由、缺的只是前端接线。下表标注的是每个能力当前的门控与回退边界。

| 能力 | Hub 后端 | 小程序现状 | 对得上的旧云端点 |
| --- | --- | --- | --- |
| 登录、当前用户、会话撤销 | `POST /platform/auth/sessions`、`GET /platform/auth/me`、`DELETE /platform/auth/sessions/current`（[`miniapp_sessions.rs:22`](../../../src/controllers/platform/miniapp_sessions.rs#L22)） | 已按门控接线：`src/platform/hub/index.ts:52` 的 `createHubSessionClient` 持有 Bearer，`src/features/identity/hub-identity.ts` 从 Hub 会话投影页面身份；未门控时页面仍用 `cloudRuntime.identity` 校验。 | `identity.open` / `identity.session` / `identity.close` |
| 本人资料、隐私声明与同意、本人数据副本与擦除 | `GET /platform/privacy/notice`、`GET/PATCH /platform/profile`、`GET/POST /platform/privacy/consents`、`DELETE /platform/privacy/consents/{purpose}`、`GET/DELETE /platform/privacy/data` | 小程序没有资料或隐私页面（`src/pages/` 下 14 个页面里没有 profile / privacy 入口），也没有消费这些路径的模块。 | 无（旧云没有对应端点） |
| 手机号验证与解绑 | `POST /platform/phone/verifications`、`DELETE /platform/phone` | 同上，无页面、无调用。 | 无 |
| 本人头像 | `POST /platform/avatar/uploads`、`PUT /platform/avatar/uploads/{uploadId}`、`GET/DELETE/HEAD /platform/avatar` | 同上，无页面、无调用。 | 无 |
| 文字社区读 | `GET /precision-speed/community/posts`、`GET .../posts/{postId}`、`GET .../posts/{postId}/replies` | 已按门控接线：`src/features/community-author/sources.ts:42-60` 在 `hubCommunityRuntime` 存在时用 `createHubCommunityReads`，否则回退 `cloudRuntime`；门控关闭时页面保持旧云行为。 | `community.list` / `community.post` / `community.replies` |
| 文字社区写 | `POST .../posts`、`POST .../posts/{postId}/replies`、`DELETE .../posts/{postId}`、`DELETE .../replies/{replyId}`、`POST .../posts/{postId}/submissions` | 已按门控接线：同一 `sources.ts` 用 `createHubCommunityWriter`，门控关闭时回退 `cloudRuntime`。 | `community.submitPost` / `community.createReply` / `community.deletePost` / `community.deleteReply` |
| 作者行权（我的发帖、作者详情、草稿查证） | `GET .../me/posts`、`GET .../me/posts/{postId}`、`GET .../me/drafts/{draftId}/submission` | 已按门控接线：`createHubCommunityAuthor` 在门控开启时消费 Hub，关闭时用 `communityAuthor` 旧云客户端。 | `community.mine` / `community.myPost` / `community.draftStatus` |
| 社区上下文（昵称与维护能力） | `GET .../me/context` | 前端没有对应调用，旧云也没有等价端点。该接口的 `can_moderate` 读维护角色表（[`roles.rs:12`](../../../src/miniapps/precision_speed/community/moderation/roles.rs#L12)）：表内有当前用户为 `true`，否则 `false`，前端可据此决定是否进入维护流程。 | 无 |
| 举报与维护 | `POST /precision-speed/community/reports`、`GET .../reports`、`GET .../reports/{reportId}`、`POST .../reports/{reportId}/resolution` | Hub 侧已实现这 4 个标准操作（见第一节），缺的只是前端接线：举报与维护页仍走旧云（`precision-speed/src/features/moderation/runtime.ts:4`、`precision-speed/src/pages/moderation/detail.vue:20`）。举报对所有登录成员开放，维护者判定读维护角色表，`/me/context` 的 `can_moderate` 与之一致，前端可按它隐藏或展示维护入口。 | `precision_business` 的 `moderation` 模块（举报与维护队列） |
| 话题搜索与话题聚合读 | `GET .../topics`（匿名）、`GET .../topics/{topicId}/posts` | 前端话题页与发布页话题选择器仍走旧云：`precision-speed/src/features/community-hashtags/public-runtime.ts:7`、`precision-speed/src/pages/community/topic.vue:10`。话题只能随发帖提交（`topics` 最多 5 条），没有独立的话题写接口。 | 无等价端点（旧云只在帖子内带话题标签） |
| 公网出口自查 | [`GET .../precision-speed/network-info/public-egress`](../../api/openapi.json)（见 [ingress.md](ingress.md) 与[使用说明](../../wiki/precision-speed.md#自查本次连接的公网出口)） | 默认关闭。小程序网络详情默认展示出口 IP（D-07 裁定），不需要用户先点按查询；它改用可配置的第三方源（`precision-speed/src/platform/speed-test/egress.ts:64` 的 `${origin}/api/v1/network/myip`，由 `VITE_PRECISION_NETWORK_INFO_PUBLIC_IP` 注入），不经过 Hub。 | 无（原来就查第三方） |

`PUT /platform/files/{uploadId}` 按 [`openapi.json`](../../api/openapi.json) 的说明是唯一的 F1 字节上传入口（先 `uploadGrant` 后 `file` 的 multipart，另需同应用会话 Bearer，`204` 表示字节已暂存并封存），默认关闭且要求独占私有 Local 根；社区配图预留返回的 `uploadUrl` 就指向它。旧的 `POST /private-file-uploads/{upload}` 已退役并返回 `404`，不保留别名。

## 四、Hub 当前基线没有正式接口或链路

以下能力的证据都是隔离候选、受控装配、合成登记或仅测试环境可用的夹具，`dev@61850c5` 没有对应的标准 HTTP 操作；小程序相关页面全部仍走旧云。

| 能力 | 已有证据 | 缺口与前端状态 |
| --- | --- | --- |
| 成绩私传、本人查删、逐条公开/撤回、榜单与匿名比较 | [成绩与榜单接口](../../wiki/precision-speed.md#成绩与榜单接口)、候选验收记录见 [`add-precision-speed-result-reporting/tasks.md`](../../../openspec/changes/archive/2026-12-07-add-precision-speed-result-reporting/tasks.md) | `dev@ba9ce86` 已把成绩与榜单接成标准 HTTP：`/precision-speed/me/results**` 与 `/precision-speed/leaderboard**` 已按成绩榜单标签进入客户端册（标签 `precision-speed-results`，计数见第一节与 API README）。`PUT /me/results/{resultId}` 已按新合同实现（默认上报 + 部署开关，`SaveBody` 只含 `summary`），旧四张用途登记表与 `consentRevision` 已删除；游客认领仍闭锁。前端历史页门控开启时消费 Hub 本人结果（含 `DELETE`）；排行/比较的页面接线仍待真机验收。 |
| 社区配图 | 分段验证了原子预留、私有受理、审核取图、同版发布与公开/已绑定本人读图（[b3-image-read-verification.md](b3-image-read-verification.md)） | 标准册没有社区预留/封存/取消、异步发图 `202` 或社区读图接口；[`community/media/`](../../../src/miniapps/precision_speed/community/media) 下的预留、认领与收敛代码没有挂进模块树，也不对外注册。提交 DTO 现在列出 `imageIds` 与 `scoreReport`，但只用于识别「客户端提供了这两个字段」：携带即 `422 not_implemented` 并在 `details.issues[]` 按字段回显 `unsupported`，不解析、不保存、不审核（[`post-invalid-image-id.bru`](../../../tests/bruno/miniapps/precision-speed/community/text/post-invalid-image-id.bru)、[`post-invalid-score-report.bru`](../../../tests/bruno/miniapps/precision-speed/community/text/post-invalid-score-report.bru)）。驳回依据是 Hub 存储自有图片：预留只能由 Hub 签发上传凭证与槽位，���字节只进 Hub 私有根，外部对象 ID 无法验权、送审或回收；详见 [T36 报告](../../../.tmp/t36-community-media-report.md)。前端配图完全建在旧云上（`precision-speed/src/features/community-media/compose-runtime.ts:50`、`precision-speed/src/features/community-media/read-runtime.ts:7`），要接 Hub 必须先交付 B3 并同步改前端。平台私有暂存与头像接口都不是社区配图接口。 |
| 帖子内测速附件 | 仅有合成登记下的准入与字段裁剪（[b4-attachment-admission-verification.md](b4-attachment-admission-verification.md)） | 本人归属、帖子同版提交、公开投影与真实登记未交付；Hub 无对应路径。发帖页附件仍取自旧登记与本机历史。 |
| 客服回复、反馈及附件、一次性订阅 | Hub 能通过微信回调接收规定的客服文本；后续能力有部分受控验证（[通用能力状态](../../wiki/status.md#客服回复反馈与订阅消息)） | 标准册 `controllers/` 下没有客服回复、反馈或订阅的 HTTP 控制器；客服只有服务间回调入口，订阅与反馈未接线。小程序没有对应页面。 |

**不计作小程序漏接的入口：** 节点同步、补导、回退、健康检查（[`src/app.rs:235-246`](../../../src/app.rs#L235) 的任务注册）、微信服务端回调（服务间册）、微信取图内部路由、头像异步审核清扫。它们面向作业或服务间，不是客户端路由。小程序的本机历史、单位偏好、网络详情与微信原生能力仍属客户端，不要求迁到 Hub。

## 五、与上一版报告和协调者初查的差异

上一版报告基于 Hub `dev@f045c4d`。本轮逐条复核协调者的失效点，结论如下；分歧以本节为准。

| 复核项 | 本轮结论 |
| --- | --- |
| 社区路由是否已标准注册 | **成立。** [`src/app.rs:221`](../../../src/app.rs#L221) 无条件挂载，按 `product: precision-speed` 解析绑定。补充两点初查未提：未声明产品的键返回 `not_found`；存在启用的 precision-speed 应用时缺少独立游标签名秘密会拒绝启动。 |
| 社区路径前缀 | **成立。** [`precision_speed_community.rs:37`](../../../src/controllers/miniapps/precision_speed_community.rs#L37) 把 `PREFIX` 挂在 `/api/v1/apps/{app}/precision-speed/community`，旧根 `/community` 测试断言 `404`。 |
| 社区操作数 | **19 条路径、24 个操作**：`topics` 两条读路径随 `77bd97b` 进入标准册；举报与维护的 4 个操作已从 `/test-community-cases/**` 夹具转为 `/precision-speed/community/reports**` 的标准路由。旧报告的「16 个受控操作」不能再用。 |
| 重提契约 | **已切 `mode`，但「`retryUnchanged` 已不存在」不准确。** 现行契约是带标签枚举 `RevisePost`，`mode` 取 `retryUnchanged` 或 `revise`，且 `deny_unknown_fields`（[`input.rs:85-92`](../../../src/dtos/precision_speed_community/input.rs#L85)）。旧报告写的「顶格仍接受 `retryUnchanged`」是错的：顶格布尔字段现在 `422`（[`tests/precision_speed_community_text.rs:544`](../../../tests/precision_speed_community_text.rs#L544)），而 `mode: "retryUnchanged"` 仍是合法值，不能整体删掉这个词。 |
| 资料路径 | **成立。** `/platform/privacy/data`；`/me/personal-data` 不在标准册。 |
| OpenAPI 分两册 | **成立。** 客户端册与服务间册分开导出，标准路由集合恰为两册并集（测试断言）。受控册 `openapi-controlled.json` 已删除。 |
| `config-check` | **成立且已合入。** [`src/bin/main.rs:94`](../../../src/bin/main.rs#L94) 提供 `config-check`，按 `--target` 的 `start` 或 `miniapp_private_file_reap` 校验生效配置，不建数据库连接、不取秘密、不联网；用例见 [`tests/config_check_cli.rs`](../../../tests/config_check_cli.rs)。 |
| 上一版判断的复核结果 | 其余逐条仍成立：匿名选站已接且 V0 已过；会话/资料/隐私/手机号/头像 Hub 有接口、前端未接；成绩上报、榜单、比较已由本工位接线为 `/precision-speed/me/results*` 与 `/precision-speed/leaderboard*` 的标准路由（成绩榜单标签 10 条路径、13 个操作），上报默认接收，由部署配置 `settings.products.precision_speed.results.reporting_enabled` 决定（用户无权关闭），上榜与匿名比较不设开关、直接可用；话题已交付：`POST .../posts` 与修订都收 `topics`（最多 5 条），没有独立话题写接口，话题页与聚合读的页面接线以第三节为准；社区配图与帖子内测速附件**能力未交付**（提交携带 `imageIds` 或 `scoreReport` 会收到 `422 not_implemented`，并在 `details.issues[]` 回显 `unsupported`），客服回复、反馈、订阅也未交付；`src/platform/wechat/cloud-runtime.ts` 仍是全部旧云端点入口。两条已不成立：话题读已随 `77bd97b`、公网出口自查已随 `f96e8a2` 进入标准册。 |

**文档滞后已同步：** [`docs/wiki/precision-speed.md:5`](../../wiki/precision-speed.md#L5) 的基线已更新到 `Hub dev@b17444b / 小程序 dev@afef8d0`，改为网页采集作业与产品绑定门；[`docs/wiki/status.md:41`](../../wiki/status.md#L41) 的话题已改为「随 `77bd97b` 合入标准册」，不再列为未合入候选；[`stage-handoff.md`](stage-handoff.md) 第三节是 2026-12-01 的冻结快照，保持原样，引用前须按本文对账。

**后续同步结果：** `docs/api/README.md` 已改为两册清单（客户端册 49 路径/67 操作、服务间册 1 路径/2 操作），并按展示标签拆成平台能力、精准测速公开读取、文字社区、成绩榜单和示例小程序五组（平台能力按域再拆成 `platform-auth`、`platform-profile`、`platform-phone`、`platform-avatar`、`platform-files`、`platform-capabilities`）（示例小程序 2026-12-07 由 `demo-b` 改名为 `miniprogram-demo`）；`docs/architecture.md` 与 `docs/wiki/local.md` 同步去掉了「社区只在受控装配中注册」的说法。`stage-handoff.md` 第三节作为冻结快照保持原样。

## 六、核对方式与通过项

| 核对项 | 本轮做法与结果 |
| --- | --- |
| Hub OpenAPI 与服务端一致 | `cargo api-docs --check` 通过，两册均报已同步；静态枚举 `openapi.json` 得到 49 路径 / 67 操作、`openapi-service.json` 得到 1 路径 / 2 操作，与 [`tests/requests/openapi.rs`](../../../tests/requests/openapi.rs) 的断言数字一致。 |
| 文档计数与生成物对账 | `python3 -B scripts/check-api-docs-counts.py` 解析 `docs/api/README.md` 与本报告的「N 条路径、M 个操作」类声明和路径表，逐项与两册生成物比对，不一致即非零退出；已接入 `make check` 与 CI。 |
| Hub 路由装配 | 逐个读 [`src/app.rs`](../../../src/app.rs#L219) 的 `routes()` 与各控制器 `PREFIX`/`*_PATH` 常量，与标准册逐条对齐；旧社区根、受控举报前缀、`/internal/` 取图前缀单独确认为未导出。 |
| 前端接入面 | 静态读已提交代码：`api/v1` 命中候选与第三方公网 IP，另在 Hub 传输层与历史客户端出现；`cloud-runtime` 仍被 `community`、`community-author`（未门控时的回退）、`community-media`、`moderation` 模块与页面的旧云路径引用；Hub Bearer/JSON 客户端已存在（`src/platform/hub/`），门控开启时历史、话题与社区文字/作者切到 Hub R7。 |
| 未做 | 没有运行 Bruno、工作区数据库回归、真实微信、真机或生产迁移；没有重跑 V0/B6/B3/B4 的受控回环，只引用各自冻结组合的记录。上文「已接入」「有接口」都是静态装配判断。 |

此外，小程序已具备 Hub 传输与 Bearer 会话通道，旧结论「无通道」不再成立：`precision-speed/src/platform/hub/transport.ts:8` 的 `HubHttpRequest['method']` 为 `GET|POST|PUT|DELETE`，`:67-68` 用 Bearer 调用 `/me` 与 `/sessions/current`；`src/platform/hub/index.ts:52` 的 `createHubSessionClient` 持有 Bearer；`src/features/history/hub-results-client.ts:284,330` 已发 `DELETE`。`PATCH` 仍未使用（现行成绩与社区写路径不需要），但标准册里的 `PUT`/`DELETE` 操作已有可用通道。「换地址」仍不足以完成全部迁移，还需逐页接线与验收。

## 七、下一步

- **仅验收测速：** 用获准健康节点确认候选实际 `200`，再按[真机清单](verification.md#待用户实测)在目标 AppID 下用关闭调试的 iOS／Android 分别验证 Wi-Fi 与蜂窝的同站直连。域名已配置或入口可达不能替代这些证据。
- **接线前先对齐文档：** `docs/api/README.md` 已按现行两册对账（并用 `scripts/check-api-docs-counts.py` 定期复核）；第五节列出的 `docs/wiki/precision-speed.md` 与 `stage-handoff.md` 第三节还停在旧基线，按现行代码对账后才能互相引用。本报告第三、六节的前端通道与门控接线判断已按小程序 `ff1fac4` 复核。
- **完整替换微信云开发：** 顺序与通过标准见[迁移、真机、发布与关停](dispatch-plan.md#第四批迁移真机发布与关停)。会话、成绩、话题、配图、附件与维护授权各自补齐后，才能把实际页面接到同一 Hub 目标包，并证明失败时不回退旧云、不双写、不跨后端重放未知动作。
- **生产切换另签：** 本报告和 C4 类终验都不代替 D1 库存与恢复、D2 目标环境与真机、D3 授权单写切换。条件齐备前，不关闭旧云写入，也不撤旧服务。
