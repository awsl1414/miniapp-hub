# speedtest.cn 节点来源：明文上游的 HTTPS 合法路径调研

观测日期 2026-12-02，Hub 基线 `dev@cb18b51`。只读脚本与原始样本在 [`fixtures/node-source-20261202/`](fixtures/node-source-20261202/README.md)。观测强度：每类参数 ≤10 轮、单次响应 ≤64 KiB、无写入、无压测。

本文严格区分**实测观察**（附样本文件）与**推断**（前端代码或平台文档，未经目标环境确认）。任务派发时给定的「全部 `https="0"`」前提经本次实测**不成立**，见第一节。

## 结论

1. **上游没有永久切明文，是请求参数把明文池取回来了。** `nodes-api.speedtest.cn` 用 `domainType=2` 时返回 `https="1"`、DNS 主机、`https/wss` 端点的节点；少 `domainType` 或给它 0/1 时返回 `https="0"`、IP 字面量、`http/ws` 的池。网页前端默认发的正是 `domainType=2`。Hub 现有采集参数集没有这个键。（§一，`out_param_isolation.json`、`out_domaintype_matrix.json`、`out_https_nodes.json`）
2. **存在可用的 HTTPS 节点来源，且就是现有上游。** `domainType=2&https=1&limitNodePage=1` 连续 3 轮稳定返回同一 15 条；其中 11 条通过默认信任库 TLS 握手（TLS 1.3、`*.speedtest.cn` 证书，默认链校验通过）并返回 `200 hello v3.5.5`，另 4 条 TLS 握手即 `UNEXPECTED_EOF`。节点形状（DNS `host:51090`、三条 `https`、`wss`、`ver=2`）与 `node.rs::exclusion` 的准入条件一致，无需改协议、无需降级。（§二，`out_https_tls.json`、`out_https_stability.json`）
3. **其他公开来源没有更好选项。** Ookla `speedtest.net/api/js/servers` 返回 28 条，HTTPS 0 条；社区表最新版本 35 条 HTTPS 里只有 4 条 `/hello` 正常，其中 1 条 ver=1（协议不兼容）；LibreSpeed 官方公开列表 23 个实例全部 HTTPS，但均为境外节点、协议与项目 ver=2 不兼容。（§三，`out_alt_sources.json`、`out_community_https.json`、`sample_librespeed_servers.json`）
4. **明文节点在微信侧没有生产豁免。** 微信官方文档只允许开发者工具与手机调试模式跳过校验，服务器域名必须 HTTPS/WSS、必须 ICP 备案、不能用 IP 字面量。Hub 代理测速在合规上可行，但项目规格明确 `Hub MUST NOT 代理`，且会把吞吐瓶颈搬到 Hub 出口，因此不作为方向。（§四）
5. **推荐方向：修采集参数，继续用 speedtest.cn 的 HTTPS 节点池。** 只需给现有 `PARAMETER_SETS` 增加 `domainType=2` 的 HTTPS 参数集。用户需提供的是微信 `request`/`socket` 栏目的域名配置授权与域名清单确认，不涉及新费用、备案或自建节点。（§六）

## 一、上游是明文还是切换开关

### 实测观察

`nodes-api.speedtest.cn` 对同一出口 IP（`14.153.60.66`）返回不同形态，唯一差别是参数。（`out_param_isolation.json`）

| 参数 | 条数 | `https` 标记 | `host` 形态 |
| --- | --- | --- | --- |
| 完整前端参数（含 `domainType=2`） | 13 | 全 `1` | 全 DNS |
| 完整参数 minus `domainType` | 13 | 全 `0` | 全 IP |
| 完整参数换微信 UA / 无 Referer / `m` Referer / `api` Referer | 13 | 全 `1` | 全 DNS |
| `only_domainType=2` | 14 | `0` 和 `1` 混合 | DNS + IP |
| `domainType=0` 或 `domainType=1` | 13 | 全 `0` | 全 IP |
| `only_https=1` | 13 | 全 `0` | 全 IP |
| `{}`（空参数） | 14 | 全 `0` | 全 IP |
| 完整参数 minus `https` | 14 | `0` 和 `1` 混合 | DNS + IP |

