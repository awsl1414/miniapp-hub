# Spec Delta

## MODIFIED Requirements

### Requirement: 候选 API 和排序稳定

`GET /api/v1/apps/{app}/precision-speed/speed-tests/candidates` MUST 对启用该能力的应用开放，无需登录。可选查询参数只有 `has_system_proxy` 和 `use_ip_hint`，每键至多一次。成功响应 MUST 返回 `200` 和 JSON 对象，包含 `version`、`snapshotVersion`、`asOfMs`、`expiresAtMs`、响应级 `download`（对象，含非空 `url` 与 `source`）和由 1 至 6 个节点组成的 `candidates` 数组。每个候选包含 `id`、`label`、`operator`、`province`、`city`、`adapterId`、`expiresAtMs`、`socketUrl`、`uploadUrl`、`control` 和 `budget`；候选 MUST NOT 携带 `downloadUrl`。响应 MUST 设置 `Cache-Control: no-store` 并保留 `x-request-id`。

#### Scenario: 已知同城同运营商

- **WHEN** 同城同运营商的节点与邻省或跨运营商的节点同时合格
- **THEN** Hub 返回的顺序仍只是目录成员顺序，不把它排到前面；省份邻近、运营商与实测延迟的取舍由客户端在选择阶段完成

#### Scenario: 仅有一个健康节点或同分

- **WHEN** 仅一个合格节点，或多个节点在客户端的排序信号上同分
- **THEN** 只返回实际存在的合格节点，不复制节点或构造默认 URL；同分如何打破由客户端决定

#### Scenario: 合格节点多于上限

- **WHEN** 当前目录有 7 个及以上通过域名与健康校验的节点，且下行源为镜像
- **THEN** 按目录成员顺序返回前 6 条，其余不返回；不重排、不按地域或运营商挑选，已返回节点的相对顺序不变

#### Scenario: 下行源取镜像

- **WHEN** `settings.products.precision_speed.candidates.download_source` 为 `tuna`，`mirror_url` 为 `https://mirrors.example.invalid/ubuntu.iso`
- **THEN** 响应的 `download.url` 为该镜像地址、`download.source` 为 `tuna`，且与候选无关；候选按目录顺序照常出满上限

#### Scenario: 下行源取节点

- **WHEN** `download_source` 为 `node`，当前有多个合格节点
- **THEN** 响应只下发 1 条候选（目录顺序第一条合格节点），`download.url` 取该节点自己的 `https://…/download`、`download.source` 为 `node`；下行与上行落在同一节点，成绩的下载读数归属该节点

#### Scenario: 来源标签与协议分派一致

- **WHEN** 客户端收到响应级 `download`
- **THEN** 它 MUST 按 `download.source` 分派测量协议（`tuna` 走 `Range` 分段、`node` 走 `?size=`），MUST NOT 用主机名匹配或 URL 形状猜测来源；`source` 与部署配置、成绩行的 `download_source` 同值

#### Scenario: 下载地址未在请求域名里登记

- **WHEN** 响应级 `download.url` 的主机或端口没有出现在目标 AppID 当前 `requestdomain` 证据中
- **THEN** 整条候选响应不可用（`503`），MUST NOT 下发一个客户端取不到的地址

#### Scenario: 默认关闭与严格查询

- **WHEN** 应用没有显式启用候选能力，或已启用的应用收到未知键、重复键、无效枚举、非 `true` / `false` 的布尔值或损坏的百分号编码
- **THEN** 前者返回不区分关闭原因的 `404`，后者返回 `422` 且不回显输入；两者都不查目录或归属。没有参数时按通用候选处理，未知代理状态不得当作客户端明确确认无代理

#### Scenario: 无候选和异常请求

- **WHEN** 已启用应用无可用节点、输入值未知或重复、应用未知或停用，或请求超过配额
- **THEN** 分别返回 `503 service_unavailable`、`422 invalid_input`、`404 not_found` 或 `429 too_many_requests`，使用平台统一错误结构（`code`、`message`、`details: null`）。限流响应带正整数秒数的 `Retry-After`；无节点响应不承诺恢复时间，不带此头。目录查询失败或超出预算时同样返回 `503`，不附未知的恢复时间。上述响应均使用 `Cache-Control: no-store` 和服务端生成的 `x-request-id`；隐式 `HEAD` 保留对应状态和响应头且没有正文

#### Scenario: 当前目录与公开候选投影分离

- **WHEN** 当前目录含有不属于该应用、未准入、过期、健康失效或使用同一探测入口的节点，或读取时遇到目录切版
- **THEN** 成功 JSON 仅含同一内容版本下最终入选的节点及规定字段；按规范化 HTTPS 探测入口去重。不返回完整目录、批准证据、内部指纹、探测统计或用户归属。无发布版本或无合格节点时不回退旧目录或默认地址

## ADDED Requirements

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
