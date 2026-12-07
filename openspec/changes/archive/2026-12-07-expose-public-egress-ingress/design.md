# Design

## 上下文：实测到的链路

2026-12-03 在本机实测（`dev@3d92e51`，Hub 监听 `0.0.0.0:5150`）：

| 跳 | 实体 | 关键事实 |
|---|---|---|
| 客户端 | 本机 curl | 公网出口 IPv4 `14.153.60.66` |
| → openresty | `hub.llz.asia` = `222.186.56.98`，`server: openresty` | 设 `X-Real-IP`、`REMOTE-HOST`（覆盖）、`X-Forwarded-For`（追加）、`X-Forwarded-Proto`、`X-Forwarded-Port`；**不设** `X-Precision-Speed-Client-IP` 但原样透传客户端值 |
| → frps | 远端，TCP 代理 `remotePort 5150` | 无 `proxyProtocolVersion` |
| → frpc | 本机容器，`network_mode: host`，`localIP 127.0.0.1` | 每连接新建到 `localPort 5150` 的连接；未启用 `transport.poolCount` |
| → Hub | `0.0.0.0:5150` | TCP 对端恒为 `127.0.0.1`；首字节是 `GET /api/v1/apps`，没有 PROXY 头 |

## 决策一：用 `proxy` + 精确对端，不用 `direct`

`direct` 用 TCP 对端作来源。真实链路上对端是 frpc 的回环连接 `127.0.0.1`，被公网地址
判定拒绝，恒 `503`。要让它可用，得让 Hub 直接看到客户端地址，只有两条路：frp 打开
PROXY protocol（还需 Hub 解析，本仓没有该实现），或让 openresty 终止代理。都不属于
配置改动，且 PROXY protocol 也只能传到 openresty 的地址，仍拿不到客户端。因此选
`proxy`。

`trusted_proxies` 填 `127.0.0.1` 而不是网段：Hub 只凭「TCP 对端是否在列表里」决定要
不要读来源头。写成网段会把同网段任何主机当代理，那台主机上的进程就能自报地址。本机
对端就是 frpc 的回环连接，一个精确地址足够。Hub 监听 `0.0.0.0`，局域网访问者的对端是
局域网地址，不在列表内，不会被当成受信来源，符合
[入站来源](../../../docs/miniapps/precision-speed/ingress.md)的「禁止不可信调用者从
受信地址直接访问 Hub」。

## 决策二：不用 `X-Real-IP` 或 `X-Forwarded-For` 代替专用头

实测 openresty 覆盖 `X-Real-IP`、追加 `X-Forwarded-For`，所以这两个头在当前部署下
**确实**能给出不可伪造的客户端地址（伪造的 `9.9.9.9` 被丢弃，真实值在 `X-Forwarded-For`
末位）。理论上改 `ingress.rs` 读 `X-Real-IP` 就能不碰远端、当场可用。

仍然不这么做，理由：

- 专用头的语义是「这一跳核实过的来源」，与通用转发头的「路径上某一跳写了什么」不是
  同一件事。`X-Real-IP` 是否被覆盖完全取决于入口那一条 `proxy_set_header`，Hub 侧
  无法验证；换一台入口或改一行配置，安全性就静默改变，而 Hub 看不到差别。
- `X-Forwarded-For` 是可追加列表，取首元素还是末元素取决于链上有几跳，正是现有设计
  刻意排除它的原因。
- 一个概念只在一处表达：来源头只保留 `X-Precision-Speed-Client-IP` 一个，不为同一件
  事引入第二个可接受头。

代价是需要远端改一行。远端是用户自己的机器，这一行由用户或运维执行，比在 Hub 里长期
维护两套来源头更简单。

## 决策三：入口没落实前不打开 `proxy`

打开 `proxy` 而不落实入口头，实测结果是：正常请求 `503`（没有头），而客户端自带的
`x-precision-speed-client-ip` 被原样透传、被当成真值返回 `200`。也就是「既不可用、
又可伪造」。因此配置只在入口就绪后打开；在此之前保持 `unknown`。

## 已否掉的替代方案

- 让 frpc 发 PROXY protocol：只解决「frps 到 Hub」这一段，得到的是 openresty 的地址，
  不是客户端地址；且 Hub 没有 PROXY 解析，属于新功能。
- 只放宽 `public()` 接受回环地址：等于把「本机任意进程」当客户端，且返回的是
  `127.0.0.1` 而不是用户要的公网出口，答案本身就是错的。
- 在 Hub 里回退到「调用方自报地址」：违反既有约束，用户明确要求不能被伪造头改写。
