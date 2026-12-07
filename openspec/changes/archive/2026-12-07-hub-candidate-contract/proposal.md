# Proposal

## Why

前端的节点下行测量确认拿不到读数（真机抓包 + 源码双向证实）。修好前端后，`node` 模式下 Hub 只下发 **1** 条候选，选错即整轮失败，前端已有的「并发探测多条选最优」能力完全用不上。这是当前测速可用性的第一瓶颈。

三件事叠在一起造成这个瓶颈：

1. **候选级 `downloadUrl` 被取消，改成了响应级单一地址。** 当时拒绝候选级的理由是「下载与上传必须同一节点，否则榜单会把甲节点的下行记在乙节点名下」。这个理由在「候选自带自己节点的 `/download`」下不成立：候选 X 的下载地址就是节点 X 的 `/download`，不存在张冠李戴。同一份契约里，响应级地址与候选级地址是两种建模，前者必然逼出「一条响应只能有一条候选」。
2. **候选顺序与地理位置无关。** 采集层用 `BTreeMap<[u8; 32], Member>` 收口，候选顺序是端点指纹哈希序；读侧再按目录顺序截断前 6 条。用户查询带的 `RegionHint`（XDB 双栈查出的省市与运营商）被读侧形参直接丢弃，网页接口返回的节点 `lat`/`lon` 也被丢掉。
3. **健康检查是二元的，且 TTL 等于轮换周期。** 任一阶段失败即删证据，读侧「无证据 → 不下发」。研究仓实测 118 条里 95 条 unhealthy，其中 89 条是 `active=2` 省网白名单节点：Hub 从单一出口测出来的「不可达」，对本地用户可能完全可用。同时 `health.max_nodes: 6`、`ttl_ms: 30 分钟`、排程 `:02`/`:32` 让任意时刻只有约 6 条节点有新鲜证据，且每 30 分钟整体换一次。

用户裁定：speedtest 优化全做，做彻底，禁止兼容。不做过渡分支，不留旧路径。

## What Changes

- **BREAKING**：候选重新带 `downloadUrl`。`node` 模式下**每条**候选必带该字段（该节点自己的 `/download`）；`direct` 模式下候选 MUST NOT 带该字段。响应级 `download` 在 `node` 模式下只有 `source`、没有 `url`；`direct` 模式下 `url` 必填。两种方式各只有一条路径，不引入「候选有就用候选、没有就用响应级」的回退。
- `node` 模式的候选上限从 1 改为 `MAX_PUBLISHED_CANDIDATES`（6），与 `direct` 一致。成绩仍按 `(nodeId, methodId)` 归档：候选级地址让下行与上行永远属于同一节点。
- 采集层保留节点 `lat`/`lon`（网页接口返回字符串坐标），MUST NOT 保存接口同一行的 `distance`——那是服务端相对它看到的请求来源算的，对具体用户无意义。坐标成对使用：任一缺失或越界就整对丢弃，只是少一项加分，不影响准入。
- `RegionHint` 接线：`candidates` 里已经算出的省市与运营商进同一读视图，读侧按运营商、地域、距离、新鲜度与健康档位打分后截断，排序稳定（同分按候选 ID 字典序）。
- 健康检查从二元改为三档：`healthy` / `degraded`（保留、降权）/ `dead`（删证据、留退场标记、永不进候选）。硬失败（DNS/TCP/TLS、写前自检不过）与「连续 3 轮只到降档」判 `dead`；业务段失败判 `degraded`，因为 Hub 单一出口测不到不等于用户用不了。
- 健康证据落库字段改为区分档位：`HealthRecord` 带 `completed_at_ms`、`failure_streak` 与 `evidence: {tier, …}`，`binding` 从 `Completion` 上移到 `Health`（降档证据没有本轮测量，但仍需同一套归属校验）。
- 健康作业每轮按 4 路有界并发测量（单节点最长可耗三个超时，`max_nodes` 提到 16 后串行一轮会超过 30 分钟排程周期）。
- `health.max_nodes` 默认 6 → 16；`health.ttl_ms` 默认 30 分钟 → 60 分钟，允许范围上界 30 分钟 → 2 小时。约束是「TTL ≥ 2 × 覆盖周期」。
- 同步 `config/development.yaml`、`config/production.yaml`、`config/configuration-reference.yaml`、`docs/api/README.md`、`docs/api/openapi.json`（候选与 `DownloadSource` schema）、`docs/wiki/precision-speed.md`、`docs/wiki/status.md`、`docs/miniapps/precision-speed/catalog.md` 与候选相关测试夹具。

## 不冲突的既有裁定

`openspec/changes/per-batch-download-source` 的「直链挂本轮就是失败、客户端不做回退」不冲突：那条说的是不要有「候选有就用候选、没有就用批次级」的双路径。改造后 `node` 模式只有一条路（候选自带），`direct` 模式只有一条路（响应级），仍然没有回退分支。

不动 `download_source` 的 `direct`/`node` 二选一语义，不动 `SPEEDTEST_CN_V3_METHOD_ID`（令牌描述测量方法，下载源不进令牌），不动成绩归档口径。

## Impact

影响候选响应正文、OpenAPI schema、健康证据落库形状与健康作业并发模型。既有健康证据会因为 `HealthRecord` 字段变化在解码时被当成无证据，等下一轮健康测量重建（不迁移旧评估：项目未发版，不留兼容读取路径）。微信 `requestdomain` 仍是逐条登记、不支持通配符，候选池 = 目录 ∩ 微信白名单，白名单是运营决策，不由代码推导。

前端仓 `precision-speed` 的候选 DTO 需要同步改成「候选 `downloadUrl` 在 `source: node` 时必填、在 `direct` 时禁止；响应级 `download.url` 在 `node` 时允许缺失」——那是另一仓的本次交付，本变更新增的 OpenAPI 与文档是它的依据。
