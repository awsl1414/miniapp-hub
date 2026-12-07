# Proposal

## Why

`GET /api/v1/apps/{app}/precision-speed/network-info/public-egress` 在真实链路
（`https://hub.llz.asia`）上恒返回 `503`。根因不是网络，也不是缺开关：`ingress` 默认
`unknown`，`source()` 直接返回 `None`，`read_at` 据此给出 `Unavailable`。

本轮实测把入口链路查清了：客户端 → openresty（`hub.llz.asia`）→ 远端 frps → 本机
frpc（`network_mode: host`，`localIP = "127.0.0.1"`）→ 本机 Hub。frp 两侧都没有
`proxyProtocolVersion`，Hub 收到的第一个字节就是 HTTP 请求行，**TCP 对端恒为
`127.0.0.1`**。openresty 会设置并覆盖 `X-Real-IP`、`REMOTE-HOST`，追加
`X-Forwarded-For`，但不认识本项目自用的 `X-Precision-Speed-Client-IP`，客户端自带的
同名头会原样透传到 Hub。

所以：`ingress: direct` 在真实链路上只能读到回环地址，恒为 `503`；`ingress: proxy`
需要入口先删除客户端传入的同名头再覆盖成核实地址，而 openresty 目前两条都没做。实测
打开 `proxy` 后，正常请求仍是 `503`，而任何公网客户端自报 `x-precision-speed-client-ip`
都会被当成真值返回——这既不能让自查可用，又引入了伪造面。

本变更记录「公网自查从恒 `503` 到可用」这一客户端可观察行为，以及它依赖的入口前置。
入口配置在远端 openresty，本机没有写入权限，因此变更保持未完成状态，代码与文档先行。

## What Changes

- 明确本项目的入口来源配置取值：`ingress: proxy` + `trusted_proxies: [127.0.0.1]`
  （实际直接对端的精确地址，不写网段），不采用 `direct`。
- 把入口必须落实的转发头写入文档：反代到 `127.0.0.1:5150` 的 location 内加
  `proxy_set_header X-Precision-Speed-Client-IP $remote_addr;`。
- 记录该配置带来的第二个客户端可观察变化：候选的 IP 归属提示随之可用
  （`use_ip_hint=true` 时按核实地址选地区）。
- 补充经公网域名的对照验证方法：正常请求与伪造同名头必须返回同一个真实地址。
- 不修改 `ingress.rs` 的信任模型：仍然只认 `trusted_proxies` 内对端提供的单个
  `X-Precision-Speed-Client-IP`，拒绝多个值，拒绝非公网地址。

## Capabilities

### Modified Capabilities

- `precision-speed-testing`: 公网自查在真实入口可用；可用性由入口转发头与
  `ingress`/`trusted_proxies` 共同决定，安全边界不变。

## Impact

- 配置：`config/development.yaml` 与 `config/production.yaml` 的
  `settings.products.precision_speed.candidates.{ingress,trusted_proxies}`；本机覆盖
  写在未跟踪的 `config/development.local.yaml`。
- 外部依赖：远端 openresty 的 `hub.llz.asia` server 块需要新增一行转发头，由运维或
  用户执行；本仓库无法完成。
- Hub 代码：无改动。`src/miniapps/precision_speed/ingress.rs` 的策略与用例保持不变。
- 客户端可观察变化：入口前置落实后，同一次请求由 `503` 变为
  `200 {"ipAddress":"<真实公网出口>"}`，且伪造同名头不生效；候选在 `use_ip_hint=true`
  时按核实地址匹配地区。未落实前行为不变（仍为 `503`）。
- OpenAPI 形状不变，`docs/api/openapi.json` 无需变更。
- 小程序仓无影响：前端只消费 `200`/`503`，不改动。
