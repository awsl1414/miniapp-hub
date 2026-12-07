# precision-speed-result-reporting Specification

## Purpose

匿名游客凭证签发的资源耗尽防护。签发端点不需要任何凭据、每次请求写一行库，不设上限时放大成本几乎为零；因此按应用限流，并保证限流只作用于签发本身——已持有凭证的保存、读取与回执路径不受影响。

## Requirements

### Requirement: 匿名签发按应用限流

`POST /api/v1/apps/{app}/precision-speed/results/guest-credentials` MUST 按应用限流：同一应用在每个 60 秒配额窗内最多签发 60 次。配额 MUST 在写库前取用，且 MUST 位于请求校验与应用解析之后——被 `422` 或 `404` 拒绝的请求不占用名额，也不会因为配额已满而改变状态码。限流 MUST 只作用于签发：已持有游客凭证的保存、读取与回执路径 MUST 保持原语义。命中配额时 MUST 返回 `429`，响应体为公共错误信封且 `code` 为 `too_many_requests`，并带 `Retry-After` 头，其值为正整数秒，与 [`docs/api/openapi.json`](../../../docs/api/openapi.json) 已声明的 `429` 一致。本限流是资源耗尽防护，不承载业务上的频率判断。

#### Scenario: 同一应用超过配额

- **WHEN** 同一应用在 60 秒内第 61 次请求签发
- **THEN** 返回 `429`，`code` 为 `too_many_requests`、`details` 为 `null`，`Retry-After` 为 1–60 的正整数秒；本次不写库、不返回 `guestToken`，前 60 次仍全部 `201`

#### Scenario: 已持有凭证的读写不受影响

- **WHEN** 某应用的签发配额已用尽，客户端用此前签发的游客凭证保存一轮成绩、读取本人列表或查询回执
- **THEN** 这些路径按原语义返回 `200`，不因签发限流得到 `429`

#### Scenario: 配额按应用隔离

- **WHEN** 一个已绑定 Precision Speed 的应用配额用尽，另一个已绑定本产品的应用请求签发
- **THEN** 后者仍返回 `201`，两个应用各自计数，互不占用

#### Scenario: 校验先于配额

- **WHEN** 请求携带 `Idempotency-Key` 动作头，或路径指向未绑定本产品的应用
- **THEN** 仍按 `422 invalid_input` / `404 not_found` 拒绝，且不占用该应用的签发名额

#### Scenario: 客户端按秒退避

- **WHEN** 小程序收到 `429` 且 `Retry-After` 是正整数秒
- **THEN** 按该秒数退避后重试签发，不在本轮重复请求；`Retry-After` 不是 HTTP 日期形式，客户端不接受日期形式

### Requirement: 榜单按下行速率排名

匿名榜单 MUST 按 `downloadBps DESC, completedAtMs DESC, publishedAtMs DESC, publicationId DESC` 依次排序，速率越大越靠前。`downloadBps` 是唯一的主排序键。`uploadBps` MUST 只作为展示字段返回，MUST NOT 参与排序，也 MUST NOT 按权重与下行组合或归一化。排序 MUST 由 Hub 在服务端完成，客户端只做一致性校验，不重排服务端返回的页。本人列表 `GET /me/results` 的排序语义不受影响。

#### Scenario: 下行高的排在前面

- **WHEN** 两条公开样本的完成时间顺序与下行速率顺序相反
- **THEN** 下行速率高的那条在榜单中先出现

#### Scenario: 上行高不改变名次

- **WHEN** 一条样本上行速率高于另一条，但下行速率更低
- **THEN** 它排在后面，名次只由下行速率决定

#### Scenario: 下行相同才比较时间

- **WHEN** 两条公开样本的下行速率相同
- **THEN** 完成时间更晚的排在前面；完成时间也相同时比较发布时间，最后以下载速率之外的稳定 ID 兜底

### Requirement: 榜单游标承载完整排序键且不兼容旧形状

榜单游标 MUST 承载上一页最后一行的完整排序键：下行速率、完成时间、发布时间与公开 ID。游标解码 MUST 拒绝缺少任一位的旧形状令牌，并映射为 `422 invalid_input` + `details.kind="cursor_invalid"`，让客户端重拉第一页。实现 MUST NOT 为缺失的键位补默认值或提供旧游标迁移路径。

#### Scenario: 旧口径游标被拒绝

- **WHEN** 客户端用改造前签发的游标（只有完成时间、发布时间与公开 ID）请求榜单
- **THEN** 返回 `422 invalid_input`，`details.kind` 为 `cursor_invalid`，不返回任何条目

#### Scenario: 新游标按键集续翻

- **WHEN** 客户端用上一页返回的游标继续翻页
- **THEN** 下一页从该游标键严格之后继续，不重复也不漏行，包括跨下行速率边界时

### Requirement: 榜单与本人成绩列表的游标

