# Proposal

> **已被取代**：`openspec/changes/hub-direct-download-source/` 把下行来源改为按下载方式命名，
> `download_source` 只剩 `direct` 与 `node`。本文所述的 `apple` 取值、`apple_mirror_url`
> 与 `PS_APPLE_MIRROR_URL`、`MirrorSource`，以及 `warn_mirror_risk` 与
> `precision_speed_mirror_download_source_enabled` 事件均已删除；两条地址键合并为
> `download_url`。Apple CDN 的实测数据作为「直链可达」的历史证据留在
> `docs/wiki/precision-speed.md` 的「历史调研」小节。本目录只作为当时判断的历史记录保留。

## Why

下行来源目前只有 `tuna`（镜像）与 `node`（节点）两个值；`tuna` 因公共镜像站按 `Referer` 或频率封禁微信小程序流量而默认关闭，实际能用的只有节点。节点测量把下行记在节点自己的出口上，与「客户端到固定 CDN 的下行带宽」不是同一个量，所以需要一个稳定可用的第三方下行源。

Apple 公开固件 CDN（`updates.cdn-apple.com`）上的 IPSW 是静态大文件，客户端可用与镜像相同的 `Range` 分段读。2026-12-04 按微信 DevTools 抓包的真实请求头实测：

| 测试 | 结果 |
| --- | --- |
| 微信 `Referer` + `Range` 1KB | `206`，不按 `Referer` 封禁 |
| 域名解析 | 16 个国内边缘 IP 全部可达 |
| 连续 60 秒单连接 | 915.5 MB / 15.26 MB/s，无 `429`、无断流 |
| 10 个连续 8MB 分段（不 sleep） | 全部 `206`，41–70 MB/s，无节流 |
| 单连接逐个打 14 个边缘 | 中位 27.4 MB/s（13.2–40.8） |
| 4 并发同一边缘 | 合计 7.5 MB/s（互相抢占） |
| 4 并发不同边缘 | 合计 38.2 MB/s |

结论：与 TUNA 不同，它不会因为微信特征被拒；现有实现只用一条连接，不受并发抢占影响。

## What Changes

- `DownloadPlan` 的取值从 `tuna` / `node` 变为 `tuna` / `node` / `apple`。`apple` 与 `tuna` MUST 走同一个 `Mirror` 分支——协议相同（`Range` 分段、只接受 `206`），MUST NOT 新增第二套测量逻辑，MUST NOT 写成「apple 走镜像但是 if 分支」的双路径。
- `DownloadChannel` 增加 `Apple`；`candidate_limit()` 中 `apple` 与 `tuna` 同为 `MAX_PUBLISHED_CANDIDATES`（6）。
- 新增环境变量 `PS_APPLE_MIRROR_URL` 与配置键 `candidates.apple_mirror_url`，模板默认值为上面实测可用的一条 IPSW。`PS_DOWNLOAD_SOURCE` 的合法取值扩展为 `tuna` / `node` / `apple`，默认值仍是 `node`。
- 启动预检：选 `apple` 时对地址的要求与 `tuna` 完全相同（https、必须有路径、不带 query 与 fragment），两者 MUST 走同一个校验函数。
- 启动警告：`warn_mirror_risk` 只为 `tuna` 触发。Apple 实测不按 `Referer` 封，没有需要运维先验证的运行期风险；固件 URL 随 Apple 发版失效属于配置维护，漏改会直接表现为测速失败，不需要每次启动都刷一条 warn。
- 数据库：新增迁移把 `precision_speed_private_rounds.download_source` 的 CHECK 从 `('tuna','node')` 放宽到 `('tuna','node','apple')`，可回退。
- 文档与规格：`docs/wiki/precision-speed.md`、`docs/api/README.md`、`docs/wiki/status.md`、`config/configuration-reference.yaml` 与 OpenAPI 同步。

## Capabilities

### Modified Capabilities

- `precision-speed-testing`：下行来源的取值集合、Apple 源与 TUNA 共用镜像协议与地址校验、启动警告只覆盖 `tuna`、成绩行 `download_source` 接受 `apple`。该需求的正文目前位于尚未归档的 `hub-response-level-download-source` 与 `hub-download-source-default-node` 两个变更的规格增量中，三处对同一条需求的表述必须一致。

## Impact

- Hub 代码：`src/miniapps/precision_speed/catalog/publication_gate.rs`（`DownloadChannel`、`MirrorSource`、`DownloadPlan`）、`src/miniapps/precision_speed/candidates.rs`（配置解析与启动警告）、对应回归用例。
- 数据库：`migration/src/m20261204_010000_precision_speed_apple_download_source.*`，放宽 `download_source` 的 CHECK 取值。
- 配置模板与文档：`config/development.yaml`、`config/production.yaml`、`config/configuration-reference.yaml`、`.env.example`、`docs/wiki/precision-speed.md`、`docs/wiki/status.md`、`docs/api/README.md`、`docs/api/openapi.json`。
- 客户端可观察变化：`download.source` 多一个取值 `apple`；`download.url` 在 `apple` 模式下是配置的 IPSW 地址。接口形状、查询参数、错误码、候选条数上限不变。
- 前端待办（另一个仓）：`src/platform/speed-test/candidate-dto-v1.ts` 的 `DOWNLOAD_SOURCE_KINDS` 需要加上 `apple`，否则整批候选 DTO 会被判为非法。本轮只改 Hub。
- 不做：不改 32MB 段长（实测 8MB 分段更快但会显著增加请求数，是否调小由后续真机复测决定）；不改多连接；不把 Apple URL 硬编码进代码。