`domainType` 取值的进一步核对（`out_domaintype_matrix.json`）：

| 参数 | 条数 | `https` | `host` |
| --- | --- | --- | --- |
| `domainType=2` | 14 | `0`,`1` | DNS, IP |
| `domainType=2&https=1` | 13 | 全 `1` | 全 DNS |
| `domainType=2&https=1&limitNodePage=1` | 15 | 全 `1` | 全 DNS |
| `domainType=0&https=1` | 13 | 全 `0` | 全 IP |
| `domainType=1&https=1` | 13 | 全 `0` | 全 IP |
| `domainType=2&page=2` | 0 | — | — |

网页前端自己的请求参数（下载当前版本 `app.6743b55d1c82c0f7cab5.js` 与 `chunk/31`、`chunk/165` 后静态定位）：

```js
// chunk/31（测速页 getServerLists）
l.a.getNewNodesList({type:"multi",https:1,browser:1,domainType:2,use_cdn:1,short_sign:1})
// chunk/165（节点选择器，滚动加载）
var i={q:this.keyword,page:this.page,domainType:2,limitNodePage:1,use_cdn:1}
```

节点选择器把 `1!=+t.cros||1!=+t.https` 的条目渲染为「App 专享测速点」并禁用点击（`changeNode` 直接 `return`）。也就是说，网页端自身就只用 `https=1` 的节点，并把明文节点标成「仅 App 可用」，而不是把 HTTPS 节点下线。

`domainType=2&https=1&limitNodePage=1` 连续 3 次请求返回同一 15 个 ID（`out_https_stability.json`）。

纵向对照：本机只读调研仓 `/home/logan/Desktop/workspaces/test/speedtest-test` 在 2026-12-01 采到 16 条并集，其中 15 条 `https=1`、DNS 主机，1 条 `https=0` IP 字面量（`data/nodes_web.json`）。该仓 `scripts/nodes_client.py` 的默认参数正是 `{"type":"multi","https":1,"browser":1,"domainType":2,"use_cdn":1,"short_sign":1}`。也就是说 HTTPS 池至少从 2026-12-01 至今持续存在，本次 15 条与当时的 15 条 HTTPS 成员一致；不是产品近期切走的。

### 推断

- `domainType=2` 是「公共节点池」选择器；未传或传 0/1 时命中的是面向 App/客户端的默认明文池。这与前端只在网页路径里显式传 `domainType=2` 一致。
- 任务派发前提「`https=1` / `{"https":1}` 也返回 `https="0"`」成立的前提是不带 `domainType=2`。单独 `https=1` 实测确实全 `0`（见上表），但和 `domainType=2` 组合就返回 HTTPS 池——参数是联合生效的，不是 `https` 单参数失效。

### 未确定

- 是否所有出口 IP 都返回同一 HTTPS 池。本次只有一个出口（`14.153.60.66`），换省份出口是否分片未测。
- `domainType=2` 的 HTTPS 池是否对所有 `User-Agent`/`Referer` 都稳定返回。本次的 `out_api_probe.json` 已覆盖微信 UA、`m.speedtest.cn`/`api` Referer、无 Referer 等变体（均带 `domainType=2`），都返回 HTTPS 池；未覆盖的只有 `domainType` 缺省时各 UA 是否一律回明文池，`default_no_params` 已验证 Chrome UA 下确实回明文池。

## 二、现有上游的 HTTPS 节点实测

### 实测观察

取 `domainType=2&https=1&limitNodePage=1` 的完整响应（`out_https_nodes.json`），15 条记录字段示例：

