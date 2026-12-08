# 配置域设计（方案 D：域 = 模块，默认全开）

**状态：设计提案，待实施。** 本页定义配置模型；实现时按 OpenSpec 变更冻结。
配套 [API 作用域设计](api/api-scope-design.md)，两者域一一对应。

## 一、原则

1. **默认全开**：小程序 `enabled: true` 后，所有能力默认启用。
2. **显式关闭**：要关闭某项能力，写 `enabled: false`，不写就是开。
3. **缺依赖不拒启，显式告警**：依赖不满足时跳过该能力，并以 `warn` 级别日志打出「已启用但未装配」及原因。
4. **域 = API 模块**：配置的每个域对应 API 的一个模块或分组，读配置即可知道对客户端暴露什么。

## 二、配置树

```yaml
settings:
  platform:
    apps:
      - key: precision-speed
        id: 5de6475c-8754-4e20-a733-df397f4fedb0
        enabled: true
        product: precision-speed

        wechat:
          app_id: wx51890f0481353268
          secret_env: PRECISION_SPEED_WECHAT_SECRET
          stable_token: true
          callback:
            token_env: PRECISION_SPEED_CALLBACK_TOKEN
            encoding_aes_key_env: PRECISION_SPEED_CALLBACK_AES

        # 域 = API 模块。每个域一个 enabled，默认 true。
        platform:
          auth:
            enabled: true              # /platform/auth/**
          content_safety:
            enabled: true
            text:
              enabled: true            # /platform/content-safety 无客户端入口，内部使用
            media:
              enabled: true
              origin: https://hub.llz.asia   # 微信抓图回调源，仅 media 启用时需要
          customer_service:
            enabled: true              # 客服收件（内部），回复未实现
          profile:
            enabled: true              # /platform/profile/**
            privacy:
              enabled: true            # /platform/privacy/**
              version: notice-v1
              purposes:
                - id: nickname
                  description: 展示本人昵称
                  dataTypes: [nickname]
                - id: phone
                  description: 手机号绑定与展示
                  dataTypes: [phone]
                - id: avatar
                  description: 头像展示
                  dataTypes: [avatar]
            phone:
              enabled: true            # /platform/phone/**
              claim_key_env: PRECISION_SPEED_PHONE_CLAIM
              current_key_version: 1
              encryption_keys:
                - version: 1
                  key_env: PRECISION_SPEED_PHONE_KEY_1
            avatar:
              enabled: true            # /platform/avatar/**

        files:
          enabled: true                # /platform/files/**；需 platform.private_files.enabled
```

## 三、域的依赖关系

依赖不满足时**跳过并告警**，不拒启：

| 域 | 依赖 | 缺失时 |
| --- | --- | --- |
| `platform.auth` | 应用登记 + 微信 AppID/Secret | 跳过（应用等于不可用） |
| `platform.content_safety.text` | `wechat.stable_token` | 跳过，`warn` |
| `platform.content_safety.media` | `stable_token` + `callback` + `platform.private_files.enabled` + 合法 HTTPS origin | 跳过，`warn` |
| `platform.customer_service` | `wechat.callback` | 跳过，`warn` |
| `platform.profile.privacy` | 无（内容自足） | 不跳过 |
| `platform.profile.phone` | `stable_token` + `privacy.enabled` + 独立密钥引用 | 跳过，`warn` |
| `platform.profile.avatar` | `content_safety.media.enabled` + `privacy.enabled` | 跳过，`warn` |
| `files` | `platform.private_files.enabled` | 跳过，`warn` |

`files` 与 `platform.private_files.enabled` 是两层，不合并（W4 裁定，见[设计](../openspec/changes/rebuild-api-scopes-and-config-domains/design.md)决策 3）：
`apps[].files.enabled` 决定本应用是否暴露 `/platform/files/**`；`platform.private_files.enabled` 决定本部署是否备好独占私有存储。
后者还同时是图片审核的回源前提与封存回收任务的启动前提，所以它不能退化成应用级开关。
应用要开而部署没盘时按上表跳过并 `warn`（`missing_private_files`），不拒启。

`platform.profile.privacy` 的 `purposes` 数量仍受 phone/avatar 影响：声明用途必须精确覆盖启用中的能力。phone/avatar 因依赖缺失被跳过时，`purposes` 按**实际装配**的能力校验，不按配置声明的。

## 四、启动日志

装配过程逐域输出，便于调试：

