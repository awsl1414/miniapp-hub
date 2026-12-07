# Precision Speed Testing Specification

## Purpose

为已启用的 Precision Speed 应用提供匿名国内测速候选。Hub 只发布已准入且健康的节点元数据，不转发手机测速流量。

本规格记录现行候选契约：响应字段是 `version`、`snapshotVersion`、`asOfMs` 和 `expiresAtMs`，每个候选含 `id`、`label`、`operator`、`province`、`city`、`adapterId`、`expiresAtMs`、`socketUrl`、`downloadUrl`、`uploadUrl`、`control` 和 `budget`，查询键只有 `hasSystemProxy` 和 `useIpHint`。查询键按客户端与设计文件的 camelCase 拼写，旧 snake_case 键 `has_system_proxy`、`use_ip_hint` 不保留别名，携带即按未知键 `422`。旧的 `snapshot_version`、`ping_url` 与 `network_type` 已退役：前两者不再是响应字段，`network_type` 携带即 `422`。字段、状态码与示例以 [`docs/api/README.md`](../../docs/api/README.md) 和 [`docs/api/openapi.json`](../../docs/api/openapi.json) 为准。

## Requirements

### Requirement: 候选来自已准入的国内免费节点

唯一国内来源 MUST 为 speedtest.cn 网页当前目录的节点，且通过目标 AppID 的微信栏对账、TLS/公网合规和当前双向健康。健康可用的节点直接发布，不需要运营许可、授权书或外部签核。未通过健康或域名对账的样本仅用于隔离夹具，不下发真实节点。

#### Scenario: CSV 含有未准入的节点

- **WHEN** 仅有旧 CSV、HTTP/WS 明文或未知协议
- **THEN** 无一可据此下发；CSV 完全退役，不是候选输入。此场景保留主规格映射，防止再次使用旧来源。

#### Scenario: 节点更换地址或被移除

- **WHEN** 端点换版后收到旧健康，或节点从可信完整批次移除
- **THEN** 旧结果不得发布；更换后重验，不承袭旧版本健康。

### Requirement: 同步和健康检查可独立失败

候选 MUST 读同应用原子快照，不等第三方。同一目录、域名、健康与发布期限取最早；等号无效，已知撤销或失效即时剔除。后台 MUST 在出站前按运营计量组持久占用最严预算，合成有效完成才可验证门槛，未满足硬门不得进行真实探测。

#### Scenario: 多应用共用探测入口且作业重启

- **WHEN** 两个应用共享运营计量组，一次持久占用后重启或另一副本争用
- **THEN** 跨应用、重启和副本共享实耗，不能取得超预算资格；健康只写回仍匹配的应用/端点代。

#### Scenario: 入口计费范围未确认或出站前变更

- **WHEN** 计量组或额度无证据，或占位后出站前资格发生变化
- **THEN** 无出站；如果已经起传，迟到结果不恢复已撤销或变更的节点。

#### Scenario: 同步异常且旧站点仍健康

- **WHEN** 来源不完整或失败且上一批其他证据仍有效
- **THEN** 不覆盖不续期，允许现有未撤销有效证据到最早截止。

#### Scenario: 同步成功但节点健康过期

- **WHEN** 目录仍有效，健康过期或探针已失败
- **THEN** 排除节点，剩余为空即 503；不因同来源新批续延健康。

#### Scenario: 目录空批、来源异常或超额

- **WHEN** 可信完整空批、来源超时或额度无法确认/重启后已占完
- **THEN** 完整空批退出上批成员；异常不覆盖不续期；额度不明或已满不探测也不发布失去预算资格的候选。剩余节点仍须当前全部证据。

#### Scenario: 目录内容变化但节点端点未变

- **WHEN** 上游目录推进了内容不同的新代（成员增减、其他节点换地址或栏目变化），而某节点的域名、端口、路径、控制入口与适配器都没有变化
- **THEN** 该节点已写下的未过期健康与计量证据 MUST 继续成立，仍可进入候选；不得因为整代修订号变化而把它判为无证据

#### Scenario: 目录内容变化且节点端点改变

- **WHEN** 新代目录更换了某节点的域名、端口、测速地址或适配器
- **THEN** 该节点的旧健康与计量证据 MUST 失效，在下一轮健康测量重新写入之前 MUST NOT 进入候选

#### Scenario: 目录换版后已下架成员

- **WHEN** 新代目录不再包含某成员
- **THEN** 该成员 MUST 不出现在候选中，其健康与计量证据行 MUST 在桥接推进时被清理

#### Scenario: 换版窗口内请求候选

- **WHEN** 目录或双栏刚推进到内容不同的新代，健康作业尚未开始下一轮测量
- **THEN** 端点未变的节点 MUST 仍可下发，候选接口 MUST NOT 因此返回 `503`；不得回退到旧代目录或补充默认地址

### Requirement: 选站使用境内本地 IP 归属查询

归属 MUST 默认不用；仅用户在隐私设置当前允许、可信出口、非已知代理且可离线粗分时才参与排序，支持 IPv4/IPv6，不在线查询与不调用定位。

#### Scenario: 使用真实连接来源

- **WHEN** 入口可能收到客户端自报地址或请求头
- **THEN** 只使用可信直连或明确配置的可信反代覆写值，不用客户端自报；拒绝多值、非公网或歧义地址。