```json
{"id":"429238","host":"node-58-49-35-34.speedtest.cn:51090","https":"1","ver":"2",
 "pingUrl":"https://node-58-49-35-34.speedtest.cn:51090/hello",
 "downloadUrl":"https://node-58-49-35-34.speedtest.cn:51090/download",
 "uploadUrl":"https://node-58-49-35-34.speedtest.cn:51090/upload",
 "websocketUrl":"wss://node-58-49-35-34.speedtest.cn:51090/ws",
 "current_version":"v3.5.5","operator":"电信","province":"湖北","city":"武汉"}
```

15 条的协议组合全部为 `https/https/https/wss`，端口全部 `51090`，`ver` 全部 `2`。

对 15 条逐节点做默认信任库 TLS 握手 + 一次 `GET /hello`（`node_tls_probe.py` → `out_https_tls.json`）：

| 结果 | 条数 | 说明 |
| --- | --- | --- |
| TLS 握手成功且 `/hello` 200 | 11 | 全部返回 `hello v3.5.5` |
| TLS 握手 `UNEXPECTED_EOF` | 4 | `429238`、`429244`、`433787`、`433798`，均为已知「服务无响应」节点 |

握手成功的 11 条证书一致：`CN=*.speedtest.cn`，签发者 `Global Digital Cybersecurity Authority Co., Ltd.`，到期 2027-02-11，TLS 1.3，默认信任库校验通过。

### 推断

- 这 11 条可直接进入现有目录：`node.rs` 要求 `https=="1"`、三条 `https` + 一条 `wss`、DNS 主机、同源同端口、`ver=="2"`，本批全部满足，不会落进 `PlaintextTransport`/`NonDnsHost`/`EndpointMismatch` 任一排除项。注意该文件同时注释「明文池不能进入目录，也不做协议降级」，本方向取的是池里的 HTTPS 成员，不触发这条排除。
- 4 条 TLS 失败与既有健康检查结论一致：本机调研仓 2026-12-01 的 `data/health_web.json` 记录的 TLS 失败 ID 同样是 `429238`、`429244`、`433787`、`433798`，摘要为 16 条中 12 健康、4 不健康。说明 HTTPS 池和明文池指向同一批节点，只是协议形态不同；4 条服务停摆是长期状态，不是本次 TLS 观测误差。

### 未确定

- 本机 DNS 走 Tailscale + fake-ip（解析结果为 `198.18.x`），TLS SNI 与 `/hello` 结论不受影响，但「节点真实 IP 是否等于 host 内嵌 IP」未在本机核实；需要时用干净 DNS 环境复核。
- 15 条之外的 HTTPS 池（如有）未覆盖：`page=2` 返回空，`q` 只在池内过滤。

## 三、其他 HTTPS 节点来源

### 实测观察

逐一发一次 GET（`out_alt_sources.json`）：

| 来源 | 结果 |
| --- | --- |
| `app-api.speedtest.cn/appVersion/*` | 200，只有 App 版本信息，无节点 |
| `api-v3.speedtest.cn/ip` | 200，返回出口归属，无节点 |
| `api-v3.speedtest.cn/speed/nearbySpeed` | 200，返回的是**用户测速成绩**（`download`/`upload`/`lat`/`lon`），不是节点 |
| `forge.speedtest.cn/api/v2/web/sponsor` | 404 |
| `b-api.speedtest.cn` | 200，返回 32 字节 hex 串，非节点列表 |
| `b.speedtest.cn`、`pro-m.speedtest.cn`、`m.speedtest.cn` | 200，SSR 页面，页面内无节点主机 |
| `pro-api.speedtest.cn` | 200，`{"code":0,"data":[],"msg":"ok"}`，空 |
| Ookla `speedtest.net/api/js/servers?engine=js&limit=100` | 200，28 条（27 香港 + 1 上海），`url` 全为 `http://...:8080/speedtest/upload.php`，**HTTPS 0 条** |
| 社区表 `speedtest.cn-CN-ID` `CN.csv`（`main@ee73bff`，SHA-256 `c563f6c3…`） | 57 行，35 行 `https=1`：19 行 ver=1、16 行 ver=2 |
| LibreSpeed `librespeed.org/backend-servers/servers.php` | 23 个实例，全部 HTTPS；无中国大陆实例；协议为 LibreSpeed，不是 ver=2 |

