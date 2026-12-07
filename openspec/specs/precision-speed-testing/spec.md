# Precision Speed Testing Specification

## Purpose

为已启用的 Precision Speed 应用提供匿名国内测速候选。Hub 只发布已准入且健康的节点元数据，不转发手机测速流量。

本规格记录现行候选契约：响应字段是 `version`、`snapshotVersion`、`asOfMs` 和 `expiresAtMs`，每个候选含 `id`、`label`、`operator`、`province`、`city`、`adapterId`、`expiresAtMs`、`socketUrl`、`downloadUrl`、`uploadUrl`、`control` 和 `budget`，查询键只有 `has_system_proxy` 和 `use_ip_hint`。旧的 `snapshot_version`、`ping_url` 与 `network_type` 已退役：前两者不再是响应字段，`network_type` 携带即 `422`。字段、状态码与示例以 [`docs/api/README.md`](../../docs/api/README.md) 和 [`docs/api/openapi.json`](../../docs/api/openapi.json) 为准。

## Requirements

### Requirement: 候选来自已准入的国内免费节点

首期候选目录 MUST 来自 `spiritLHLS/speedtest.cn-CN-ID` 的 `CN.csv`，按来源与节点 ID 标识。只有中国大陆节点，且运营方允许本产品的探测和上下行测速、无按次或流量收费、用于相应小程序网络 API 的 HTTPS 域名和端口已配置、协议已通过真机验证、健康状态有效，才可下发。

#### Scenario: CSV 含有未准入的节点

- **WHEN** 源目录包含 HTTP、公网 IP 字面量、未经授权、收费、未在微信配置、校验失败或已停用的节点
- **THEN** 这些节点不会出现在候选响应中，已通过全部准入条件的节点仍可返回

#### Scenario: 节点更换地址或被移除

- **WHEN** 新目录替换节点的域名、端口或测速 URL，或移除节点
- **THEN** 旧地址从新一轮选站中退出。地址变更后的节点通过对应准入校验后方可恢复。HTTPS 域名或端口变化须先完成微信配置

### Requirement: 同步和健康检查可独立失败

候选请求 MUST 使用已发布的完整快照，全程不等待 GitHub 或第三方探测。停用、撤销授权、过期或健康失效的节点 MUST 从候选中排除。后端健康任务 MUST 默认关闭，只探测当前有效批准的同源 HTTPS `/hello`，使用经校验的本次公网解析地址并保留 TLS 域名校验。健康任务 MUST 跨应用和重启实施同一规范入口的最严有效批准额度，且不跳转、不经代理、不自动重试。

健康与计量证据 MUST 按**测量目标**归属当前目录：应用、节点、端点代次、端点指纹与适配器一致即成立。发布修订号（目录内容修订号、微信双栏修订号）MUST 只作证据来源的追溯标识，MUST NOT 单独作为失效条件。端点或适配器变化、证据到期、目录或双栏批次到期、健康退场（`dead`）或计量不可用时，该节点 MUST 从候选中排除。

#### Scenario: 多应用共用探测入口且作业重启

- **WHEN** 两个已启用的应用批准同一探测入口，且一次探测获得额度后作业重启
- **THEN** 本轮最多发一次请求，后续启动在等待周期内不再发请求；只对各应用仍有效的当前批准记录健康结果

#### Scenario: 入口计费范围未确认或出站前变更

- **WHEN** 入口没有独立免费额度确认，或领取后、发送前确认时发现目录或批准集合已变更
- **THEN** 不派发 HTTP；没有独立额度确认时也不解析 DNS。已开始的探测不能用迟到结果恢复撤销或换版后的节点

#### Scenario: 同步异常且旧站点仍健康

- **WHEN** GitHub 临时不可达或返回格式异常，上一份有效目录中仍有通过健康检查的节点
- **THEN** 继续下发符合条件的旧快照，记录同步失败且不更新内容版本

#### Scenario: 同步成功但节点健康过期

- **WHEN** 无新健康结果或健康检查达到失败阈值
- **THEN** 该节点不再进入候选。无合格节点时按候选接口返回暂不可用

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

IP 归属推断 MUST 在中国大陆部署的 Hub 内完成，支持 IPv4 和 IPv6，使用免费的离线数据。用户允许 IP 归属推荐时，服务端只对可信连接来源推断省市和出口运营商。用户跳过推断、结果缺失或数据不可用时，MUST 继续返回通用候选。选站 MUST NOT 调用微信定位接口或付费网络服务。

#### Scenario: 使用真实连接来源

- **WHEN** 客户端自行发送转发头、源 IP 字段或其他定位数据，或受信任入口提供有效公网来源地址
- **THEN** 仅使用直连来源或受信任入口提供的地址作为 IP 推断输入，不采信客户端自报来源

#### Scenario: 用户跳过或归属数据缺失