#### Scenario: 用户跳过或归属数据缺失

- **WHEN** 用户撤回或未允许、已知代理、反代不可信或 IP 资料无效
- **THEN** 通用排序，不额外查询出口或弹单轮归属入口。

### Requirement: 候选 API 和排序稳定

GET /api/v1/apps/{app}/precision-speed/candidates MUST 纯匿名；旧路由不挂载。200 必须为 version=1、snapshotVersion、asOfMs、expiresAtMs 及 1–6 项去重候选（顺序取目录成员原始顺序，上限与目录成员数无关）；每项给 id、label、operator/province/city、adapterId、expiresAtMs、socketUrl、control、budget。设计的 HTTP Contract 规范形状、状态、端口、预算和截止；兼容新增响应字段，不接受未知查询参数。配额 429 带 Retry-After；无合格节点 503，无可信重试时间不带此头；未知/停用/无产品绑定 404；响应一律不缓存、含请求 ID。

#### Scenario: 候选顺序与下发上限

- **WHEN** 应用已启用且收到合法请求
- **THEN** 候选按目录成员原始顺序排列、按实际 WSS 目的地去重，列出当前目录中通过域名与健康校验的节点；多于 6 个时按成员顺序截断，不重排、不按地域或运营商挑选
- **AND** 上限只描述下发条数，由客户端选站阶段的探测预算决定，与目录成员数无关，也不是择优名额；Hub 不排序、不按名次挑选

#### Scenario: 三端点同主机同端口

- **WHEN** downloadUrl 或 uploadUrl 与 socketUrl 不同主机或不同端口（省略端口按 :443 计），或其 HTTPS 主机/端口未在目标 AppID 的 requestdomain 精确登记
- **THEN** 整节点排除；wsrequestdomain 与 requestdomain 不互相替代。socket、download、upload 三类端点 MUST 同属一个完整多标签 DNS 主机且端口一致，downloadUrl/uploadUrl 为 HTTPS，socketUrl 为 WSS；control 入口（`https-request`）只要求同主机，其端口由 requestdomain 精确登记

#### Scenario: 已知同城同运营商

- **WHEN** 真实可信归属与合格节点匹配且用户允许
- **THEN** Hub 仍按目录成员顺序返回，不把同城同运营商排到前面；同省与跨运营商备选的取舍由客户端完成。

#### Scenario: 仅有一个健康节点或同分

- **WHEN** 仅一个站合格，或多站在客户端的排序信号上打平
- **THEN** 单站合法且不补默认站；返回顺序就是目录成员顺序，同分如何打破由客户端决定。

#### Scenario: 合格节点多于上限

- **WHEN** 当前目录有 7 个及以上通过域名与健康校验的节点
- **THEN** 按目录成员顺序返回前 6 条，其余不返回；不重排、不按地域或运营商挑选。

#### Scenario: 默认关闭与严格查询

- **WHEN** 应用未知、停用或无产品绑定，或启用应用收到旧查询键、重复键或坏编码
- **THEN** 分别为 404、422 或坏编码 400；无额外功能开关。旧 snake_case 键按未知键处理：`details.issues[].key` 回显客户端原始键名，`reason` 为 `unknown`。

#### Scenario: 无候选和异常请求

- **WHEN** 资格到最早截止等号，或请求已超限
- **THEN** 返回不承诺恢复的 503 或带 Retry-After 的 429，无合格快照不发送任何站点。

#### Scenario: 当前目录与公开候选投影分离

- **WHEN** 目录切版，含重复 WSS 目的地、他应用节点、未批准/过期端点
- **THEN** 仅投影同应用单代的已去重合格项，不泄露整目录、证据、健康统计或用户归属。

### Requirement: 选站暴露最少的网络和身份信息

选站 MUST NOT 收集经纬度、SIM、SSID/BSSID、手机号、局域网 IP 或身份；不接收自报出口。原始出口不得进入业务库、响应或日志追踪；节点不得收到 Hub 凭据或归属信息。

#### Scenario: 观察候选入口

- **WHEN** 合成请求有不可信转发头、自填身份或请求 ID
- **THEN** 不作为身份与归属依据，日志仅可信请求 ID 与脱敏诊断；不回显。

### Requirement: 503 分因按同一归属判据计数

候选不可用时输出的 `precision_speed_candidates_unavailable` MUST 按与准入相同的测量目标判据统计健康与计量行数，MUST NOT 按整代修订号统计。计数口径不一致时，台账齐全而候选可下发的状态 MUST NOT 被报成 `missing=health`，也 MUST NOT 因此触发整链补跑。

#### Scenario: 换版后端点未变的节点仍计为有效

- **WHEN** 目录换了内容但若干节点的端点未变，候选因此仍可下发
- **THEN** 诊断里的 `health` 与 `metering` MUST 计入这些节点，而不是报 0

### Requirement: 候选携带��级与下行地址一一对应

两种下行方式 MUST 都最多下发 `MAX_PUBLISHED_CANDIDATES`（6）条候选，少于上限时全出。`download_source: node` 时每条候选 MUST 带 `downloadUrl`（该候选节点自己的 `/download`），响应级 `download` MUST 只有 `source: "node"`、MUST NOT 带 `url`；`download_source: direct` 时每条候选 MUST NOT 带 `downloadUrl`，响应级 `download` MUST 带 `source: "direct"` 与配置的 `url`。两种方式 MUST 各只有一条地址路径，MUST NOT 存在按候选回退、按批次回退或同一响应混用两种方式的分支。

