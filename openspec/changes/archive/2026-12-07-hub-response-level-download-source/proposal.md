# Proposal

> **已被取代**：`openspec/changes/hub-direct-download-source/` 把 `download_source` 的取值
> 从 `tuna` / `node` 改为按下载方式命名的 `direct` / `node`，并把 `mirror_url` 合并为
> `download_url`。本文是响应级 `download`（删除候选级 `downloadUrl`）、端点指纹不含下载地址、
> 成绩行记录下行来源这几项决策的来源，这些结论仍然成立；只有取值名与地址键名被取代。
> 本目录只作为当时判断的历史记录保留。

## Why

下行来源此前挂在每个候选上（`candidates[].downloadUrl`），既能按候选变化，也能在同一响应里混用。用户裁定（T114）把它提升到响应级：客户端本轮只拿到一个下载地址，镜像挂了这一轮就失败，运维改配置后下一轮恢复；不存在「优先 + 回退」两层，也不留旧的候选级字段。

同时，候选级下载端点让端点指纹覆盖下载地址：换镜像会让所有既有健康证据整体失效，而客户端量到的下行与 Hub 健康作业量到的下行本来就是两件事——健康作业用节点自己的 `/download` 证明节点下行可用。把下载源从候选契约里拿掉，才能让两件事各归各位。

## What Changes

- **BREAKING**：候选响应新增响应级 `download: { url, source }`，必有且不可为空；`source` 取 `tuna` 或 `node`，让客户端按它分派下行协议而不靠主机名猜测。删除候选级 `downloadUrl`，不留读取路径。候选端点只剩 `socketUrl` 与 `uploadUrl`，二者仍必须同主机同端口。
- `settings.products.precision_speed.candidates.download_source`：显式枚举 `tuna` / `node`，没有缺省值；启用 precision-speed 应用或配置了成绩部署却缺它即拒启。`tuna` 时 `mirror_url` 必填，必须是 `https` 绝对地址、必须有路径（裸 origin 或根路径不构成一次下载，前端 DTO 会整批拒绝）、不带 query 与 fragment。
- `node` 模式一条响应只下发 1 条候选：下行与上行必须落在同一节点，否则成绩按 `(nodeId, methodId)` 归档时会把一个节点的下行记到另一个节点名下。`tuna` 模式候选仍按目录顺序出满上限。
- 端点指纹去掉下载部分，`Endpoints::validated()` 不再校验下载端点；响应级 `download.url` 改为按应用的 `requestdomain` 证据核对，未登记时整条响应不可用（`503`）。
- 健康作业保持用节点 `/download` 生成 `DownloadEnd`，并在代码注释里写明它与客户端下行源可能不同。
- 成绩记录下行来源：`precision_speed_private_rounds` 追加可回退的 `download_source` 列（`tuna` / `node`，本变更之前的行留 `NULL`）；`methodId` 保持 `speedtest-cn-v3` 不升版，榜单仍只按下行速率排名。
- 同步 `config/configuration-reference.yaml`、`config/development.yaml`、`config/production.yaml`、`docs/api/README.md`、`docs/api/openapi.json`、`docs/wiki/precision-speed.md`、`docs/wiki/status.md` 与候选相关测试夹具。

## Capabilities

### Modified Capabilities

- precision-speed-testing：候选响应的下载源形状、部署配置开关、节点模式的候选条数上限、端点校验与指纹范围。

## Impact

影响候选响应正文、OpenAPI schema、配置预检、端点指纹（既有健康证据失效一次，等下一轮采集与健康测量重建）、成绩私有表结构与小程序仓 T115 的下载测量入口（本变更不改前端仓）。查询参数、配额、租约与「无合格节点即 `503`」语义不变；上传始终打节点，健康证据的下行仍是节点。
