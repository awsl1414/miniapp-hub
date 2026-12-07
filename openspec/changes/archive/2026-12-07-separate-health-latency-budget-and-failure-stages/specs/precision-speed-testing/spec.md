# Spec Delta

## ADDED Requirements

### Requirement: 健康测量的延迟判据只覆盖 PING 往返

延迟段 MUST 把「连接 + TLS 握手 + WS 升级」与「PING 回显」分开计时。前一段 MUST 只受健康作业的 `settings.products.precision_speed.health.timeout_ms`（默认 4000ms）限制，MUST NOT 计入端点事实下发的选择预算 `selectionMaxMs`；只有 PING 回显往返 MUST 受 `selectionMaxMs` 限制。失败原因 MUST 按阶段给出稳定取值 `latency-tls`、`latency-upgrade`、`latency-accept`、`latency-echo`，MUST NOT 合并成单一原因。四段中任一段失败 MUST 仍按失败关闭删除该节点当前代的健康与计量证据。

#### Scenario: 握手慢但回显快

- **WHEN** 节点的 TLS 握手或 WS 升级耗时超过 `selectionMaxMs` 但未超 `timeout_ms`，且 PING 回显往返在 `selectionMaxMs` 内
- **THEN** 该节点判为通过，正常写入健康与计量证据，已有证据不被删除

#### Scenario: 回显超预算

- **WHEN** PING 回显往返超过 `selectionMaxMs`
- **THEN** 该节点判为失败，`reason` 为 `latency-echo`，删除同端点代次的旧健康与计量，不写健康

#### Scenario: 握手超时仍判失败

- **WHEN** 连接或 TLS 握手超过 `timeout_ms`
- **THEN** 该节点判为失败，`reason` 为 `latency-tls`，删除同端点代次的旧健康与计量

#### Scenario: 四段失败可区分

- **WHEN** 失败分别发生在 TLS 握手、HTTP 升级（响应不是 101 或升级超时）、`Sec-WebSocket-Accept` 校验、PING 回显不匹配或超时
- **THEN** `precision_speed_health_failed` 的 `reason` 分别为 `latency-tls`、`latency-upgrade`、`latency-accept`、`latency-echo`，日志足以区分节点停摆与链路慢
