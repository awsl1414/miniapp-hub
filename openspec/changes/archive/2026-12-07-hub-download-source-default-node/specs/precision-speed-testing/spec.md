# Spec Delta

## MODIFIED Requirements

### Requirement: 下行来源是显式部署配置

`settings.products.precision_speed.candidates.download_source` MUST 只接受 `tuna` 或 `node`，MUST NOT 有缺省值：启用 precision-speed 应用或配置了成绩部署却没写它时，启动预检 MUST 失败。仓库配置模板（`config/development.yaml`、`config/production.yaml` 的 `get_env` 默认实参与 `.env.example`）MUST 以 `node` 为默认值，MUST NOT 把 `tuna` 作为模板默认值。`download_source: tuna` 时 `mirror_url` MUST 必填，且 MUST 是 `https` 绝对地址、MUST 有路径（`/` 之后至少一个字符，裸 origin 与根路径不构成一次下载）、不带 query 与 fragment；路径这条 MUST 与客户端 DTO 的判据同口径，MUST NOT 出现 Hub 放行而客户端整批拒绝的地址。`node` 模式下 `mirror_url` 可省略，填写时仍 MUST 通过同一地址校验。更换来源 MUST 通过改配置并重启生效，同一响应 MUST NOT 混用两种来源，MUST NOT 在运行期按候选回退。

镜像源（`tuna`）的代码路径与 `Range` 分段协议 MUST 保留，`DownloadPlan` MUST 保留 `tuna` 与 `node` 两个取值：公共镜像站当前没有可用站点，保留实现是为了有可用镜像或自建源时只改配置即可启用。启用 `tuna` 时服务 MUST NOT 拒绝启动，但启动日志 MUST 记录一条 warn 级、带日志域的事件，内容 MUST 包含「公共镜像站可能按 Referer 或频率封禁微信小程序流量，启用前请先用真实小程序验证」这一风险说明；未启用 `tuna` 时 MUST NOT 产生该事件。

#### Scenario: 响应回写来源标签

- **WHEN** 部署选定 `download_source: tuna` 或 `node`，且候选响应可用
- **THEN** 响应级 `download.source` MUST 回写同值的 `tuna` 或 `node`，不得省略；客户端按它分派下行协议，MUST NOT 靠比对主机名或 URL 形状猜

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

- **WHEN** `download_source: tuna` 而 `mirror_url` 缺失、不是 `https` 绝对地址、没有路径（`https://host` 或 `https://host/`）、带 query 或带 fragment
- **THEN** 启动预检失败并报告镜像地址无效；MUST NOT 等到运行期才下发一个客户端 DTO 会整批拒绝的 `download.url`