匿名榜单与本人成绩列表 SHALL 以 `nextCursor` 返回不透明游标，游标 SHALL NOT 签名；它只记录所属列表与上一页末位置。两个列表的游标 SHALL 不可互换：把榜单游标交给本人列表或反之 SHALL 返回 `422 invalid_input`，无法解码的游标同样返回 `422 invalid_input`。本人成绩列表的游标 SHALL NOT 绑定主体——换账号重放同一游标只按当前会话主体的私存记录续翻，不出现其他主体的行。部署秘密 `settings.products.precision_speed.results_deployment_env` 引用的值 SHALL 只含部署 UUID，不含游标键。

#### Scenario: 榜单翻页

- **WHEN** 匿名榜单返回 `nextCursor`，客户端原样带回请求下一页
- **THEN** 返回 `200`，`items` 从上一页末位置之后开始，不含重复项，`asOfMs` 与首页一致

#### Scenario: 跨列表重放

- **WHEN** 把本人成绩列表的游标交给匿名榜单，或把榜单游标交给本人成绩列表
- **THEN** 返回 `422 invalid_input`，不查询数据

#### Scenario: 换账号重放本人列表游标

- **WHEN** 另一个已登录主体拿着前一个主体的本人列表游标请求 `/me/results`
- **THEN** 返回 `200`，`items` 只含当前主体自己的记录，不出现前一个主体的任何成绩

#### Scenario: 部署秘密不含游标键

- **WHEN** 部署秘密的值为「部署 UUID:游标键 Base64」
- **THEN** 启动以「成绩部署秘密不可用或不是部署 UUID」失败，不回退为派生游标键

### Requirement: 上榜与匿名比较不设部署开关

公开上榜与匿名比较 MUST 是产品直接功能，不得由部署配置开关决定是否可用。`GET /me/results/{resultId}/publication-preview`、`PUT /me/results/{resultId}/publication` 与 `POST /leaderboard/comparisons` MUST 在任何部署上都可用，只受本人权属、成绩版、私存有效期、168 小时公开窗口与请求自身合法性约束；这些路由 MUST NOT 返回 `403 leaderboard_disabled` 或 `403 comparison_disabled`。`settings.products.precision_speed.results` 只接受 `reporting_enabled` 与数值政策，写入已删除的键 MUST 被配置预检拒绝。撤回 MUST 始终可用：本人撤回自己已公开成绩不受任何部署开关或配置影响。`reporting_enabled` 只决定是否接收上报，MUST NOT 影响发布、榜单读取、比较或撤回。

#### Scenario: 配置无法挡住发布与比较

- **WHEN** 部署配置的 `results` 块只含 `reporting_enabled` 与数值政策，未提及任何公开开关
- **THEN** 公开预览返回当前版状态与 `publicationRevision`，确认发布返回 `200` 回执，匿名比较返回样本数与百分位（不足 20 条时两个百分位为 `null`），三者都不出现 `403`

#### Scenario: 写入已删除的公开开关

- **WHEN** 部署配置在 `settings.products.precision_speed.results` 写入 `leaderboard_enabled` 或 `comparison_enabled`
- **THEN** 配置预检与启动以「平台设置格式无效」失败，不静默忽略该键，也不退化成隐藏榜单

#### Scenario: 关闭上报不挡住公开与比较

- **WHEN** 部署把 `reporting_enabled` 设为 false 后请求公开预览、确认发布、读榜单或匿名比较
- **THEN** 新上报仍返回 `{outcome:"disabled"}` 且不落库；预览、发布、榜单读取、比较与撤回按各自记录与期限继续可用

#### Scenario: 撤回结果不依赖配置

- **WHEN** 本人撤回一条已公开成绩，且该部署的配置项没有变化
- **THEN** 返回 `200` 回执、状态为 `withdrawn`，该条在下一次榜单读取中不再出现

### Requirement: 默认私有上报与部署侧上报开关

客户端 MUST 在首次上报前告知用途、接收方、必要字段、期限、关闭方式和删除方式。私有上报属于履行服务所必需，用户无需逐次同意：游客或登录完成合格轮次后，完整同站双向结果自动上报仅必要摘要，不逐轮确认。是否接收上报 MUST 由部署配置 `settings.products.precision_speed.results.reporting_enabled` 控制，默认开启；**用户无权关闭上报**，Hub 不提供读写用户开关的接口，也不持久化用户级上报偏好。关闭后 Hub MUST NOT 保存新轮次，仍可测速并保留本机结果。关闭不删除既有私存、不自动撤榜；重新开启不补传关闭期间的轮次。本机读数历史不依赖后端。

#### Scenario: 部署关闭时保存被拒

- **WHEN** 部署把 `reporting_enabled` 设为 false 后客户端提交一轮合格成绩
- **THEN** 保存请求返回 200 且响应对应 `{outcome:"disabled"}`，不新增任何私存行，也不占用原动作键，重试得到同一结论；不启动登录、不生成公开样本。恢复开关后不补传关闭期间的轮次。

