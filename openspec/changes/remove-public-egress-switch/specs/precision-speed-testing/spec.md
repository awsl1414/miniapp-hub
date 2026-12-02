# Spec Delta

## Purpose

公网自查是按应用提供的匿名查询：它的可用性只取决于部署能否确认本次连接的可信来源，不由独立开关表达。

## ADDED Requirements

### Requirement: 公网自查不设独立启用开关

`GET /api/v1/apps/{app}/precision-speed/network-info/public-egress` SHALL NOT 由 `settings.products.precision_speed.public_egress` 的独立启用开关控制。是否返回地址只由可信来源判定与按应用、按进程的请求限额决定；该配置段只接受正整数 `requests_per_minute`，写入其他键（含 `enabled`）MUST 被配置预检拒绝。

#### Scenario: 可信来源可用

- **WHEN** 直连对端或受信代理给出可确认的公网单播地址，且本次应用未超出自查限额
- **THEN** 返回 `200 {"ipAddress":"<规范化地址>"}` 并带 `Cache-Control: no-store`，不读取也不回显请求自带的地址字段

#### Scenario: 来源不可确认

- **WHEN** 入口模式为 `unknown`、对端不在 `trusted_proxies` 内、代理头缺失或给出非公网地址
- **THEN** 返回 `503 service_unavailable`，配额在此前已被消耗，不回落旧供应商或自报地址

#### Scenario: 超出自查限额

- **WHEN** 同一应用本次进程内请求已用尽 `requests_per_minute`
- **THEN** 返回 `429 too_many_requests` 并带正秒 `Retry-After`，不读取连接来源

#### Scenario: 写入已退役的开关

- **WHEN** 部署配置在 `settings.products.precision_speed.public_egress` 写入 `enabled`
- **THEN** 配置预检与启动均以「平台设置格式无效」失败，不静默忽略该键