```
info  platform  app_assembled           app=precision-speed domains=[auth,profile.privacy,profile.phone,profile.avatar,files]
warn  platform  capability_skipped      app=precision-speed domain=content_safety.text reason=missing_stable_token
warn  platform  capability_skipped      app=precision-speed domain=content_safety.media reason=missing_callback
warn  platform  capability_skipped      app=precision-speed domain=customer_service reason=missing_callback
```

规则：

- 每个成功装配的域记一条 `info`，聚合到 `app_assembled` 的 `domains` 字段。
- 每个因依赖缺失被跳过的域记一条 `warn`，`event=capability_skipped`，带 `domain` 与 `reason`。
- 显式 `enabled: false` 的域**不记 warn**，只在 `app_assembled` 里不出现，或用 `debug` 记一条 `capability_disabled`。
- 事件名用稳定 snake_case，原因用闭集枚举常量（`missing_stable_token`、`missing_callback`、`missing_private_files`、`invalid_origin`、`missing_secret`），不拼动态字符串。

## 五、与 API 分组的对应

| 配置域 | API 分组 | `x-gate` 符号 | 关闭时 |
| --- | --- | --- | --- |
| `platform.auth` | `platform-auth` | `app_enabled` | 404 |
| `platform.content_safety.*` | 无客户端入口 | —— | —— |
| `platform.customer_service` | 无客户端入口 | —— | —— |
| `platform.profile.privacy` | `platform-profile` | `profile_privacy` | 404 |
| `platform.profile.phone` | `platform-phone` | `phone_verification` | 404 |
| `platform.profile.avatar` | `platform-avatar` | `profile_avatar` | 404 |
| `platform.private_files.enabled` + `files` | `platform-files` | `private_files` | 404 |
| `product: precision-speed` | `precision-speed-candidates` | `product_precision_speed` | 404 |
| `product: precision-speed` + `community.enabled` | `precision-speed-community` | `community_enabled` | 404 |
| `product: precision-speed` + `results_deployment_env` | `precision-speed-results` | `results_deployment` | 503 |
| `product: miniprogram-demo` | `miniprogram-demo` | `product_miniprogram_demo` | 404 |
| 应用登记（无域开关） | `platform-capabilities` | `app_enabled` | 无（随应用存在） |

`x-gate` 是 `api-design.yaml` 里分组的固定标注，闭集只有上表出现的九个符号（`app_enabled` 由 `platform-auth` 与 `platform-capabilities` 两个分组共用）；新增分组必须同时新增一个门，不能只加 tag。

**一个域可能对应多个分组**（`platform.profile` 对应 profile/privacy 两个分组），但**一个分组只属于一个域**。这保证「看分组就知道开哪个配置」。`platform-auth` 与 `platform-capabilities` 共用 `app_enabled`：两者都应随应用存在而可用，但后者不因任何域的关闭而 404，否则客户端无法得知哪些域被关。

## 六、与现有配置的差异

| 现有 | 新 | 变化 |
| --- | --- | --- |
| `capabilities.text_safety: bool` | `platform.content_safety.text.enabled` | 移动 + 默认反转为 true |
| `capabilities.media_review: {origin}` | `platform.content_safety.media: {enabled, origin}` | 移动，加显式开关 |
| `capabilities.customer_service_inbox: bool` | `platform.customer_service.enabled` | 移动 + 反转 |
| `capabilities.profile_privacy: {version, purposes}` | `platform.profile.privacy: {enabled, version, purposes}` | 移动，加开关 |
| `capabilities.phone_verification: {...}` | `platform.profile.phone: {enabled, ...}` | 移动，加开关 |
| `capabilities.profile_avatar: bool` | `platform.profile.avatar.enabled` | 移动 + 反转 |
| `platform.private_files.enabled`（平台级） | 不变 | —— |
| `products.precision_speed.community.enabled` | 不变 | 已经是默认 true |

**不保留兼容**：旧 `capabilities` 键直接删除，写入旧键视为配置格式错误。

## 七、实施要点

1. `Capabilities` 结构体替换为 `PlatformDomains`，逐域嵌套；`Default` 实现返回「全开」。
2. 依赖校验从「缺则报错」改为「缺则跳过 + 记录」。
3. 装配结果从 `Vec<EnabledSettings>` 改为携带「每应用每域的装配结果」，供日志和运行时消费。
4. 新增 `LogDomain::PLATFORM` 事件：`app_assembled`、`capability_skipped`、`capability_disabled`。
5. 所有控制器的能力门判断改为读新结构。
6. 旧配置键写入时启动失败，错误信息列出新键路径。