节点模式下每条候选的 `downloadUrl` MUST 按该应用的 `requestdomain` 证据核对：未登记的候选 MUST 被剔除，MUST NOT 因此让整条响应失败，MUST NOT 下发客户端取不到的地址；全部候选被剔除时响应 MUST 为 `503`。

#### Scenario: 节点模式下发多条候选

- **WHEN** 部署配置 `download_source: node`，当前目录有多于 1 个合格节点
- **THEN** 响应 MUST 含多条候选（最多 6），每条 MUST 带自己的 `downloadUrl`，取值等于该节点自身的 `/download`；响应级 `download` MUST 为 `{"source": "node"}` 且不含 `url`
- **AND** 客户端对任一候选测到的下行与上行 MUST 属于同一个节点，成绩按 `(nodeId, methodId)` 归档时不会把一个节点的下行记到另一个节点名下

#### Scenario: 直链模式候选不带下载地址

- **WHEN** 部署配置 `download_source: direct` 并提供合法 `download_url`，候选可用
- **THEN** 响应级 `download` MUST 为 `{ "url": <配置地址>, "source": "direct" }`，每条候选 MUST NOT 含 `downloadUrl`

#### Scenario: 候选下载地址未登记

- **WHEN** 节点模式下某个节点的 `/download` 主机与端口不在该应用的 `requestdomain` 里
- **THEN** 该候选 MUST 从响应中剔除，其它候选照常下发；若所有候选都被剔除，响应 MUST 为 `503`

### Requirement: 候选顺序按地域、运营商、距离、新鲜度与健康档位确定

候选顺序 MUST 由读侧在截断前按分数确定，分数由运营商匹配、同市、同省、到用户省份省会的距离、证据新鲜度与健康档位组成。运营商匹配 MUST 作为最高的比较键（先比同运营商与否，再比总分），因为其余项合计可达 1250、超过运营商项的 1000，仅靠总分加法会让同城跨网节点压过同网异地节点。

排序 MUST 稳定：同分 MUST 按候选 ID 字典序，同一地域提示下重复投影 MUST 得到同一顺序。服务端顺序只是「先给客户端哪些节点探测」的提示，最终选站仍由客户端按实测延迟定稿。

距离 MUST 用节点自报坐标与用户省份的省会坐标按 haversine 计算，MUST NOT 使用网页接口同一行的 `distance`（它相对服务端看到的请求来源计算，对具体用户没有意义）。坐标 MUST 成对使用：任一缺失、越界或非数值时 MUST 整对丢弃，缺坐标 MUST NOT 影响准入。

#### Scenario: 同网优先于同城

- **WHEN** 请求查到运营商 `电信`，候选里同时有「电信、外省」与「联通、同城」节点
- **THEN** 「电信」节点 MUST 排在「联通」节点之前，即使后者靠同城、同省与距离拿到的总分更高

#### Scenario: 重复投影顺序可复现

- **WHEN** 同一份快照与同一个地域提示被重复投影
- **THEN** 候选顺序 MUST 每次都相同

### Requirement: 健康结论分三档

健康证据 MUST 区分三档：

- `healthy`：延迟、下行、上行三段全部通过，写入本轮双向完成证据与计量记录。
- `degraded`：TLS 能通但业务段（WS 升级或回显、下行、上传）没通过。MUST 保留可下发的健康证据与计量记录，MUST 记录连续失败轮数，并在候选排序中降权。
- `dead`：DNS／TCP／TLS 不通、写前自检不通过，或连续 `MAX_FAILED_ROUNDS`（3）轮仍只到降档。MUST 删除该节点同一 `endpoint_revision` 的健康与计量证据，MUST NOT 继续下发该节点；同时 MUST 写入一条 `tier: dead` 的标记记录以保留连续失败轮数。

标记记录 MUST NOT 被当成可发布证据：读侧组装与候选投影都 MUST 拒绝它。任一节点失败 MUST 只影响该节点自己的证据，MUST NOT 影响同一轮内其它节点。一次真正通过的测量 MUST 让该节点回到 `healthy` 并把连续失败轮数归零。

#### Scenario: 降档节点仍在候选中

- **WHEN** 某节点 TLS 握手成功但 `/download` 或 `/upload` 未通过，且连续失败轮数未到 3
- **THEN** 该节点 MUST 仍出现在候选里，MUST 带自己的 `downloadUrl`，且 MUST 排在 `healthy` 候选之后

#### Scenario: 退场节点不在候选中

- **WHEN** 某节点 DNS／TCP／TLS 不通，或连续 3 轮只到降档
- **THEN** 该节点 MUST NOT 出现在候选里，其健康与计量证据 MUST 被删除，只留一条 `dead` 标记
- **AND** 下一轮再失败时它 MUST 仍在候选之外（连续轮数不清零），只有一次真正成功的测量才能让它回到候选

### Requirement: 健康作业的覆盖上限与并发

健康作业每轮最多测量 `max_nodes` 个节点，`max_nodes` MUST 取配置上界（16），使当前规模的 HTTPS 池一轮内全部被测。

