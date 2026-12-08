# Spec Delta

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