社区表 35 条 HTTPS 节点的 `/hello` 实测（`community_https_probe.py` → `out_community_https.json`）：

| 结果 | 条数 | 说明 |
| --- | --- | --- |
| `/hello` 返回 `hello v3.5.5`（ver=2） | 3 | `415123`、`429787`、`429788`；后两条同时在本轮网页 HTTPS 池里 |
| `/hello` 返回 `hello 2.11`（ver=1） | 1 | `412835`，Ookla 2.11 协议，与项目 ver=2 不兼容 |
| TLS `UNEXPECTED_EOF` | 30 | 与网页池同源的 ver=2 节点和一批 Ookla 节点均握手失败 |
| 证书过期 | 1 | `1986` `speedtest1.online.sh.cn:8080` |

（`UNEXPECTED_EOF` 30 条含与 ver=2 同源的节点；这部分在干净 DNS 下可能有不同结果，见「未确定」。）

### 推断

- 社区表对现有上游没有可用增量：35 条 HTTPS 里，ver=2 且 `/hello` 正常的只有 3 条，其中 2 条已在本轮网页池；唯一新增的 `415123` 属单点，不稳定。
- Ookla、LibreSpeed 与项目协议不同（Ookla 2.11、LibreSpeed `garbage.php/empty.php`），不是「换个来源」能直接接入的。
- `nearbySpeed` 是成绩而非节点，说明它不能作为节点来源（任务清单里列出但应排除）。

### 未确定

- 社区表部分节点可能因本机 fake-ip DNS 或地域原因握手失败，干净环境下的可达率未测；但这不改变「ver=1 协议不兼容」的结论。
- speedtest.cn 是否存在其他未公开、需鉴权的节点通道（如 App 内专有接口）未探索；按约束不绕鉴权。

## 四、明文节点在微信侧与 Hub 代理

### 官方文档（实测查阅）

微信《网络》文档要点：

- 「服务器域名只支持 HTTPS 和 WSS」；「小程序必须使用 HTTPS/WSS 发起网络请求」。
- 「域名必须经过 ICP 备案」；「域名不能使用 IP 地址（小程序的局域网 IP 除外）或 localhost」。
- 系统校验 HTTPS 证书：有效、受信、与域名一致、在有效期内、信任链完整；TLS 须 ≥1.2；iOS 不支持自签名证书。
- 端口：HTTPS 配置端口后只能请求该精确端口；未配置端口时 URL 也不能带端口（含默认 `:443`）。WSS 无需配端口，默认允许该域名下所有端口。
- 跳过校验只有一处：「在微信开发者工具中，可以临时开启『开发环境不校验请求域名、TLS 版本及 HTTPS 证书』选项」，且「在微信开发者工具中及手机开启调试模式时」才生效；域名配好后建议关闭。文档**没有**任何正式版/体验版/生产豁免。

### 实测观察

- 微信侧行为引用自既有调研 [`wechat-domain-monitoring-research.md`](wechat-domain-monitoring-research.md)（第 40–42 行），本次复核官方文档与原文一致。
- 本轮 HTTPS 节点全部满足「HTTPS + 备案域名 + 证书校验 + DNS 主机 + 显式端口 51090」，与微信要求不冲突；因此**根因上不需要走明文节点**。

### 推断：Hub 代理方案

