# Spec Delta

## Purpose

把平台能力的配置模型从「逐项默认关闭」改为「域 = 模块、默认全开、显式关闭」，并规定依赖不满足时的降级、可观测事件与旧键拒绝行为。

## ADDED Requirements

### Requirement: 每域一个开关且默认开启

`settings.platform.apps[].platform` MUST 按域提供 `enabled`：`auth`、`content_safety`、`customer_service`、`profile.privacy`、`profile.phone`、`profile.avatar`，另有 `files` 域。每个域的 `enabled` 缺省 MUST 为 `true`；应用 `enabled: true` 时 MUST NOT 要求逐项声明才能启用某项能力。域的 `enabled` 与域内容（`version`、`purposes`、`origin`、密钥引用）MUST 分开表达，内容错误按内容错误报告。

#### Scenario: 新应用只写最小登记

- **WHEN** 部署方登记一个应用，只给出 `key`、`id`、`enabled: true`、`wechat.app_id`、`wechat.secret_env`
- **THEN** 各域按其依赖结果装配或跳过；不因缺少显式 `enabled: true` 而关闭任何域

#### Scenario: 域内容写错

- **WHEN** `platform.profile.privacy.version` 为空，或 `purposes` 的 `id` 未覆盖 `nickname`
- **THEN** 启动失败并指出该内容字段；错误 MUST NOT 表述为「该域未启用」

### Requirement: 显式关闭即不装配

某域写 `enabled: false` 时，该域对应的 API 分组 MUST 不注册，请求返回 `404 not_found`，MUST NOT 返回 `503`。显式关闭 MUST NOT 被记为警告；MUST 以 `debug` 记一条 `capability_disabled`。

#### Scenario: 关闭手机号

- **WHEN** `platform.profile.phone.enabled: false`
- **THEN** `POST /platform/phone/verifications` 与 `DELETE /platform/phone` 返回 `404`，启动日志无 `warn`，出现一条 `capability_disabled` 且 `domain=platform.profile.phone`

### Requirement: 依赖缺失时跳过并告警，不拒启

域已启用但依赖不满足时，系统 MUST 跳过该域并继续启动，MUST 以 `warn` 记 `capability_skipped`，携带 `app_id`、`domain` 与闭集 `reason`。可接受的 `reason` MUST 限定为 `missing_stable_token`、`missing_callback`、`missing_private_files`、`invalid_origin`、`missing_secret`。

#### Scenario: 缺少稳定票据

- **WHEN** `platform.content_safety.text.enabled` 为 `true` 而 `wechat.stable_token` 未启用
- **THEN** 进程正常启动，文本审核不装配，记 `capability_skipped` 且 `reason=missing_stable_token`；使用该审核的写入接口按既有语义失败关闭

#### Scenario: 图片审核依赖链不完整

- **WHEN** `platform.content_safety.media.enabled` 为 `true`，但缺安全回调、缺 `platform.private_files.enabled`，或 `origin` 不是合法 HTTPS 域名
- **THEN** 跳过图片审核并记 `capability_skipped`，`reason` 分别为 `missing_callback`、`missing_private_files`、`invalid_origin`；依赖它的头像域随之跳过

#### Scenario: 私有文件存储未就绪

- **WHEN** `files.enabled` 为 `true` 而 `platform.private_files.enabled` 为 `false`
- **THEN** 跳过 `files` 域并记 `capability_skipped`，`reason=missing_private_files`；MUST NOT 拒绝启动

### Requirement: 只在配置本身有错时拒启

启动失败 MUST 只用于无法解释或互相矛盾的配置：未知键、旧键、非法取值、重复应用、停用应用声明启用中的能力、`purposes` 与实际装配能力不匹配。依赖缺失 MUST NOT 导致启动失败。

#### Scenario: 停用应用声明子能力

- **WHEN** 应用 `enabled: false` 且其下某域显式 `enabled: true` 或包含启用内容
- **THEN** 启动失败并列出冲突的键路径

#### Scenario: 用途数量按实际装配校验

- **WHEN** `phone` 因依赖缺失被跳过，而 `purposes` 仍声明了 `phone`
- **THEN** 校验按实际装配的能力判断，`purposes` 覆盖装配中能力的用途即可；MUST NOT 因声明了未装配域而拒启

### Requirement: 装配结果可观测

每个应用装配完成后 MUST 记一条 `info` 的 `app_assembled`，`domains` 字段 MUST 列出实际装配的域（不含被跳过与显式关闭的域）。所有事件 MUST 走带 `LogDomain::PLATFORM` 的日志宏，事件名 MUST 为稳定英文 snake_case，MUST NOT 插值可变数据。

#### Scenario: 一次含跳过的装配

- **WHEN** 某应用启用全开，但缺稳定票据与安全回调
- **THEN** 出现一条 `app_assembled`，其 `domains` 不含 `content_safety.text`、`content_safety.media`、`customer_service`；并出现对应的 `capability_skipped` 警告

### Requirement: 旧 capabilities 键拒启且无兼容映射

`settings.platform.apps[].capabilities` MUST 被视为未知键，写入即启动失败。系统 MUST NOT 提供旧键到新键的隐式映射、双读或兼容开关。

#### Scenario: 部署方沿用旧配置

- **WHEN** 配置文件仍包含 `capabilities: {text_safety: true}`
- **THEN** 启动失败，错误信息包含 `capabilities`，不产生运行中的半装配状态

### Requirement: 旧键错误指向新键路径

旧的拒启错误 MUST 逐项列出对应新键路径，供部署方一次性迁移：`capabilities.text_safety` → `platform.content_safety.text.enabled`，`capabilities.media_review` → `platform.content_safety.media`，`capabilities.customer_service_inbox` → `platform.customer_service.enabled`，`capabilities.profile_privacy` → `platform.profile.privacy`，`capabilities.phone_verification` → `platform.profile.phone`，`capabilities.profile_avatar` → `platform.profile.avatar.enabled`。

#### Scenario: 多个旧键同时出现

- **WHEN** 配置同时写了 `capabilities.profile_privacy` 与 `capabilities.profile_avatar`
- **THEN** 错误信息同时给出两个新键路径，而不是在修正第一个后再次拒启

### Requirement: 域与 API 分组对应

每个配置域 MUST 对应设计文件中一个或多个分组，每个分组 MUST 只属于一个域。新增分组 MUST 同时新增一个门；新增域 MUST 同时登记其分组。对应关系以 [`platform-configuration-domains.md`](../../../../docs/platform-configuration-domains.md) 的分组表为准。

#### Scenario: 关闭资料隐私域

- **WHEN** `platform.profile.privacy.enabled: false`
- **THEN** `platform-profile` 分组下全部操作（资料读改、隐私声明、同意、副本与擦除）统一返回 `404`，不影响 `platform-auth` 与会话
