# Precision Speed 后端实现与前端接入报告

**核对日期：** 2026-12-01。**基线：** Miniapp Hub `dev@f045c4d`，Precision Speed 小程序 `dev@6865ea3`。同时核对了小程序工作树中已有的发帖页等未提交改动，发帖仍走原微信云开发链路。未检查线上配置、在用版本或生产库存。

**结论：后端未全部实现，前端也未全部对接。** 当前两仓已合入、接到实际页面且通过双仓受控联调的 Hub 业务，只有**匿名选站与直连测速**。设置 Hub 候选地址不会切换登录、排行、社区、配图或举报维护。现有页面直接使用微信云开发，并不是 Hub 失败后才回退旧云。

核对以 Hub [OpenAPI](../../api/openapi.json)、[Loco 路由装配](../../../src/app.rs#L112)、小程序页面实际调用链和两仓 OpenSpec 为依据。报告区分标准启动已注册的接口、只在受控装配中可用的实现，以及未合入的候选。证据与发布判据仍以[阶段交接](stage-handoff.md)和[双仓派发计划](dispatch-plan.md)为准。

## 一、已接入 Hub

| 能力 | Hub 后端 | 小程序前端与验收 |
| --- | --- | --- |
| 匿名选站与直连测速 | [`GET /api/v1/apps/{app}/speed-test-candidates`](../../api/openapi.json#L9273) 已在标准启动注册。按应用显式启用，只返回已准入且健康的候选；关闭时不可用，Hub 不转发测速流量。 | 首页点「开始」或「重测」才请求候选，选定后直连同一节点测延迟、下载和上传。「按出口归属推荐并测速」才传归属同意。现行版本只展示本次结果，不上报、不新增本机历史。V0 **10/10**，其中 8 个场景走真实回环 Hub，共 16 次候选 GET；微信宿主和测速站为替身。目标 AppID、节点运营方许可、合法域名及 iOS／Android 真机仍须验收。 |

使用配置见[匿名选站](../../wiki/precision-speed.md#匿名选站)，实测条件见[V0 记录和待用户实测](verification.md)。客户端入口为小程序仓 `src/pages/index/index.vue:84` → `src/platform/wechat/speed-test-runtime.ts:17` → `src/platform/speed-test/hub-candidates.ts:93`。

## 二、后端有实现，前端未接 Hub

| 能力 | Hub 后端 | 小程序现状 |
| --- | --- | --- |
| 登录、当前用户、会话撤销 | `POST /sessions`、`GET /me`、`DELETE /sessions/current` 已在[标准路由](../../../src/controllers/platform/miniapp_sessions.rs#L21)注册，路径均位于 `/api/v1/apps/{app}` 下。 | 现有登录和身份查询使用旧云。B6 Hub 会话有真实回环证据，尚未接入正式页面。 |
| 本人资料、隐私、手机号、头像 | [资料、隐私声明与同意、本人数据副本与擦除、手机号验证与解绑、本人头像](../../../src/controllers/platform/profile_privacy.rs#L34)已有接口，按应用和权限开启。 | 未接这些 Hub 接口。后端有通用能力，不等于小程序已有对应页面。 |
| 社区文字帖、回复、作者管理、举报和维护 | [受控 B1](../../../src/controllers/miniapps/precision_speed_community.rs#L26)有 16 个操作：公开读 3、本人读 4、文字写 5、举报与维护 4。只有显式注入 `Community` 才挂载；[路由测试](../../../tests/requests/openapi.rs#L18)先断言标准启动没有社区路由，再注入受控实例比对 OpenAPI。当前重提仍接受 `retryUnchanged`，目标 R7 使用 `mode`，不能仅替换请求地址。 | 列表、发帖、回复、「我的发帖」、举报和维护仍走旧云。R7 文字／作者候选已通过[固定双仓回环](c2-text-owner-loopback-verification.md)，不代表正式页面接线或可信维护已交付。 |

小程序仓的 `src/platform/wechat/cloud-runtime.ts:5` 按 `VITE_PRECISION_CLOUD_ENV` 装配旧云。`src/features/ranking/ranking-services.ts:24`、`src/features/community/runtime.ts:5`、`src/features/community-author/runtime.ts:5` 和 `src/features/moderation/runtime.ts:4` 仍消费这套传输。

## 三、当前 Hub 基线未交付正式接口或完整链路

| 能力 | 已有证据 | 缺口及前端状态 |
| --- | --- | --- |
| 成绩私下上报、本人查删、逐条公开／撤回、榜单／比较 | 有[成绩双仓受控组合及回环复核](score-review-recovery.md)。首页、排行、历史详情另有隔离接线候选。 | 当前 Hub 无对应正式 HTTP 路由。候选未合入或启用，真实微信宿主的账号隔离、底层重试、真实资格及历史关联仍待验；现有排行及既有成绩的公开／撤回仍走旧云。 |
| 社区话题 | R7+B2 有[隔离标准装配](r7-b2-runtime-verification.md)；F7 有[固定双仓回环](c2-f7-loopback-verification.md)。 | 当前 Hub 无正式话题搜索和话题帖子列表路由，候选未合入；小程序话题页和发帖选择器仍走旧云。 |
| 社区配图 | 已分段验证原子预留、私有受理、审核取图、同版发布，以及[公开图和已绑定本人图](b3-image-read-verification.md)。 | 当前 Hub 无正式社区预留／封存／取消、异步发图 `202` 或读图接口；案件图授权、可信清扫及完整双端链路仍缺。小程序仍用旧云签发及旧图片服务。平台私有暂存与头像接口不是社区配图接口。 |
| 帖子内测速附件 | 仅验证[合成登记下的准入与字段裁剪](b4-attachment-admission-verification.md)。 | 本人归属、帖子同版提交、公开投影与真实登记未交付。现有发帖页仍从旧登记和本机历史选取附件。 |
| 客服回复、反馈及附件、一次性订阅 | Hub 已能通过微信回调接收规定的客服文本；后续能力有部分受控验证。 | 正式客服回复、反馈同步及附件、订阅发送和状态收件未交付，未发现小程序 Hub 接线。[通用能力状态](../../wiki/status.md#客服回复反馈与订阅消息) |

节点同步、补导、回退、健康检查、微信服务端回调及审核取图是作业或服务间入口，不计作小程序漏接。健康作业已合入、默认关闭；目录发现和域名告警的完整合流仍是候选。小程序的本机历史、单位、网络详情和微信原生能力仍归客户端，不要求迁到 Hub。

## 四、核对结果与验收边界

| 核对项 | 结果 |
| --- | --- |
| Hub OpenAPI | `cargo api-docs --check` 通过；`cargo test --locked --offline --test mod openapi` 通过 7 项，包含标准启动无社区及受控装配的路由差集断言。 |
| Hub 定向测试 | `cargo test --locked --offline --lib miniapps::precision_speed::`：28 通过、2 失败、1 忽略。两个失败均由未提供隔离 `TEST_DATABASE_URL` 触发，未验证这两项数据库行为。既有专库回归的失败另见[阶段交接](stage-handoff.md#证据与资源交接)，不记为全量通过。 |
| 小程序定向测试 | Node.js 26.13.1 离线测试 260/262 通过，测速及相邻子集 93/93。两项失败分别是话题、读图的本地替身仍按平坦请求读取，而现行旧云传输使用 `precisionBusinessRequest` 信封；不据此判断 Hub 联调或线上行为。 |
| OpenSpec | 前端严格校验 7/7；Hub 测速、成绩、社区、客服与反馈、订阅五个活动变更逐个校验通过。Hub 全量校验另遇两个本地未跟踪空变更目录，因缺规格增量失败。 |

未重新运行 Bruno、全工作区数据库回归、真实微信、真机或生产迁移；引用的历史回环和 Bruno 结果仅适用于各自冻结组合。本报告不变更两仓 OpenSpec、OpenAPI、Bruno、使用说明或前端工作树；前端产品文档 `docs/product/precision-speed.md` 已区分现行页面与候选，无需同步行为变更。

## 五、下一步

- **仅验收测速：** 用获准健康节点验证实际候选 `200`，再按[真机清单](verification.md#待用户实测)在目标 AppID 下用关闭调试的 iOS／Android、Wi-Fi 和蜂窝网络验证同站直连。域名已配置或入口可达，不能替代这些证据。
- **完整替换微信云开发：** 合流会话、成绩、R7 与话题候选，解决相关工作区回归阻断；补齐社区配图、附件和可信维护，再将实际页面接到同一 Hub 目标包。完成 C3 旧依赖清理及 C4 双仓贯通终验，证明正常路径确实产生 Hub 请求和业务结果，失败时不回退旧云、不双写、不跨后端重放未知动作。
- **生产切换另签：** C4 不代替 D1 库存与恢复、D2 目标环境与真机、D3 授权单写切换。在这些条件齐备之前，不关闭旧云写入或撤旧服务。顺序与通过标准见[迁移、真机、发布与关停](dispatch-plan.md#第四批迁移真机发布与关停)。