- 合规可行：Hub 用 HTTPS 访问节点，再以 HTTPS 转发给小程序，微信只看 Hub 域名。
- 但与项目规格冲突：`spec.md`「手机实测后直连同一节点测速」明确 `Hub MUST NOT 代理`；`dispatch-plan.md` 也写明「不经 Hub 转发流量」。
- 工程代价：测速流量走 Hub 出口会把 Hub 带宽变成瓶颈，测得的不是用户真实链路；还要处理并发、限流、超时与合规审计，且与「客户端直连同一站」的协议设计（同站三次延迟 + 同主机上下行）不一致。
- 结论：不作为推荐方向；若上游将来彻底取消 HTTPS 池才需要重新评估。

### 未确定

- 微信对「节点域名与 Hub 域名同属一个 ICP 备案主体」是否有额外风控，文档未提；如需大量节点域名入栏，需按 AppID 实际配额核对（见既有调研的配额表）。

## 五、自建 HTTPS 测速节点（仅评估，不部署）

### 最小可行方案（按项目 ver=2 协议）

一个自建节点要能作为候选，需要提供：

| 项 | 要求 | 依据 |
| --- | --- | --- |
| 域名 | 已 ICP 备案的 DNS 主机，配置到节点的公网 IP | 微信文档「域名必须经过 ICP 备案」 |
| 证书 | 受信任 CA 签发、覆盖该域名、TLS ≥1.2（建议 1.3），不能自签名 | 微信文档证书校验；iOS 不支持自签名 |
| 端口 | HTTPS 显式端口（如 51090），微信 `request` 栏按「`https://host:51090`」精确配置 | 微信端口规则；本轮节点形态 |
| 协议 | `GET /hello` 返回 `hello`；`GET /download?size=N` 返回字节流；`POST /upload` 返回 `upload size:<N>`；`wss://…/ws` 文本回显 `PING` | [`ws-protocol-research.md`](ws-protocol-research.md) 实测契约 |
| 带宽 | 单次测速下载档 12.09375 MiB、上传档 3.09375 MiB，按并发用户数预留 | `dispatch-plan.md` 的档位 |

### 成本估算（量级，非报价）

- 域名：几十元/年；备案：免费但需主体资质与审核周期。
- 证书：Let's Encrypt 等免费 DV 证书可满足，需自动续期。
- 服务器与带宽：测速节点是**带宽密集型**，成本主要在出网带宽。50 Mbps 独享带宽的云主机大致每月数百元量级（推断，未询价）；并发越高越贵。这是自建方案的主要成本，也是相对「用现成节点」的劣势。
- 维护：节点程序需按项目协议实现或复用 speedtest.cn 兼容实现，并承担可用性、DDoS 与流量成本。

### 推断

- 自建适合作为「上游彻底消失」时的兜底，不是当前首选：需要用户提供备案主体、域名、服务器与持续带宽预算，且要自己实现 ver=2 协议端点。
- 任务约束要求不部署、不产生费用，本节只作决策材料，未做任何注册、备案、购买或部署。

## 六、推荐方向与需要用户决定的事项

### 推荐：修正采集参数，使用 speedtest.cn 的 HTTPS 节点池

理由：

- 唯一合规、零新增成本、与项目「客户端直连 + 不降级」约束一致的方向。
- 现有 `node.rs` 准入逻辑不需要改，15 条中 11 条实测可直接进目录，其余按现有健康检查剔除。
- 其他来源要么协议不兼容（Ookla、LibreSpeed），要么增量极小（社区表仅 1 条新增且不稳定）。

风险与配套：HTTPS 池与明文池共享节点，池内 4 条长期停摆、`/hello` 健康率约 11/15；实际可下发条数受微信 `request` 栏配额和逐节点健康约束。若上线后合格节点少于客户端发版要求的「至少两个不同地区或运营商」，需要按上文第 3 条补充出口抽样或放宽地区覆盖，不能为凑数把未达标的节点写进候选。

### 需要用户提供或决定

