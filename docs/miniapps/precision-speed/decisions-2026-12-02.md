# 决策记录 2026-12-02

用户授权自主决策，要求「以最新状态为准，清理过时的状态」。以下四项据此定案。

## D-01 上报开关：**部署侧配置开关，不是用户开关**（用户纠正，覆盖原判断）

**用户原话**：「成绩上报你理解错了，这个不由用户控制，我说的增加开关是指在配置增加开关，我们可以设置是否上报」

**决定**：
- 上报由**部署配置**控制，形如 `settings.products.precision_speed.results.reporting_enabled`
- **用户无权关闭上报**。设置页的用户开关必须移除。
- 关闭上报时 Hub 不保存新轮次，客户端显示「本轮未保存到远端」

**这推翻了 T17/T20/T22 三层已交付内容**：
- T17 建立了 `precision_speed_result_reporting_prefs` 表与 `GET/PUT /me/results/reporting`
- T20 前端做了用户开关 UI 与 `set/check/pending` 消费层
- T22 Hub 补了 `receipts/reporting` 查证分支

**需要做的**：
1. Hub：删用户开关表、路由、回执分支；`ResultsSettings` 增 `reporting_enabled: bool`
2. Hub：保存路径按配置直接拒绝写入并返回 `{outcome:"disabled"}`
3. 前端：删开关 UI（说明页「设置」区）、删 `reporting-preference.ts` 与 `preference.ts`
4. 前端：保存被拒时仍显示「本轮未保存到远端」，只由 Hub 返回驱动
5. 两仓规格/文档/OpenAPI/Bruno 同步

**保留**：`{outcome:"disabled"}` 响应形状不变，因为它现在表达「部署侧关闭」。

## D-02 C-13 前端接线状态：采信「已门控接线、默认闭锁、未真机」

**决定**：对外口径用 A 案。

**依据（实测）**：
- 前端 `src/platform/hub/index.ts`、`features/ranking/`、`features/history/`、`features/community/` 均有接线
- 门控 `VITE_PRECISION_SPEED_HUB_TRUSTED` 默认空（`.env.example:7` 为空值）
- `.env.local:3` 为 `1`，仅本机开发环境

**理由**：这是事实描述，可复核。用「未接线」会与代码持续矛盾，且会误导下游判断。

**动作**：不再单独派人改文档；在下一个触及 `integration-status.md` 的变更里一并更正。

## D-03 社区写入能力：扩展 R7，不另起 R8

**决定**：在现有 R7 合同上扩展。

**依据（实测，这是关键）**：Hub 内部写入能力**已经存在并已接好 workflow**：
- 话题：`community/topics/storage.rs:141 prepare_selections`、`:354 link_published_in`
- 已接：`community/workflow/topics.rs:494`、`:607`
- 图片：`community/media/reservation.rs:355 reserve_images`、`:502 complete_image`
- 已接：`community/media/convergence.rs:153`

缺的只是**控制器路由**（`precision_speed_community.rs:40-59` 只有读话题）。

**理由**：能力、事务、审核流都在 R7 内，另起 R8 等于把已有实现重新包装一遍，纯增量成本。
**图片审核复用** `miniapp_media_reviews` —— 现有流程已含微信回调与前端展示，无理由新建。

**动作**：派发 Hub 侧接线任务，按 R7 扩展。

## D-04 adapterId 准入：保持「无生产可用值」

**决定**：不改文档表述。

**依据**：适配器代码已实现（`fd899f3`），但「已实现」≠「运营方已准入」。
项目里没有任何准入证据：没有运营许可文件、没有端点白名单、没有 `adapterId` 的授权记录。

**理由**：改成「已可用」是对外承诺运营方准入，我没有这个授权也没有证据。
保持现状是诚实的——代码就绪，准入未确认。

**动作**：无。等真实准入证据出现再改。

## D-06 榜单不暴露测速节点（用户裁定）

**决定**：榜单不展示节点信息，小程序内**没有任何地方**要暴露测速节点。

