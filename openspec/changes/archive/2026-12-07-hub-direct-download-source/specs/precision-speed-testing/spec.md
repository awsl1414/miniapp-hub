# Spec Delta

## MODIFIED Requirements

### Requirement: 下行来源是显式部署配置

`settings.products.precision_speed.candidates.download_source` MUST 只接受 `direct` 或 `node`，MUST NOT 有缺省值：启用 precision-speed 应用或配置了成绩部署却没写它时，启动预检 MUST 失败。两个取值 MUST 描述下载方式（客户端协议），MUST NOT 以 CDN 或供应商命名：换直链地址 MUST 只改配置，MUST NOT 需要改代码、改取值或改成绩行口径。仓库配置模板（`config/development.yaml`、`config/production.yaml` 的 `get_env` 默认实参与 `.env.example`）MUST 以 `node` 为默认取值，MUST NOT 内置任何具体 CDN 地址。

`download_source: direct` 时 `download_url`（`PS_DOWNLOAD_URL`）MUST 必填，且 MUST 是 `https` 绝对地址、MUST 有路径（`/` 之后至少一个字符，裸 origin 与根路径不构成一次下载）、不带 query 与 fragment；路径这条 MUST 与客户端 DTO 的判据同口径，MUST NOT 出现 Hub 放行而客户端整批拒绝的地址。`node` 模式下 MUST NOT 读取该地址，填写时仍 MUST 通过同一校验。MUST NOT 保留 `mirror_url`、`apple_mirror_url` 或任何按供应商命名的地址键，MUST NOT 接受 `tuna`、`apple` 作为取值别名：写回旧键或旧值 MUST 被配置预检拒绝。

更换取值或更换地址 MUST 通过改配置并重启生效，同一响应 MUST NOT 混用两种方式，MUST NOT 在运行期按候选回退。启动时 MUST NOT 按来源类型输出风险告警，MUST NOT 存在 `precision_speed_mirror_download_source_enabled` 事件：直链地址由部署方选定，Hub 无从判断其所属站点。

成绩行 `precision_speed_private_rounds.download_source` MUST 只接受 `direct`、`node` 与 `NULL`。升级迁移 MUST 把历史值 `tuna`、`apple` 归并为 `direct`；回退 MUST 把 `direct` 退回 `NULL` 并恢复旧取值集合，MUST NOT 把 `direct` 伪记成某个供应商。

#### Scenario: 响应回写下载方式标签

- **WHEN** 部署选定 `download_source: direct` 或 `node`，且候选响应可用
- **THEN** 响应级 `download.source` MUST 回写同值的 `direct` 或 `node`，不得省略；客户端按它分派下行协议（`direct` 走 `Range` 分段、`node` 走 `?size=`），MUST NOT 靠比对主机名或 URL 形状猜

#### Scenario: 缺少 download_source

- **WHEN** 部署绑定了 precision-speed 应用（或配置了 `results_deployment_env`），但没有写 `candidates.download_source`
- **THEN** 启动预检失败并报告缺少下载源，服务不启动，MUST NOT 由代码猜一个默认值

#### Scenario: 模板默认值

- **WHEN** 部署按仓库模板启动且没有设置 `PS_DOWNLOAD_SOURCE` 与 `PS_DOWNLOAD_URL`
- **THEN** 生效的下行方式 MUST 是 `node`，候选响应 `download.source` 为 `node`，`download.url` 取本轮候选节点的 `/download`

#### Scenario: 直链模式下发配置的地址

- **WHEN** 部署以 `download_source: direct` 与合法的 `download_url` 启动并收到一次候选请求
- **THEN** 响应级 `download.url` MUST 为该配置值、`download.source` MUST 为 `direct`，`candidates` MUST 按目录顺序出满上限（至多 6 条），下载地址与候选端点无关

#### Scenario: 直链缺少地址

- **WHEN** `download_source: direct` 而 `download_url` 缺失或为空
- **THEN** 启动预检失败并报告「精准测速直链下载源需要 download_url」，服务不启动

#### Scenario: 直链地址不合法

- **WHEN** `download_url` 不是 `https` 绝对地址、没有路径（`https://host` 或 `https://host/`）、带 query 或带 fragment
- **THEN** 启动预检失败并报告「精准测速直链下载地址无效」；MUST NOT 等到运行期才下发一个客户端 DTO 会整批拒绝的 `download.url`

#### Scenario: 旧取值与旧键不再被接受

- **WHEN** 配置写 `download_source: tuna` 或 `apple`，或写回 `mirror_url`、`apple_mirror_url`
- **THEN** 配置预检失败（未知枚举或未知键），MUST NOT 以别名方式接受，MUST NOT 出现过渡期双读

#### Scenario: 历史成绩行的取值迁移

- **WHEN** 升级迁移应用于含 `tuna` 或 `apple` 历史行的库
- **THEN** 这些行 MUST 变为 `direct`，CHECK MUST 只接受 `direct`、`node` 与 `NULL`；回退后这些行 MUST 变为 `NULL`，CHECK MUST 恢复旧取值集合
