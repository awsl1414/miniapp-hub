# Spec Delta

## Purpose

让客户端在一个请求内取回当前应用**实际装配**的能力与模块，不必用试错判断入口是否可用；这是「分组 = 门」对客户端可见的兑现方式。

## ADDED Requirements

### Requirement: 能力发现入口

平台 SHALL 提供 `GET /api/v1/apps/{app}/platform/capabilities`，归属分组 `platform-capabilities`，`x-gate` 为 `app_enabled`，`operationId` 为 `platform.capabilities.read`。该操作 MUST 匿名可用（`security: []`），MUST NOT 要求会话或游客凭据。

#### Scenario: 未登录客户端读取门状态

- **WHEN** 客户端不带任何认证头请求该路径
- **THEN** 返回 `200`，内容反映该应用当前装配结果，且不带需要认证的字段

#### Scenario: 应用未登记或已停用

- **WHEN** `{app}` 未登记或 `enabled: false`
- **THEN** 返回 `404 not_found`，与其他应用的错误形态一致，不区分「不存在」与「已停用」

### Requirement: 响应形状

响应 MUST 是 JSON 对象，必含 `app`（字符串）、`capabilities`（字符串数组）、`modules`（字符串数组）；`product` MUST 存在，未绑定产品时为 `null`。`capabilities` 的元素 MUST 是配置域名（如 `profile_privacy`、`phone_verification`、`profile_avatar`、`private_files`），`modules` 的元素 MUST 是 URL 第一段模块名（如 `platform`、`precision-speed`）。响应 MUST NOT 包含能力内容、密钥引用名、配置值或任何内部标识。

#### Scenario: 完整响应

- **WHEN** 应用绑定 `precision-speed` 且资料、手机号、头像、私有文件均已装配
- **THEN** 返回形如 `{"app":"precision-speed","product":"precision-speed","capabilities":["profile_privacy","phone_verification","profile_avatar","private_files"],"modules":["platform","precision-speed"]}`

#### Scenario: 未绑定产品

- **WHEN** 应用未声明 `product`
- **THEN** `product` 为 `null`，`modules` 不含任何产品模块，`capabilities` 只列平台域

#### Scenario: 敏感信息不出现

- **WHEN** 任一响应实例
- **THEN** 不含 `secret_env`、`claim_key_env`、`origin`、`version`、`purposes` 或数据库标识

### Requirement: 报告实际装配而非配置声明

`capabilities` MUST 只包含实际装配成功的域：显式 `enabled: false` 的域与因依赖缺失被跳过的域 MUST NOT 出现。判定 MUST 复用启动时的装配结果，MUST NOT 在请求期重新推导依赖。

#### Scenario: 依赖缺失的域不出现

- **WHEN** `phone` 因缺稳定票据被跳过，配置里仍是 `enabled: true`
- **THEN** `capabilities` 不含 `phone_verification`，且启动日志已有对应的 `capability_skipped`

#### Scenario: 显式关闭的域不出现

- **WHEN** `platform.profile.avatar.enabled: false`
- **THEN** `capabilities` 不含 `profile_avatar`，不记 `warn`

### Requirement: 发现入口自身不随域关闭而失效

该入口的门 MUST 只是应用登记启用。任一平台域或产品域被关闭时，该路径 MUST 仍返回 `200` 并反映关闭结果；MUST NOT 返回 `404`。

#### Scenario: 关闭全部可选域后仍可发现

- **WHEN** `profile.privacy`、`profile.phone`、`profile.avatar`、`files` 全部 `enabled: false`
- **THEN** 该路径返回 `200`，`capabilities` 为空或只含仍装配的域，`modules` 至少含 `platform`

### Requirement: 与设计文件计数一致

该操作 MUST 计入设计文件的路径与操作计数（当前 48 条路径、65 个操作、10 个分组）。`scripts/check-api-design.py` MUST 校验其分组、`x-gate`、`security` 与响应 schema 引用。

#### Scenario: 入口被误删

- **WHEN** 设计文件缺少该操作而生成物仍有，或反之
- **THEN** `make openapi-check` 以非零状态失败并指出该 `operationId`

#### Scenario: 目标态导出

- **WHEN** 运行 `make openapi-target`
- **THEN** 导出 `target/api/api-design.json` 且其中包含该操作，差异清单列出尚未实施的操作
