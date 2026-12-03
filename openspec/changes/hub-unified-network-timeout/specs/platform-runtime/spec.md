# Spec Delta

## MODIFIED Requirements

### Requirement: 平台只消费一份严格配置

普通 Loco start MUST 通过 settings.platform 解析应用键、UUID、微信 AppID、秘密引用和能力；禁止旧键、拼错键、重复声明及无效依赖。外部网络超时 MUST 只有一个来源：`server.middlewares.timeout_request.timeout`（`REQUEST_TIMEOUT_MS`，默认 30000 毫秒），MUST 存在且大于零；不得为单次外部调用、整条外部链或某个适配器另设配置键或常量。禁用应用 MUST 不读取秘密和创建出站依赖。

#### Scenario: 空态关闭

- **WHEN** 普通 start 使用空配置或完全停用的合法应用
- **THEN** 服务可启动，平台业务保持关闭

#### Scenario: 严格拒绝

- **WHEN** 普通 start 发现旧键、未知键、重复键或无效依赖
- **THEN** 进程失败，不暴露半装配状态，不在错误中输出配置值或秘密引用

#### Scenario: 缺失或为零的网络超时

- **WHEN** 配置缺少 `server.middlewares.timeout_request` 块，或其中的 `timeout` 为 `0`
- **THEN** 进程失败并说明请求总预算必须大于零；不发布任何运行态，也不退回任何内置默认值