`health.ttl_ms` MUST 满足「≥ 2 × 覆盖周期」，覆盖周期 = ⌈可测节点数 / `max_nodes`⌉ × 排程周期（30 分钟）。当前规模下覆盖周期等于 30 分钟，`ttl_ms` MUST 为 60 分钟，MUST NOT 等于排程周期。

同一轮内的节点 MUST 有界并行测量（4 路），MUST NOT 串行：单节点最长可耗三个超时，`max_nodes` 提到 16 后串行一轮会超过 30 分钟的排程周期。并行 MUST NOT 改变失败关闭语义。

#### Scenario: 一轮覆盖全部节点

- **WHEN** 目录可测节点数不超过 `max_nodes: 16`，健康作业运行一轮
- **THEN** 全部可测节点 MUST 在同一轮内被测，且上一轮写入的证据在下一轮开始时 MUST 仍然有效

#### Scenario: 并发不掩盖单节点失败

- **WHEN** 同一轮内一个节点失败、其余节点成功
- **THEN** 失败节点 MUST 只影响它自己的证据（按三档处理），其它节点 MUST 照常写入可发布证据

### Requirement: 下行来源是显式部署配置

`settings.products.precision_speed.candidates.download_source` MUST 只接受 `tuna` 或 `node`，MUST NOT 有缺省值：启用 precision-speed 应用或配置了成绩部署却没写它时，启动预检 MUST 失败。`download_source: tuna` 时 `mirror_url` MUST 必填，且 MUST 是 `https` 绝对地址、MUST 有路径（`/` 之后至少一个字符，裸 origin 与根路径不构成一次下载）、不带 query 与 fragment；路径这条 MUST 与客户端 DTO 的判据同口径，MUST NOT 出现 Hub 放行而客户端整批拒绝的地址。`node` 模式下 `mirror_url` 可省略，填写时仍 MUST 通过同一地址校验。更换来源 MUST 通过改配置并重启生效，同一响应 MUST NOT 混用两种来源，MUST NOT 在运行期按候选回退。

#### Scenario: 响应回写来源标签

- **WHEN** 部署选定 `download_source: tuna` 或 `node`，且候选响应可用
- **THEN** 响应级 `download.source` MUST 回写同值的 `tuna` 或 `node`，不得省略；客户端按它分派下行协议，MUST NOT 靠比对主机名或 URL 形状猜

#### Scenario: 缺少 download_source

- **WHEN** 部署绑定了 precision-speed 应用（或配置了 `results_deployment_env`），但没有写 `candidates.download_source`
- **THEN** 启动预检失败并报告缺少下载源，服务不启动，MUST NOT 由代码猜一个默认值

#### Scenario: 镜像地址不合法

- **WHEN** `download_source: tuna` 而 `mirror_url` 缺失、不是 `https` 绝对地址、没有路径（`https://host` 或 `https://host/`）、带 query 或带 fragment
- **THEN** 启动预检失败并报告镜像地址无效；MUST NOT 等到运行期才下发一个客户端 DTO 会整批拒绝的 `download.url`

#### Scenario: 不提供候选与成绩的部署

- **WHEN** 部署既没有启用 precision-speed 应用，也没有配置成绩部署
- **THEN** 不需要该键即可启动；候选与成绩能力都不提供

### Requirement: 候选端点与端点指纹不含下载

候选 MUST 只带 `socketUrl` 与 `uploadUrl`，两者 MUST 同属一个完整主机名且 effective port 一致；缺 `uploadUrl` 或与 socket 跨主机跨端口时 MUST 整节点不下发。端点指纹 MUST 只覆盖 `socketUrl`、`uploadUrl` 与 `control`，MUST NOT 覆盖节点自带的 `/download`。节点模式使用的下载地址 MUST 是 `https` 绝对地址。

#### Scenario: 节点换了下行路径

- **WHEN** 目录里某节点的 `/download` 地址变化，而 `socketUrl`、`uploadUrl` 与 `control` 不变
- **THEN** 端点指纹不变，既有健康证据继续有效；镜像模式的候选正文完全不受影响，节点模式的 `download.url` 随新地址变化

#### Scenario: 上传端点跨端口

- **WHEN** 候选的 `uploadUrl` 与 `socketUrl` 主机或 effective port 不一致
- **THEN** 该节点不下发，其余合格节点照常返回

### Requirement: 成绩记录下行来源

每条被接受的成绩 MUST 记录受理时部署的下载源（`tuna` 或 `node`）。该事实 MUST 独立于 `methodId`：`methodId` 仍描述测量方法（延迟三次取最小、下行分片合计、上传定长分段），本变更 MUST NOT 升版。榜单排序与分组 MUST 仍只按 `(nodeId, methodId)` 与下行速率，不按来源分组。本变更之前写入的成绩行 MUST 保持“未记录”，不回溯填充。

#### Scenario: 镜像模式下保存成绩

- **WHEN** 部署以 `download_source: tuna` 接收一轮合格成绩
- **THEN** 该成绩行的来源为 `tuna`，`methodId` 与该次测量上报的 `speedtest-cn-v3` 一致

#### Scenario: 换源后保存成绩