1. **确认采集参数变更。** 把 `PARAMETER_SETS` 从 `{}`/`limitNodePage=1`/`https=0` 改为包含 `domainType=2&https=1&limitNodePage=1`（以及必要时 `domainType=2` 取并集）。这是代码变更，不在本调研的只读范围，需另开变更与实现工位。
2. **微信域名清单确认。** 目标 AppID 的 `request` 栏需要 `https://node-*.speedtest.cn:51090` 形式的主机（按实际下发的节点逐个核对），`socket` 栏需要 `wss://node-*.speedtest.cn`。需有权限人核对配额与当前配置，并按既有 [域名监控调研](wechat-domain-monitoring-research.md) 的规则逐条登记。
3. **确认 HTTPS 池是否随出口/地区分片。** 本轮只有一个出口；若上线后候选过少，需要按省份出口抽样，这会产生网络观测成本，需用户同意强度。
4. **自建节点仅作兜底决策。** 若用户希望不完全依赖上游，需提供备案主体、域名、服务器与带宽预算；本轮不推进。

### 不需要用户提供

- 不需要新费用、不需要注册第三方账号、不需要备案新域名、不需要自建节点即可落地推荐方向。
- 上游节点是公开、免费、无需登录的，符合任务约束。

## 七、对既有文档与代码的影响

- `src/miniapps/precision_speed/catalog/web_job/source.rs` 的 `PARAMETER_SETS` 注释「`https=1` 反而少下发，不纳入」需要更新：`https=1` 单独用确实少下发，但与 `domainType=2` 组合会切换到 HTTPS 池。`tests.rs` 里「网页接口今天整池只下发明文节点」的合成假设也需随之修正。**本次未改代码**，仅记录。
- **T11 已按上一条落地**（2026-12-02）：`PARAMETER_SETS` 改为 `domainType=2&https=1` 与 `domainType=2&https=1&limitNodePage=1` 两集取并集，注释改记联合生效的实测结论；明文池参数已移除，因为同一节点 ID 在明文池与 HTTPS 池的端点不同，并集会把整批判为冲突身份。`tests.rs` 新增 `parameter_sets_request_the_https_pool` 与 `https_pool_is_accepted_and_plaintext_pool_is_excluded`，后者直接读本目录 `fixtures/node-source-20261202/out_https_nodes.json` 的 15 条样本。
- 既有 `docs/miniapps/precision-speed/` 下的文档没有直接写「上游只下发明文池」，其协议结论（ver=2 端点行为）不受本调研影响，无需更正；需要跟进的是上述代码注释与测试夹具。
- `openspec/changes/add-precision-speed-testing/specs/precision-speed-testing/spec.md` 中「不做协议降级」和「唯一国内来源 MUST 为 speedtest.cn 网页当前目录的节点」仍然成立，本方向不涉及降级，也不更换来源。

## 八、验证与复现

```sh
cd docs/miniapps/precision-speed/fixtures/node-source-20261202
# 参数隔离：哪个键切换 HTTPS 池
python3 -I param_isolation.py > out_param_isolation.json
python3 -I domaintype_matrix.py > out_domaintype_matrix.json
# 取 HTTPS 节点并核对 TLS + /hello
python3 -I fetch_https_nodes.py > out_https_nodes.json
python3 -I node_tls_probe.py < out_https_nodes.json > out_https_tls.json
# 其他来源
python3 -I alt_sources_probe.py > out_alt_sources.json
# 社区表（样本已固化）
python3 -I community_https_probe.py < sample_CN.csv > out_community_https.json
sha256sum -c SHA256SUMS
```

节点会下线或改变行为，复现结果不必与样本逐字节一致；参数开关与协议形态是稳定结论。

## 九、合规声明

- 只访问公开、无需登录的前端接口与公开节点列表；请求频率为逐个参数集一次，未压测、未批量扫描。
- 未绕过鉴权、验证码或限流；未写入任何上游；未对节点做带宽测量。
- 未注册账号、未备案域名、未产生费用、未部署任何服务。
