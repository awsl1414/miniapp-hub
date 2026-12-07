# Spec Delta

## MODIFIED Requirements

### Requirement: 下行来源是显式部署配置

`settings.products.precision_speed.candidates.download_source` MUST 只接受 `tuna`、`apple` 或 `node`，MUST NOT 有缺省值：启用 precision-speed 应用或配置了成绩部署却没写它时，启动预检 MUST 失败。仓库配置模板（`config/development.yaml`、`config/production.yaml` 的 `get_env` 默认实参与 `.env.example`）MUST 以 `node` 为默认值，MUST NOT 把镜像来源作为模板默认值。

`download_source: tuna` 时 `mirror_url` MUST 必填，`download_source: apple` 时 `apple_mirror_url` MUST 必填；两份地址 MUST 通过同一个校验函数，判据 MUST 相同：`https` 绝对地址、MUST 有路径（`/` 之后至少一个字符，裸 origin 与根路径不构成一次下载）、不带 query 与 fragment。路径这条 MUST 与客户端 DTO 的判据同口径，MUST NOT 出现 Hub 放行而客户端整批拒绝的地址。未被选中的来源地址可省略，填写时仍 MUST 通过同一校验；两份地址 MUST NOT 互相顶替（选了 `apple` 只给 `mirror_url` MUST 拒启）。`node` 模式下两份地址都可省略。更换来源 MUST 通过改配置并重启生效，同一响应 MUST NOT 混用两种来源，MUST NOT 在运行期按候选回退。

`apple` 与 `tuna` MUST 共用同一条镜像下行路径（`Range` 分段、只接受 `206`）：MUST NOT 为 `apple` 新增第二套测量逻辑，MUST NOT 以「镜像但另有 if 分支」的形式区分两者。两者在响应里只以 `download.source` 与 `download.url` 区分，客户端仍按 `download.source` 分派协议。`apple` 与 `tuna` 的候选条数上限 MUST 同为 `MAX_PUBLISHED_CANDIDATES`。

启用 `tuna` 时服务 MUST NOT 拒绝启动，但启动日志 MUST 记录一条 warn 级、带日志域的事件，事件名 MUST 为 `precision_speed_mirror_download_source_enabled`，字段 MUST 标明来源，内容 MUST 包含「公共镜像站可能按 Referer 或频率封禁微信小程序流量，启用前请先用真实小程序验证」这一风险说明。启用 `apple` 时 MUST NOT 产生该事件：实测不按 `Referer` 封禁，没有对应的运行期风险。未启用任何镜像来源时 MUST NOT 产生该事件。

成绩行 `precision_speed_private_rounds.download_source` MUST 接受 `tuna`、`node` 与 `apple`，MUST 继续接受 `NULL`（该列写入之前的历史行没有这个事实）；其他取值 MUST 被数据库 CHECK 拒绝。

#### Scenario: 响应回写来源标签

- **WHEN** 部署选定 `download_source: tuna`、`apple` 或 `node`，且候选响应可用
- **THEN** 响应级 `download.source` MUST 回写同值的 `tuna`、`apple` 或 `node`，不得省略；客户端按它分派下行协议，MUST NOT 靠比对主机名或 URL 形状猜

#### Scenario: 缺少 download_source

- **WHEN** 部署绑定了 precision-speed 应用（或配置了 `results_deployment_env`），但没有写 `candidates.download_source`
- **THEN** 启动预检失败并报告缺少下载源，服务不启动，MUST NOT 由代码猜一个默认值

#### Scenario: 模板默认值

- **WHEN** 部署按仓库模板启动且没有设置 `PS_DOWNLOAD_SOURCE`
- **THEN** 生效的下行来源 MUST 是 `node`，候选响应 `download.source` 为 `node`，启动日志 MUST NOT 出现镜像源风险告警

#### Scenario: 启用镜像源

- **WHEN** 部署设置 `PS_DOWNLOAD_SOURCE=tuna` 并提供合法 `mirror_url`，服务启动
- **THEN** 服务 MUST 正常启动，且启动日志 MUST 出现一条 warn 级事件，含「公共镜像站可能按 Referer 或频率封禁微信小程序流量，启用前请先用真实小程序验证」的风险说明

#### Scenario: 镜像地址不合法

- **WHEN** `download_source: tuna` 而 `mirror_url` 缺失或非法，或 `download_source: apple` 而 `apple_mirror_url` 缺失或非法（不是 `https` 绝对地址、没有路径、带 query 或带 fragment）
- **THEN** 启动预检失败并报告镜像地址无效；MUST NOT 等到运行期才下发一个客户端 DTO 会整批拒绝的 `download.url`

#### Scenario: 启用 Apple 源

- **WHEN** 部署设置 `PS_DOWNLOAD_SOURCE=apple` 与合法的 `apple_mirror_url`，服务启动并接收一次候选请求
- **THEN** 服务 MUST 正常启动，候选响应 `download.url` MUST 为该 Apple 地址、`download.source` MUST 为 `apple`，`candidates` MUST 按目录顺序出满上限（至多 6 条）；启动日志 MUST NOT 出现镜像源风险告警

#### Scenario: 成绩行记下 Apple 来源

- **WHEN** 部署以 `download_source: apple` 保存一条成绩
- **THEN** 该行 `download_source` MUST 为 `apple`，数据库 CHECK MUST 接受它；迁移回退后该行 MUST 变为 `NULL`，MUST NOT 被改写成 `tuna`
