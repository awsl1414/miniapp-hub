# Spec Delta

## MODIFIED Requirements

### Requirement: 候选 API 和排序稳定

`GET /api/v1/apps/{app}/precision-speed/speed-tests/candidates` MUST 对启用该能力的应用开放，无需登录。可选查询参数只有 `has_system_proxy` 和 `use_ip_hint`，每键至多一次。成功响应 MUST 返回 `200` 和 JSON 对象，包含 `version`、`snapshotVersion`、`asOfMs`、`expiresAtMs`、响应级 `download` 和由 1 至 6 个节点组成的 `candidates` 数组。每个候选包含 `id`、`label`、`operator`、`province`、`city`、`adapterId`、`expiresAtMs`、`socketUrl`、`uploadUrl`、`control` 和 `budget`；`downloadUrl` 由下行方式决定（见下）。响应 MUST 设置 `Cache-Control: no-store` 并保留 `x-request-id`。

#### Scenario: 已知同城同运营商

- **WHEN** 请求带 `use_ip_hint=true` 并查到省市与运营商，同城同运营商节点与跨网节点同时合格
- **THEN** 同运营商节点 MUST 排在跨运营商节点之前，即使后者靠同城、同省与距离拿到的总分更高

#### Scenario: 仅有一个健康节点或同分

- **WHEN** 仅一个合格节点，或多个节点在所有打分项上同分
- **THEN** 只返回实际存在的合格节点，不复制节点或构造默认 URL；同分顺序 MUST 按候选 ID 字典序确定

#### Scenario: 合格节点多于上限

- **WHEN** 当前目录有 7 个及以上通过域名与健康校验的节点
- **THEN** 按分数从高到低返回前 6 条，其余不返回；同一份快照与同一个地域提示下，两次请求的候选顺序 MUST 相同

#### Scenario: 默认关闭与严格查询

- **WHEN** 应用没有显式启用候选能力，或已启用的应用收到未知键、重复键、无效枚举、非 `true` / `false` 的布尔值或损坏的百分号编码
- **THEN** 前者返回不区分关闭原因的 `404`，后者返回 `422` 且不回显输入；两者都不查目录或归属。没有参数时按通用候选处理，未知代理状态不得当作客户端明确确认无代理

#### Scenario: 无候选和异常请求

- **WHEN** 已启用应用无可用节点、输入值未知或重复、应用未知或停用，或请求超过配额
- **THEN** 分别返回 `503 service_unavailable`、`422 invalid_input`、`404 not_found` 或 `429 too_many_requests`，使用平台统一错误结构（`code`、`message`、`details: null`）。限流响应带正整数秒数的 `Retry-After`；无节点响应不承诺恢复时间，不带此头。目录查询失败或超出预算时同样返回 `503`，不附未知的恢复时间。上述响应均使用 `Cache-Control: no-store` 和服务端生成的 `x-request-id`；隐式 `HEAD` 保留对应状态和响应头且没有正文

#### Scenario: 当前目录与公开候选投影分离

- **WHEN** 当前目录含有不属于该应用、未准入、过期、健康失效或使用同一探测入口的节点，或读取时遇到目录切版
- **THEN** 成功 JSON 仅含同一内容版本下最终入选的节点及规定字段；按规范化 HTTPS 探测入口去重。不返回完整目录、批准证据、内部指纹、探测统计或用户归属。无发布版本或无合格节点时不回退旧目录或默认地址

### Requirement: 选站使用境内本地 IP 归属查询

IP 归属推断 MUST 在中国大陆部署的 Hub 内完成，支持 IPv4 和 IPv6，使用免费的离线数据。用户允许 IP 归属推荐时，服务端只对可信连接来源推断省市和出口运营商。用户跳过推断、结果缺失或数据不可用时，MUST 继续返回通用候选。选站 MUST NOT 调用微信定位接口或付费网络服务。

归属结果 MUST 进入同一次读视图并参与候选排序（见「候选 API 和排序稳定」）：查到省市与运营商时按运营商、同市、同省与到省份省会的距离排序；查不到时 MUST 只用证据新鲜度与健康档位排序，同分按候选 ID 字典序，MUST NOT 把「查不到」当成同城或同运营商。

#### Scenario: 使用真实连接来源

- **WHEN** 客户端自行发送转发头、源 IP 字段或其他定位数据，或受信任入口提供有效公网来源地址
- **THEN** 仅使用直连来源或受信任入口提供的地址作为 IP 推断输入，不采信客户端自报来源

#### Scenario: 用户跳过或归属数据缺失

- **WHEN** 未传 `use_ip_hint`、明确传 `false`、使用系统代理、IP 库不可用或对应地址未知
- **THEN** 返回合格候选（不超过下发上限），顺序 MUST 只由证据新鲜度、健康档位与候选 ID 决定，MUST NOT 因为缺少归属而改变准入；候选本身的排序信号不包含任何客户端自报地址

## ADDED Requirements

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
