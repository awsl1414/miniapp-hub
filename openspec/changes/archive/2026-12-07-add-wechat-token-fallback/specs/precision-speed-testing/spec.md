# Spec Delta

## MODIFIED Requirements

### Requirement: 目标 AppID 的实际入口及缺失事件

Hub MUST 用当前有效权威只读配置核对 requestdomain 的 Hub 和必要 HTTPS 控制、wsrequestdomain 的 WSS，精确完整主机及各栏端口规则。只在后台用的入口不进入微信栏。对连续确认缺失持久记录并独立有界通知，补齐后关闭事件；失败不伪装空或恢复，不回退手填白名单。双栏读取的凭证 SHALL 优先稳定端点，并在该 AppID 明确不支持稳定端点时回退普通端点；没有凭证缓存或两种方式都取不到凭证时才记为无凭证并跳过本轮。

#### Scenario: 显式 443 和双栏独立

- **WHEN** 仅 requestdomain 含省略端口的一项、必要控制使用显式 :443，且 wsrequestdomain 未配置 WSS
- **THEN** 两项均各自缺失，整节点不下发；权威补齐后仍需合格探针，不因通知成功放行。

#### Scenario: 权威空与查询失败

- **WHEN** 权威读取完整空栏，或超时且先前成功快照仍有效且无撤销
- **THEN** 前者立即过滤且记录确认缺失，后者不生成空栏/恢复/续期，仍仅在有效期限内使用上次证据。

#### Scenario: 稳定端点不可用但普通端点可用

- **WHEN** 目标 AppID 的稳定端点返回 `40125`，同一 AppID + AppSecret 的普通端点可换取凭证
- **THEN** 本轮用回退取得的凭证读取双栏并推进 domains 发布事实，不记为 `no_token`，也不写空栏。