#### Scenario: 部署开启时默认上报

- **WHEN** 部署保持 `reporting_enabled` 默认 true，游客或登录完成一轮合格成绩
- **THEN** 写提交仅保留私存，本人仍可读删；不要求逐轮同意，带已删除的 `consentRevision` 的请求按 422 invalid_input 拒绝。

#### Scenario: 用户开关接口不存在

- **WHEN** 客户端请求 `GET` 或 `PUT /me/results/reporting`，或以 `reporting` 为动作查询原动作回执
- **THEN** 前两者返回 404 not_found，回执查询按未知动作返回 422 invalid_input；Hub 不回退成用户开关，也不接受客户端指定上报与否。

#### Scenario: 关闭上报后本人数据仍可行权

- **WHEN** 部署关闭上报后用户读取、删除本人既有成绩，或公开、撤回此前公开的成绩
- **THEN** 读取、删除、公开与撤回按记录自身保留期与公开状态继续可用；部署开关不阻止本人行权，也不自动公开或隐藏已公开内容。

### Requirement: 当前主体本人私有结果及认领

Hub MUST 以原应用/原主体/轮次与规范摘要幂等保存，仅当前本人能读删未到期记录。游客高熵有期凭证 MUST 与账号凭证分隔；只有同应用原游客加当前有效账号会话、短票和明确逐条确认才原子认领，首个绑定不可改绑。不得以轮次、IP、设备或昵称复原归属。

#### Scenario: 双账号同时认领

- **WHEN** 原游客证据为同一未认领成绩生成两个当前账号的确认，两个独立事务竞争
- **THEN** 只有一个确认落地；同账号原动作幂等，另一账号和旧游客无本人读删权；未确认其他轮次绝不被批转，不复制游客的公开意图。

#### Scenario: 回执未知与时限

- **WHEN** 原保存确认丢失、同键异摘要、记录期限等号或换作用域
- **THEN** 分别只能按原条件查原动作/有界重放、返回冲突、断读且退出公开、拒绝跨读取和变更；普通 404 不是成功或确定未提交。带已删除 `consentRevision` 的旧保存请求按 422 invalid_input 拒绝，不落库。

### Requirement: 公开上榜与匿名比较

已登录本人 MUST 用当前成绩版预览并确认一条合格成绩；发布后只有最少设备报告读数及用户分享标记。版本不符不得写。撤回、私有删除、资格到期立即退出公开投影及样本，固定公开期限从完成时间算 168 小时，不因重发续期。匿名列表与比较 MUST 分开读取；比较从同站同方法仍公开样本排本轮，20 条起按两方向严格较低数除以总数向下取整。上榜与匿名比较不设部署开关，其配置合同见 `remove-publication-switches` 变更。

#### Scenario: 公开准入只看记录自身状态

- **WHEN** 本人请求公开预览或发布，或匿名请求比较
- **THEN** 准入只由本人权属、成绩版、私存期限与 168 小时公开窗口决定，部署配置不参与；不可发布时 `publicItem` 为 null，不落库、不生成公开样本。榜单读取与比较彼此独立，本人读取、删除与撤回始终按本人权限可用，撤回已公开成绩 MUST 返回成功。

#### Scenario: 确认、撤回和到期独立

- **WHEN** 只默认上报／只登录、明确确认公开、又撤回或在完成时间满 168h 读取
- **THEN** 前两情况未公开／依当前版公开；撤回或达等号后不再公开或比较；私有记录可在自身期限内继续读，榜单从不带私有归属或确认版。关闭上报不自动撤榜或删除既有私存。

#### Scenario: 比较 19/20 样本及平分

- **WHEN** 排除本轮及过期、撤回、异应用、异站、异方法后分别剩 19、20 条
- **THEN** 前者只返回不足状态所需样本数与 null 百分位，后者严格小于计分、平分留在分母；无私存写、无发布。

### Requirement: 成绩提供附件的有限事实

成绩域 MUST 仅向同应用社区授权事务提供当前已登录本人、未删未过期的私存 `{resultId,revision}`、权威规范摘要及方法口径。社区提交的 `attachment.expectedRevision` 是私存不透明令牌，不是帖子数值版本或榜单并发令牌。成绩域不接自报附件结果，不拥有附件登记或存储；社区独立核准后构造不可变 `{source:"userShare",downloadBps,uploadBps,latencyMs}`，与榜单同用 `userShare`，不进入比较池。

#### Scenario: 本人版本变化或榜单撤回

- **WHEN** 校验附件时记录错用应用、无本人或版本已变，或帖附件已经独立公开后成绩撤榜
- **THEN** 前者不返回私有事实；后者不借撤榜改变已独立提交的帖子快照。