- **WHEN** 运维把部署从 `tuna` 改为 `node` 并重启，之后接收一轮成绩
- **THEN** 新成绩行的来源为 `node`，旧行仍为 `tuna`；两条在同一节点的榜单里仍按同一 `methodId` 参与比较，但可以事后按来源区分

### Requirement: 手机实测后直连同一节点测速

客户端 MUST 在开始后取一次候选，请求匿名；有效且有可执行协议才并行小流量选站，取验证最快者，平局按 Hub 顺序，锁同站后用 WS 文本回显测延迟、用同主机 HTTP `/download` 与 `/upload` 完成下载再上传。Hub MUST NOT 代理。节点不得收到 Hub 凭据、身份或归属。

#### Scenario: 慢首选或无可用节点

- **WHEN** 首选超时而另一候选完成有效探测，或所有探测均失败
- **THEN** 前者锁更快合格站，不自动换站；后者显示暂不可用，不产生测速结果。

### Requirement: 测速预算和结果口径清晰

双方 MUST 在预算内验证同轮有效下载字节与结束、上传服务端实收归因与结束及有效计时，才视为双向成功。客户端使用真实有效字节计算速率，短窗显示受预算限制；取消、离页、离线、切网、进后台或达截止即封存轮次并释放连接，不消费晚到事件、不上传无效结果。

#### Scenario: 有 101 或送出但无实收

- **WHEN** 替身仅报告握手、send 成功、单向、八字节存活、重复/串轮、无完结或超预算
- **THEN** Hub 不发布健康，客户端不产生合格成绩或上报；已有单项可按原因展示，不补零、不改站重测。

### Requirement: 目标 AppID 的实际入口及缺失事件

Hub MUST 用当前有效权威只读配置核对 requestdomain 的 Hub 和必要 HTTPS 控制、wsrequestdomain 的 WSS，精确完整主机及各栏端口规则。只在后台用的入口不进入微信栏。对连续确认缺失持久记录并独立有界通知，补齐后关闭事件；失败不伪装空或恢复，不回退手填白名单。双栏读取的凭证 SHALL 优先稳定端点，并在该 AppID 明确不支持稳定端点时回退普通端点；没有凭证缓存或两种方式都取不到凭证时才记为无凭证并跳过本轮。

#### Scenario: 显式 443 和双栏独立

- **WHEN** 仅 requestdomain 含省略端口的一项、必要控制使用显式 :443，且 wsrequestdomain 未配置 WSS
- **THEN** 两项均各自缺失，整节点不下发；权威补齐后仍需合格探针，不因通知成功放行。

#### Scenario: 权威空与查询失败

- **WHEN** 权威读取完整空栏，或超时且先前成功快照仍有效且无撤销
- **THEN** 前者立即过滤且记录确认缺失，后者不生成空栏/恢复/续期，仍仅在有效期限内使用上次证据。

#### Scenario: 稳定端点不可用但普通端点可用

- **WHEN** 目标 AppID 的稳定端点返回 `40125`，同一 AppID + AppSecret 的普通端点可换取凭证
- **THEN** 本轮用回退取得的凭证读取双栏并推进 domains 发布事实，不记为 `no_token`，也不写空栏。

### Requirement: 当前网络详情仅按需返回本次公网出口

GET /api/v1/apps/{app}/precision-speed/public-egress MUST 独立于候选与归属授权，仅返回经可信直连或明确入口确认的本次公网地址。匿名、无参数且不记录请求原 IP 或结果；无可靠公网来源返回 503。仅响应当前手动详情查询，不提供查询第三方的能力。

#### Scenario: 无节点或来源不可信

- **WHEN** 候选暂不可用而本次访问有可信公网来源，或详情请求仅携带客户端自报来源
- **THEN** 若自查已获准启用且未限流，前者返回当前连接公网地址；后者无可信连接事实时返回 503；不查询旧供应商，不回填到候选。

#### Scenario: 自查默认关闭，限额与选站独立

- **WHEN** 应用已绑定但未启用自查，或自查已达本应用的独立限额，或请求用 HEAD 而非 GET
- **THEN** 未启用且未限流时返回 503；超限时返回 429 和正秒 `Retry-After`，不占候选限额，不使用来源 IP 计数；HEAD 执行同一校验、限额和状态规则，无正文。匹配路由的响应带 `Cache-Control: no-store` 和 Hub 生成的请求 ID，不记录原地址、来源头或响应值。

### Requirement: 测速预算由配置决定并原样下发

候选下发的 `budget` MUST 来自 `settings.products.precision_speed.budget`，MUST NOT 由代码常量决定。配置 MUST 只接受 `download_max_ms`、`upload_max_ms`、`download_max_bytes`、`upload_max_bytes` 四个键，缺省值 MUST 为 10000、10000、10000000000（10 GB）、1000000000（1 GB）。`totalMaxBytes` MUST 等于 `download_max_bytes + upload_max_bytes`（缺省 11000000000），MUST NOT 作为独立配置键。`selectionMaxMs`（缺省 1200，上限 2000）与 `selectionMaxRequests`（固定 1）MUST NOT 随该配置变化。桥接 MUST 把配置值原样写进端点事实的 `payload_limits`，读侧 MUST NOT 再按产品上限裁剪。

#### Scenario: 未配置预算

