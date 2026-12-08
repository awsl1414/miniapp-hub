# Spec Delta

## Purpose

公网自查与候选的 IP 归属提示共用一套入口来源判定。本拓扑下只有 `proxy` 模式能给出
客户端真实地址，而该模式还要求入口把核实过的地址写进专用头。归属提示本身的准入规则
已由[选站使用境内本地 IP 归属查询](../../../specs/precision-speed-testing/spec.md)
规定，本增量不重复定义。

## ADDED Requirements

### Requirement: 公网自查经真实入口可用

`GET /api/v1/apps/{app}/precision-speed/network-info/public-egress` 经公网入口
（openresty → frp → Hub）访问时 SHALL 返回 `200 {"ipAddress":"<客户端真实公网出口>"}`，
且返回地址 MUST 由入口核实后写入 `X-Precision-Speed-Client-IP`，MUST NOT 采用调用方
自报的地址。

Hub 的 TCP 对端在本拓扑下恒为 frpc 的回环连接，因此部署 MUST 使用
`ingress: proxy` 与 `trusted_proxies: [127.0.0.1]`；`trusted_proxies` MUST 只包含实际
直接对端的精确地址，MUST NOT 使用网段。入口 MUST 在转发前删除调用方传入的同名头并覆盖
为核实地址；入口未落实时部署 MUST 保持 `ingress: unknown`。

#### Scenario: 入口已落实转发头

- **WHEN** openresty 对 `/api/v1/apps/**` 设置了 `proxy_set_header X-Precision-Speed-Client-IP $remote_addr`，Hub 使用 `ingress: proxy` 且 `trusted_proxies` 含 `127.0.0.1`
- **THEN** 经 `https://hub.llz.asia` 的请求返回 `200`，`ipAddress` 等于该客户端真实公网出口，与 `curl -4 ifconfig.me` 一致

#### Scenario: 伪造来源头不生效

- **WHEN** 同一入口下调用方自带 `x-precision-speed-client-ip: 8.8.8.8`
- **THEN** 返回的 `ipAddress` 仍是入口核实的真实公网出口，不是 `8.8.8.8`；只有入口覆盖后的单个值被接受

#### Scenario: 入口未落实时保持闭锁

- **WHEN** 入口没有设置该头，而部署把 `ingress` 设为 `proxy`
- **THEN** 正常请求仍返回 `503 service_unavailable`，且调用方自带的同名头会被当成真值返回 `200`；这种情况 MUST 视为配置错误并回退 `ingress: unknown`，MUST NOT 作为可用状态交付

#### Scenario: 直连模式不适用于本拓扑

- **WHEN** 部署在 openresty + frp 链路上使用 `ingress: direct`
- **THEN** Hub 读到的对端是 `127.0.0.1`（回环，非公网），自查返回 `503`；MUST NOT 通过放宽公网地址判定来「修好」它