**依据**：用户明确「榜单不暴露节点，小程序没有任何地方要暴露测速节点」。

**影响**：
- T29 的 R6（榜单行两行 vs 三行含「地区 · 节点 · 用户分享」）采信**两行版**，第三行不引入
- 与既有匿名榜单契约一致：`anonymous-board-wire.ts` 的 `PRIVATE_KEY` 已禁止 `mine|owner|isown` 等归属字段
- `RankingComparison.vue:87` 的「将向成绩服务发送节点、测速口径、完成时间…」是**发送**说明，不是展示节点，保留

**动作**：
- T30 不改榜单行结构
- T29 的 R6 从「需设计确认」改为「已裁定：不暴露」

## D-07 公网出口 IP 默认展示（用户裁定）

**决定**：公网出口 IP 默认展示，不需要用户主动点击查询。

**依据**：用户明确「出口 ip 默认展示」。

**影响**：
- T29 的 H2 从「需设计确认」改为「已裁定：直接展示 + 复制」
- 采信 V1 形态，不采用需主动查询的 V2

**动作**：
- T30 保持现有直接展示与复制行为
- 若 H3（「刷新」与「查询」两个动作并存）需要收敛，保留「刷新」即可

## D-08 排行加载失败采用局部呈现（用户裁定）

**决定**：采信 T29 的 R4 版本 B——「我的对比」与页面其余部分保留，只有列表区变成带「重试列表」按钮的紧凑横条。

**依据**：用户「选择 b」。版本 A 会在榜单请求失败时连带隐藏本机数据显示，而本机数据与榜单是两个独立请求，把可用的数据藏起来会误导用户。

**影响**：
- T25 已按版本 B 实现（`ranking/index.vue`），**保持现状**
- T30 不改此项

**Figma 侧**：版本 A（`12:6264`）作为历史稿保留，但实现以 B 为准。

## D-09 `_wx_redirect` 由前端 DevTools 分支吸收（2026-12-02）

**背景**：T23 真实联调确认，微信开发者工具在 `redirect: 'manual'` 下仍会追加
`_wx_redirect=manual`，导致排行、历史、社区、候选等严格校验接口全部 422。
前端 `stripToolParam()` 在发送前剥离，但宿主在之后又追加，剥离无效。
证据：`.tmp/t23-proxy-evidence.log` L35/L36 对照，同 URL 仅差该参数，422 vs 200。

**既有设计约束（不可违背）**：
- `docs/wiki/precision-speed.md:115`「Hub 一律拒绝接口未声明的查询键，不给任何前缀开特例」
- `src/platform/query.rs:1-6` 注释：拒绝包括看似调试选项的前缀，422 回显键名帮助定位
- 14 处测试显式断言 `_wx_redirect` 应 422

**决定**：在**前端**加 DevTools 分支，不为 Hub 开特例。

**做法**：
- 用 `wx.getDeviceInfo().platform === 'devtools'` 判断宿主
- 仅 DevTools 下省略 `redirect: 'manual'`
- 真机保持 `redirect: 'manual'`，3xx 拦截行为不变

**理由**：
1. 不违背「Hub 不给前缀开特例」的既有安全设计
2. 不改 14 处既有测试断言
3. `redirect: 'manual'` 的价值是拦截 3xx 防跳转；DevTools 里去掉它不影响真机安全性
4. 代价明确：模拟器不再拦截 3xx。这是调试环境的可接受降级，与生产路径无关

**已否决的方案**：
- ❌ Hub 忽略 `_wx_redirect` —— 与文档明文冲突，且削弱未知键防护
- ❌ 全环境去掉 `redirect: 'manual'` —— 真机失去 3xx 拦截，属安全回退

**待办**：
- 前端 `hub-exchange.ts`、`candidates.ts` 加分支
- 更新 `docs/wiki/precision-speed.md` 的排查说明：DevTools 下不再出现该参数
- 更新 `integration-status.md:90` 的「已修复」表述（当前实测未修复）
- 补测试：DevTools 分支不加 `redirect`，真机分支保留