- **WHEN** 部署未写 `settings.products.precision_speed.budget`
- **THEN** 候选的 `budget` 为 `downloadMaxMs=10000`、`uploadMaxMs=10000`、`downloadMaxBytes=10000000000`、`uploadMaxBytes=1000000000`、`totalMaxBytes=11000000000`

#### Scenario: 配置覆盖预算

- **WHEN** 部署把 `budget.upload_max_bytes` 设为 52428800（50 MiB）
- **THEN** 端点事实与候选的 `uploadMaxBytes` 为 52428800，`totalMaxBytes` 为 `download_max_bytes + 52428800`，读侧不再裁剪成其他值

#### Scenario: 越界配置拒启

- **WHEN** 任一方向上限为 0，或 `download_max_ms`／`upload_max_ms` 超过 10000，或 `download_max_bytes` 超过 10000000000，或 `upload_max_bytes` 超过 1000000000，或写了 `total_max_bytes` 这类未知键
- **THEN** 启动预检失败并报告预算越界，服务不启动，MUST NOT 静默收窄后继续

### Requirement: 每个方向的测速以「时长或流量先到」结束并产出读数

客户端可观察的结束语义 MUST 按方向独立判定：该方向测满 `*MaxMs` 或收／发到该方向 `*MaxBytes`，任一先满足即停止。两种结束 MUST 都产出该方向的有效读数（实际字节数与耗时）；因达到字节上限结束的 MUST 标记为 `limited`，因时间到结束的 MUST NOT 标记 `limited`，也 MUST NOT 计为超时。只有该方向一个有效字节都没拿到时才 MUST 判为失败。

#### Scenario: 下行时间先到

- **WHEN** 下行在 `downloadMaxMs`（缺省 10 秒）内未读到 `downloadMaxBytes`（缺省 10 GB）
- **THEN** 停止下行，用这 10 秒内实际读到的字节与耗时产出读数，不标 `limited`，不算超时

#### Scenario: 下行流量先到

- **WHEN** 下行在 10 秒内读满 `downloadMaxBytes`
- **THEN** 立即停止下行，产出读数并标记 `limited`

#### Scenario: 上行时间先到

- **WHEN** 上行在 `uploadMaxMs`（缺省 10 秒）内未发满 `uploadMaxBytes`（缺省 1 GB）
- **THEN** 停止上行，用这 10 秒内实际发出的字节与耗时产出读数，不标 `limited`，不算超时

#### Scenario: 上行流量先到

- **WHEN** 上行在 10 秒内发满 `uploadMaxBytes`
- **THEN** 立即停止上行，产出读数并标记 `limited`

#### Scenario: 一个字节都没拿到

- **WHEN** 某方向在额度内没有拿到任何有效字节
- **THEN** 该方向判为失败，不产出读数

### Requirement: 健康测量不按客户端预算传输

健康测量作业 MUST 使用固定的每方向 64 KiB 验证载荷（且不超过该方向上限与剩余总量），MUST NOT 把下发给客户端的 `downloadMaxBytes`／`uploadMaxBytes` 当成每轮探测的传输量。健康作业只验证双向协议可用并写计量状态，不采集速度读数。

#### Scenario: 缺省预算下的健康探测

- **WHEN** 候选预算为缺省的 10 GB／1 GB，健康作业测量一个节点
- **THEN** 下载与上传各只传输 64 KiB，计量记录写入的 `budget` 仍等于端点事实的 `payload_limits`

#### Scenario: 改预算后旧证据失配

- **WHEN** 预算配置改变而健康与计量证据仍是旧预算下产生的
- **THEN** 读侧因 `capacity.budget != endpoint_facts.payload_limits` 不放行该节点，候选返回 `503`，直到健康作业写入新证据

### Requirement: 健康测量的延迟判据只覆盖 PING 往返

延迟段 MUST 把「连接 + TLS 握手 + WS 升级」与「PING 回显」分开计时。前一段 MUST 只受健康作业的 `settings.products.precision_speed.health.timeout_ms`（默认 4000ms）限制，MUST NOT 计入端点事实下发的选择预算 `selectionMaxMs`；只有 PING 回显往返 MUST 受 `selectionMaxMs` 限制。失败原因 MUST 按阶段给出稳定取值 `latency-tls`、`latency-upgrade`、`latency-accept`、`latency-echo`，MUST NOT 合并成单一原因。四段中任一段失败 MUST 仍按失败关闭删除该节点当前代的健康与计量证据。

#### Scenario: 握手慢但回显快

- **WHEN** 节点的 TLS 握手或 WS 升级耗时超过 `selectionMaxMs` 但未超 `timeout_ms`，且 PING 回显往返在 `selectionMaxMs` 内
- **THEN** 该节点判为通过，正常写入健康与计量证据，已有证据不被删除

#### Scenario: 回显超预算

- **WHEN** PING 回显往返超过 `selectionMaxMs`
- **THEN** 该节点判为失败，`reason` 为 `latency-echo`，删除同端点代次的旧健康与计量，不写健康

#### Scenario: 握手超时仍判失败

- **WHEN** 连接或 TLS 握手超过 `timeout_ms`
- **THEN** 该节点判为失败，`reason` 为 `latency-tls`，删除同端点代次的旧健康与计量

#### Scenario: 四段失败可区分

