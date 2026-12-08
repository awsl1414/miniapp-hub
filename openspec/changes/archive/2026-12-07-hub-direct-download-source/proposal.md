# Proposal

## Why

`settings.products.precision_speed.candidates.download_source` 与成绩行的 `download_source` 目前按**供应商**命名：`tuna`、`apple`、`node`。这个命名把「这一轮用哪个 CDN」写进了契约：换一个 CDN 要改 Rust 枚举、改 OpenAPI 枚举、改前端取值白名单、改数据库 CHECK，而客户端只要能读到一个能回 `206` 的固定地址就够了。用户裁定：不要出现具体供应商名，按**下载方式**命名，换 CDN 时只改配置里的 URL。

## What Changes

- `DownloadChannel` 只剩 `Direct` / `Node`（令牌 `direct` / `node`）；删除 `Tuna`、`Apple` 与只为区分两个镜像来源存在的 `MirrorSource`。
- `DownloadPlan::Mirror { url, source }` 改为 `DownloadPlan::Direct { url }`：直链是一个地址，不再携带来源参数；`DownloadPlan::mirror(raw, source)` 改为 `DownloadPlan::direct(raw)`，校验规则不变（https 绝对地址、必须有路径、不带 query 与 fragment）。
- 配置键合并：删除 `mirror_url`（`PS_MIRROR_URL`）与 `apple_mirror_url`（`PS_APPLE_MIRROR_URL`），只保留 `download_url`（`PS_DOWNLOAD_URL`）。`direct` 时必填，`node` 时不读但仍校验。仓库模板的 `PS_DOWNLOAD_URL` 默认空，不给任何具体 CDN 地址。
- 删除 `warn_mirror_risk` 与 `precision_speed_mirror_download_source_enabled` 事件：直链是部署方自己选的地址，没有可预判的运行期风险；只为真实存在的风险告警。
- 数据库：新增迁移 `m20261204_020000_precision_speed_download_source_kind`，把 `precision_speed_private_rounds.download_source` 的历史值 `tuna`、`apple` 归并为 `direct`，并把 CHECK 收窄到 `('direct','node')`。回退把 `direct` 退回 `NULL` 并恢复旧取值集合。
- 同步 `config/development.yaml`、`config/production.yaml`、`.env.example`、`config/configuration-reference.yaml`、`docs/wiki/precision-speed.md`、`docs/wiki/status.md`、`docs/api/README.md` 与 `docs/api/openapi.json`。
- 本变更取代 `hub-apple-cdn-download-source`、`hub-response-level-download-source` 与 `hub-download-source-default-node` 里对 `tuna` / `apple` 取值的表述；三个目录保留为历史记录并标注取代关系。

## Capabilities

### Modified Capabilities

- `precision-speed-testing`：下行来源的取值集合改为按下载方式命名（`direct` / `node`）、配置键合并为 `download_url`、取消启动风险告警、成绩行取值随迁移改写。

## Impact

- Hub 代码：`src/miniapps/precision_speed/catalog/publication_gate.rs`（`DownloadChannel`、`DownloadPlan`、投影）、`src/miniapps/precision_speed/candidates.rs`（配置解析、启动预检、删除告警）、对应回归用例与 `src/telemetry/mod.rs` 里随之失去调用方的测试捕获再导出。
- 数据库：`migration/src/m20261204_020000_precision_speed_download_source_kind.*`。
- 配置、OpenAPI 与文档：上列文件。
- 客户端可观察变化：`download.source` 的取值由 `tuna` / `apple` / `node` 变为 `direct` / `node`；`download.url` 在 `direct` 模式下是配置的地址。接口形状、查询参数、错误码、候选条数上限不变。
- 前端待办（另一个仓）：`src/platform/speed-test/candidate-dto-v1.ts` 的 `DOWNLOAD_SOURCE_KINDS` 必须同步改成 `direct` / `node`，否则新响应会被整批判为非法。
- 不做：不改 `node` 模式的 `?size=` 协议；不改 T120 统一的超时逻辑；不在代码里硬编码任何 CDN 域名或 URL。