- **WHEN** 未传 `use_ip_hint`、明确传 `false`、使用系统代理、IP 库不可用或对应地址未知
- **THEN** 按目录成员顺序返回合格候选（不超过下发上限）；Hub 不据此重排，省份邻近与运营商的选站排序由客户端完成

### Requirement: 候选 API 和排序稳定

`GET /api/v1/apps/{app}/precision-speed/speed-tests/candidates` MUST 对启用该能力的应用开放，无需登录。可选查询参数只有 `has_system_proxy` 和 `use_ip_hint`，每键至多一次。成功响应 MUST 返回 `200` 和 JSON 对象，包含 `version`、`snapshotVersion`、`asOfMs`、`expiresAtMs` 和由 1 至 6 个节点组成的 `candidates` 数组。每个候选包含 `id`、`label`、`operator`、`province`、`city`、`adapterId`、`expiresAtMs`、`socketUrl`、`downloadUrl`、`uploadUrl`、`control` 和 `budget`。响应 MUST 设置 `Cache-Control: no-store` 并保留 `x-request-id`。

#### Scenario: 已知同城同运营商

- **WHEN** 同城同运营商的节点与邻省或跨运营商的节点同时合格
- **THEN** Hub 返回的顺序仍只是目录成员顺序，不把它排到前面；省份邻近、运营商与实测延迟的取舍由客户端在选择阶段完成

#### Scenario: 仅有一个健康节点或同分

- **WHEN** 仅一个合格节点，或多个节点在客户端的排序信号上同分
- **THEN** 只返回实际存在的合格节点，不复制节点或构造默认 URL；同分如何打破由客户端决定

#### Scenario: 合格节点多于上限

- **WHEN** 当前目录有 7 个及以上通过域名与健康校验的节点
- **THEN** 按目录成员顺序返回前 6 条，其余不返回；不重排、不按地域或运营商挑选，已返回节点的相对顺序不变

#### Scenario: 默认关闭与严格查询

- **WHEN** 应用没有显式启用候选能力，或已启用的应用收到未知键、重复键、无效枚举、非 `true` / `false` 的布尔值或损坏的百分号编码
- **THEN** 前者返回不区分关闭原因的 `404`，后者返回 `422` 且不回显输入；两者都不查目录或归属。没有参数时按通用候选处理，未知代理状态不得当作客户端明确确认无代理

#### Scenario: 无候选和异常请求

- **WHEN** 已启用应用无可用节点、输入值未知或重复、应用未知或停用，或请求超过配额
- **THEN** 分别返回 `503 service_unavailable`、`422 invalid_input`、`404 not_found` 或 `429 too_many_requests`，使用平台统一错误结构（`code`、`message`、`details: null`）。限流响应带正整数秒数的 `Retry-After`；无节点响应不承诺恢复时间，不带此头。目录查询失败或超出预算时同样返回 `503`，不附未知的恢复时间。上述响应均使用 `Cache-Control: no-store` 和服务端生成的 `x-request-id`；隐式 `HEAD` 保留对应状态和响应头且没有正文

#### Scenario: 当前目录与公开候选投影分离

- **WHEN** 当前目录含有不属于该应用、未准入、过期、健康失效或使用同一探测入口的节点，或读取时遇到目录切版
- **THEN** 成功 JSON 仅含同一内容版本下最终入选的节点及规定字段；按规范化 HTTPS 探测入口去重。不返回完整目录、批准证据、内部指纹、探测统计或用户归属。无发布版本或无合格节点时不回退旧目录或默认地址

### Requirement: 选站暴露最少的网络和身份信息

候选请求 MUST NOT 要求会话或采集经纬度、SIM、手机号、SSID、BSSID 或局域网 IP。获准使用的公网来源仅用于当次离线归属查询，不返回，也不写入业务持久化表、日志或追踪。候选接口 MUST NOT 接收或转发节点探测和测速流量。

#### Scenario: 观察候选入口

- **WHEN** 合成请求包含身份、票据、来源地址或自填请求 ID
- **THEN** 接口只以服务端请求 ID 关联路由和状态，日志和错误不包含上述原始值；成功响应只包含已批准节点的公开字段

### Requirement: 503 分因按同一归属判据计数

候选不可用时输出的 `precision_speed_candidates_unavailable` MUST 按与准入相同的测量目标判据统计健康与计量行数，MUST NOT 按整代修订号统计。计数口径不一致时，台账齐全而候选可下发的状态 MUST NOT 被报成 `missing=health`，也 MUST NOT 因此触发整链补跑。

#### Scenario: 换版后端点未变的节点仍计为有效

- **WHEN** 目录换了内容但若干节点的端点未变，候选因此仍可下发
- **THEN** 诊断里的 `health` 与 `metering` MUST 计入这些节点，而不是报 0