- **WHEN** 失败分别发生在 TLS 握手、HTTP 升级（响应不是 101 或升级超时）、`Sec-WebSocket-Accept` 校验、PING 回显不匹配或超时
- **THEN** `precision_speed_health_failed` 的 `reason` 分别为 `latency-tls`、`latency-upgrade`、`latency-accept`、`latency-echo`，日志足以区分节点停摆与链路慢

### Requirement: 发布修订号只由内容决定

`catalog` 与 `domains` 两条发布流的修订号 MUST 只由该流当前内容的指纹决定，MUST NOT 包含批次代次 `generation`。同一内容重发 MUST 得到同一修订号并只推进有效期；内容变化 MUST 得到不同修订号。批次代次 MUST 保持单调，继续承担推进顺序与回退判定，MUST NOT 被修订号使用。

#### Scenario: 内容未变时重发不改修订号

- **WHEN** 一轮新的完整采集或一次成功的双栏读取得到与当前事实完全相同的内容
- **THEN** 该流推进一个新的批次代次并刷新有效期，修订号与推进前相同
- **AND** 已写下的健康证据的 `catalog_revision` / `domain_revision` 仍与当前事实相等，不被作废

#### Scenario: 内容变化时修订号必须变

- **WHEN** 新的采集结果或双栏读取内容与当前事实不同
- **THEN** 该流修订号改变，旧健康证据不再匹配，节点在下一轮健康测量写入前不进入候选

#### Scenario: 同一批重放仍幂等

- **WHEN** 同一批次（同代次、同批标识、同指纹）被重放
- **THEN** 发布层返回重放结论，不重复推进、不改写有效期

### Requirement: 有效期与调度周期的不变量可校验

健康作业的有效期 MUST 大于「覆盖全部可测节点所需轮数 × 作业周期 + 续期余量」，且该不变量 MUST 在配置校验阶段检查，不满足时 MUST 拒跑并说明原因，MUST NOT 静默沿用。目录与双栏的有效期 MUST 不小于同一形式的下限，余量推导 MUST 记录在代码注释里。

#### Scenario: 有效期少于一个周期加余量

- **WHEN** `health.ttl_ms` 不大于一个健康作业周期加续期余量
- **THEN** 健康作业在读取配置后即报错结束，错误信息包含当前值与要求的下限，不执行任何测量

#### Scenario: 目录与双栏有效期覆盖一次漏跑

- **WHEN** 某一轮采集、桥接或双栏读取失败，下一轮正常
- **THEN** 目录与双栏证据在下一轮成功写入前仍然有效，候选不出现空窗

### Requirement: 名额不足时拒跑而不是静默跳过

当当前目录中可测量的节点数大于 `health.max_nodes` 时，健康作业 MUST 以错误结束，MUST NOT 只把多出的节点计入 `skipped` 后继续。错误与日志 MUST 给出目录可测节点数、`max_nodes` 与本轮未测量的节点数，并点名被排除的节点。

#### Scenario: 目录规模超过名额

- **WHEN** 当前目录有 18 个具备当前代端点事实的节点而 `max_nodes` 为 16
- **THEN** 本轮健康作业报错结束，日志含 `members=18`、`max_nodes=16`、`overflow=2` 与被排除的节点 ID
- **AND** 不写入任何节点的健康或计量证据

#### Scenario: 名额足够

- **WHEN** 可测节点数不超过 `max_nodes`
- **THEN** 本轮全部节点都获得测量名额，`overflow` 为 0

### Requirement: 单环节作业启动前自查前置

采集 → 桥接 → 双栏 → 健康 的顺序 MUST 由每个作业自己的前置断言保证，MUST NOT 只靠排程相位或配置注释。桥接作业 MUST 在写发布事实之前确认采集账本里存在本轮可用的完整批次；双栏作业 MUST 确认当前代目录已由桥接推进；健康测量作业 MUST 用与读侧准入同一份判据（`EvidenceState::missing()`）确认只缺健康与计量。前置未就绪时作业 MUST 记一条 `warn` 级跳过事件（`bridge_skipped`、`domain_sync_skipped`、`health_measure_skipped`），`reason` MUST 取自闭集常量而 MUST NOT 拼接动态字符串，并 MUST 以成功结束、不写任何证据。

#### Scenario: 冷启动时四个作业并发

- **WHEN** 调度进程启动，四个单环节作业都带 `run_on_start: true`，采集账本里还没有完整批次
- **THEN** 桥接、双栏与健康测量各自记录跳过事件并成功退出，不写任何发布事实或证据
- **AND** `precision_speed_evidence_chain` 在一个进程内按序跑完四段，把缺口补齐

#### Scenario: 前置未就绪不报失败

- **WHEN** 手工触发 `precision_speed_health_measure` 且当前代目录尚未推进
- **THEN** 任务以成功结束，日志一条 `warn` `health_measure_skipped`，`reason=catalog`
- **AND** 不建立外部客户端，也不写入健康或计量证据

#### Scenario: 过期采集批次不推进

- **WHEN** 采集账本里的完整批次已超过目录有效期，桥接作业被触发
- **THEN** 桥接记录 `bridge_skipped`，`reason=batch_expired`，不把该批推进为当前代

### Requirement: 证据链有周期性兜底

