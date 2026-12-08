# Proposal

> **已被取代**：`openspec/changes/hub-direct-download-source/` 把 `download_source` 的取值
> 从 `tuna` / `node` 改为 `direct` / `node`，并删除 `warn_mirror_risk` 与
> `precision_speed_mirror_download_source_enabled` 事件。模板默认 `node` 这一结论仍成立；
> 本文所述的 `tuna` 取值、`mirror_url` 键与启动告警已被取代。本目录只作为当时判断的历史记录保留。

## Why

下行来源目前由 `candidates.download_source` 二选一（`tuna` 镜像 / `node` 节点），仓库配置模板把它默认成 `tuna`。实测表明公共镜像站在微信小程序的真实请求条件下没有一家能稳定当测速靶。

实测条件：微信客户端自动附加 `Referer: https://servicewechat.com/<appid>/devtools/page-frame.html`（代码无法去除），`Range` 头由客户端发送。九个国内公共镜像站的结果：

| 站点 | 结果 |
| --- | --- |
| TUNA `mirrors.tuna.tsinghua.edu.cn` | `403`，按 `Referer` 封 `servicewechat.com`，页面明说「反复请求大文件」 |
| `mirrors.huaweicloud.com` | `418` CloudWAF，连发几段后封 IP |
| `repo.huaweicloud.com` | 前 2 段 `206`，第 3 段起 `403` |
| `mirrors.aliyun.com` | `302` 到 `iso-osm.mirrors.aliyuncs.com`，该主机已不可达 |
| `mirrors.nju.edu.cn` | `302` 循环，依赖 `bcheck` cookie，小程序带不上 |
| `mirrors.cloud.tencent.com` | `404` |
| `mirrors.ustc.edu.cn` / `mirrors.bfsu.edu.cn` / `mirrors.sjtug.sjtu.edu.cn` | 错误页或 `403` |

成因是成本模型：公共镜像站服务 `apt` 下载，带宽成本敏感；测速每轮拉几百 MB 对它们等于滥用，反爬（`Referer` 检查、频率限制、cookie 挑战）正好命中微信小程序的请求特征。这不是请求头写错，改不出来。

## What Changes

- 仓库配置模板的默认值从 `tuna` 改为 `node`：`config/development.yaml`、`config/production.yaml` 的 `PS_DOWNLOAD_SOURCE` 与 `.env.example`。
- 启用 `tuna` 时启动日志 MUST 打一条 warn：说明公共镜像站可能按 `Referer` 或频率封禁微信小程序流量、启用前须先用真实小程序验证。不拒绝启动——开关要能开，只是开了要留下证据。
- 保留镜像的代码路径与 `Range` 分段协议，保留 `DownloadPlan` 的 `tuna` / `node` 两个取值。两条路径是两种协议的各自实现（镜像走 `Range` 分段、节点走 `?size=`），都正确，等有可用公共镜像或自建源时改配置即可启用，不需要动代码。
- 同步 `config/configuration-reference.yaml`、`docs/wiki/precision-speed.md`、`docs/wiki/status.md`、`docs/api/README.md`，把「镜像优先 / 清华镜像」的表述改成「默认节点；镜像源当前无可用的公共站点，保留能力但默认关闭」，并记下实测封禁原因，避免后来者重复踩坑。
- 不改前端：客户端按 `download.source` 分派协议，两种源都可能出现，它已经处理。不改节点的 `?size=` 实现。

## Capabilities

### Modified Capabilities

- `precision-speed-testing`：下行来源的部署默认值、镜像源启用时的启动警告、镜像实现与配置键的保留要求。该需求的正文目前位于尚未归档的 `hub-response-level-download-source` 变更的规格增量中，两处对同一条需求的表述必须一致。

## Impact

- Hub 代码：`src/miniapps/precision_speed/candidates.rs`（启用镜像时的启动警告与其回归用例），`src/telemetry/mod.rs`（测试复用日志捕获）。
- 配置模板与文档：`config/development.yaml`、`config/production.yaml`、`config/configuration-reference.yaml`、`.env.example`、`docs/wiki/precision-speed.md`、`docs/wiki/status.md`、`docs/api/README.md`。
- 客户端可观察变化：仅默认值变化。默认部署的候选响应 `download.source` 由 `tuna` 变为 `node`，候选条数因此变为 1 条；接口形状、查询参数、错误码不变，OpenAPI 不变。
- 不做：不删镜像的 `Range` 实现，不改 `DownloadPlan` 枚举，不改前端按源分派的逻辑，不改节点的 `?size=` 实现，不引入「优先 + 回退」。