`precision_speed_evidence_chain` MUST 按固定周期排程，MUST NOT 只在进程启动时运行一次。每次触发 MUST 先做只读检查：当前证据齐全且都不临近过期时 MUST 直接跳过且不发起任何外部请求；存在缺失或临近过期时 MUST 按 采集 → 桥接 → 双栏 → 健康 的顺序补齐。

#### Scenario: 稳态下兜底不发请求

- **WHEN** 四个错峰作业都在正常运行，最早证据截止时间在预警窗口之外
- **THEN** 兜底检查记录跳过，不建立外部客户端、不采集、不测量

#### Scenario: 某个作业失败后自动补齐

- **WHEN** 某一轮健康测量失败，使现有健康证据的剩余有效期进入预警窗口
- **THEN** 下一次兜底检查发现缺口并在证据到期前按序跑完四段

### Requirement: 候选 503 直接说明缺少哪一步证据

候选接口因证据不可用返回 503 时 MUST 输出一条 `warn` 级日志，字段点明缺失的证据类别（目录、双栏、端点事实、健康、计量）与相关计数，MUST NOT 只输出统一不可用而不说明原因。诊断 MUST 按应用限频，MUST NOT 改变准入判据。

#### Scenario: 健康证据过期

- **WHEN** 目录与双栏有效、端点事实存在，但所有健康证据都已过期
- **THEN** 候选返回 503，日志一条 `warn`，`missing=health`，并给出候选数与受阻节点数

#### Scenario: 诊断不刷屏

- **WHEN** 同一应用在 30 秒内连续收到多次不可用
- **THEN** 只输出一条诊断 `warn`

### Requirement: 公网自查不设独立启用开关

`GET /api/v1/apps/{app}/precision-speed/public-egress` SHALL NOT 由 `settings.products.precision_speed.public_egress` 的独立启用开关控制。是否返回地址只由可信来源判定与按应用、按进程的请求限额决定；该配置段只接受正整数 `requests_per_minute`，写入其他键（含 `enabled`）MUST 被配置预检拒绝。

#### Scenario: 可信来源可用

- **WHEN** 直连对端或受信代理给出可确认的公网单播地址，且本次应用未超出自查限额
- **THEN** 返回 `200 {"ipAddress":"<规范化地址>"}` 并带 `Cache-Control: no-store`，不读取也不回显请求自带的地址字段

#### Scenario: 来源不可确认

- **WHEN** 入口模式为 `unknown`、对端不在 `trusted_proxies` 内、代理头缺失或给出非公网地址
- **THEN** 返回 `503 service_unavailable`，配额在此前已被消耗，不回落旧供应商或自报地址

#### Scenario: 超出自查限额

- **WHEN** 同一应用本次进程内请求已用尽 `requests_per_minute`
- **THEN** 返回 `429 too_many_requests` 并带正秒 `Retry-After`，不读取连接来源

#### Scenario: 写入已退役的开关

- **WHEN** 部署配置在 `settings.products.precision_speed.public_egress` 写入 `enabled`
- **THEN** 配置预检与启动均以「平台设置格式无效」失败，不静默忽略该键

### Requirement: 公网自查经真实入口可用

`GET /api/v1/apps/{app}/precision-speed/public-egress` 经公网入口
（openresty → frp → Hub）访问时 SHALL 返回 `200 {"ipAddress":"<客户端真实公网出口>"}`，
且返回地址 MUST 由入口核实后写入 `X-Precision-Speed-Client-IP`，MUST NOT 采用调用方
自报的地址。

Hub 的 TCP 对端在本拓扑下恒为 frpc 的回环连接，因此部署 MUST 使用
`ingress: proxy` 与 `trusted_proxies: [127.0.0.1]`；`trusted_proxies` MUST 只包含实际
直接对端的精确地址，MUST NOT 使用网段。入口 MUST 在转发前删除调用方传入的同名头并覆盖
为核实地址；入口未落实时部署 MUST 保持 `ingress: unknown`。

#### Scenario: 入口已落实转发头

- **WHEN** openresty 对 `/api/v1/apps/**` 设置了 `proxy_set_header X-Precision-Speed-Client-IP $remote_addr`，Hub 使用 `ingress: proxy` 且 `trusted_proxies` 含 `127.0.0.1`
- **THEN** 经 `https://hub.llz.asia` 的请求返回 `200`，`ipAddress` 等于该客户端真实公网出口，与 `curl -4 ifconfig.me` 一致

#### Scenario: 伪造来源头不生效

- **WHEN** 同一入口下调用方自带 `x-precision-speed-client-ip: 8.8.8.8`
- **THEN** 返回的 `ipAddress` 仍是入口核实的真实公网出口，不是 `8.8.8.8`；只有入口覆盖后的单个值被接受

#### Scenario: 入口未落实时保持闭锁

- **WHEN** 入口没有设置该头，而部署把 `ingress` 设为 `proxy`
- **THEN** 正常请求仍返回 `503 service_unavailable`，且调用方自带的同名头会被当成真值返回 `200`；这种情况 MUST 视为配置错误并回退 `ingress: unknown`，MUST NOT 作为可用状态交付

#### Scenario: 直连模式不适用于本拓扑

- **WHEN** 部署在 openresty + frp 链路上使用 `ingress: direct`
- **THEN** Hub 读到的对端是 `127.0.0.1`（回环，非公网），自查返回 `503`；MUST NOT 通过放宽公网地址判定来「修好」它
