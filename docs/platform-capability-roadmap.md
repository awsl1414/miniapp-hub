# 平台能力路线图

本页是平台通用能力的**单一状态来源**：每项能力标注实现状态、契约位置与解锁条件。
[API 作用域设计](api/api-scope-design.md)定义这些能力在 URL 与 OpenAPI 分组中的位置；
本页回答「它现在能不能用、还差什么」。两者必须同时更新。

目标态契约（模块化 URL、分组 = 门、配置域方案 D）已由 OpenSpec 变更
`rebuild-api-scopes-and-config-domains` 冻结，见 [`api-design.yaml`](api/api-design.yaml)。
下文第二节以后的状态描述的是 **HEAD 的实现**：路径与门名以设计文件为准，W2–W5 实施时逐批改回本页。

状态含义：

| 状态 | 含义 |
| --- | --- |
| **已实现** | 标准启动注册，有 OpenSpec 规格与验收证据，客户端可调用 |
| **已实现·需配置** | 代码已交付，域开关缺省开，但要写出声明内容或凑齐依赖才装配；未装配时入口 404 |
| **规划** | 已预留命名空间，无实现代码 |
| **内部** | 有实现但不提供客户端 HTTP，仅服务端内部调用 |

## 一、微信官方能力分类与平台映射

微信小程序的服务端能力按官方文档分为若干类。下表把每一类映射到平台命名空间和当前状态。

| 微信能力分类 | 平台命名空间 | 状态 | 说明 |
| --- | --- | --- | --- |
| 登录凭证校验 | `/platform/auth` | **已实现** | `code2Session` 换取会话，会话查询与撤销 |
| 用户信息 | `/platform/profile` | **已实现·需配置** | 本人昵称；需 `platform.profile.privacy` 的声明内容 |
| 隐私与行权 | `/platform/privacy` | **已实现·需配置** | 声明、同意、副本、擦除 |
| 手机号 | `/platform/phone` | **已实现·需配置** | 绑定、验证、解绑；需 `platform.profile.phone` |
| 头像 | `/platform/avatar` | **已实现·需配置** | 上传、异步审核、读取；需 `platform.profile.avatar` |
| 私有文件 | `/platform/files` | **已实现·需配置** | 暂存、净化、封存；需 `platform.private_files.enabled` 与本应用 `files.enabled` |
| 内容安全 | 无客户端入口 | **内部** | 文本审核、图片异步审核；产品和平台在写入路径调用 |
| 消息推送/回调 | `/webhooks/wechat/apps/{app}` | **已实现** | 服务间册，非客户端接口 |
| 客服消息 | `/platform/customer-service` | **规划** | 收件已实现（内部），回复未实现 |
| 订阅消息 | `/platform/subscriptions` | **规划** | 一次性订阅发送与回执 |
| 微信支付 | `/platform/payments` | **规划** | 下单、查单、退款、回调 |
| 发货与物流 | `/platform/logistics` | **规划** | 发货信息录入、确认收货提醒 |
| 交易投诉 | `/platform/complaints` | **规划** | 投诉查询、回应、完成 |
| 广告 | `/platform/ads` | **规划** | 广告位清单、结算数据 |
| 安全风控 | `/platform/risk-control` | **规划** | 恶意注册、营销作弊检测 |
| 数据分析 | `/platform/analytics` | **规划** | 访问趋势、留存 |
| 用户反馈 | `/platform/feedback` | **规划** | 反馈提交与同步 |

## 二、已实现能力详情

### 2.1 应用与会话

| 项 | 内容 |
| --- | --- |
| 客户端接口 | `POST /platform/auth/sessions`、`GET /platform/auth/me`、`DELETE /platform/auth/sessions/current` |
| 门 | 应用显式登记并 `enabled: true` |
| 规格 | [miniapp-sessions](../openspec/specs/miniapp-sessions/spec.md)、[platform-runtime](../openspec/specs/platform-runtime/spec.md) |
| 验收 | [统一装配验收](../openspec/changes/archive/2026-11-29-unify-platform-runtime/verification.md) |
| 依赖 | 微信 AppID 与 AppSecret |

### 2.2 资料与隐私

| 项 | 内容 |
| --- | --- |
| 客户端接口 | `GET /platform/privacy/notice`、`GET/PATCH /platform/profile`、`GET/POST /platform/privacy/consents`、`DELETE /platform/privacy/consents/{purpose}`、`GET/DELETE /platform/privacy/data` |
| 门 | `platform.profile.privacy`（需完整声明内容） |
| 规格 | [miniapp-profile-privacy](../openspec/specs/miniapp-profile-privacy/spec.md) |
| 依赖 | 非空昵称写入需文本审核（`platform.content_safety.text` + 稳定凭证） |

### 2.3 手机号

| 项 | 内容 |
| --- | --- |
| 客户端接口 | `POST /platform/phone/verifications`、`DELETE /platform/phone` |
| 门 | `platform.profile.phone`（需稳定凭证 + 隐私声明 + 独立加密密钥） |
| 规格 | [miniapp-phone-verification](../openspec/specs/miniapp-phone-verification/spec.md) |
| 限制 | 完整手机号只在有合法绑定的本人副本中返回 |

### 2.4 头像

| 项 | 内容 |
| --- | --- |
| 客户端接口 | `POST /platform/avatar/uploads`、`PUT /platform/avatar/uploads/{uploadId}`、`GET/HEAD/DELETE /platform/avatar` |
| 门 | `platform.profile.avatar`（依赖同应用图片审核 + 隐私声明） |
| 规格 | [miniapp-profile-privacy](../openspec/specs/miniapp-profile-privacy/spec.md) |
| 验收 | [头像验收](profile-avatar-verification.md) |

### 2.5 私有文件

| 项 | 内容 |
| --- | --- |
| 客户端接口 | `POST /platform/files`、`PUT`/`POST /platform/files/{uploadId}`、`GET /platform/files/{uploadId}` |
| 门 | `platform.private_files.enabled`（需独占私有 Local 根） |
| 规格 | [miniapp-private-files](../openspec/specs/miniapp-private-files/spec.md) |
| 验收 | [文件生命周期验收](private-file-lifecycle-verification.md) |
| 限制 | 204 仅表示暂存；无通用签发、完成、下载或列表 HTTP |

### 2.6 内容安全（内部）

| 项 | 内容 |
| --- | --- |
| 客户端接口 | 无 |
| 内部入口 | 文本审核（`msg_sec_check`）、图片异步审核（`media_check_async`）、内部取图路由 `/internal/wechat-media-review/` |
| 规格 | [miniapp-content-safety](../openspec/specs/miniapp-content-safety/spec.md) |
| 依赖 | 稳定凭证、安全回调 |

### 2.7 微信回调

| 项 | 内容 |
| --- | --- |
| 服务间接口 | `GET/POST /webhooks/wechat/apps/{app}` |
| 门 | 应用显式配置 `wechat.callback` |
| 规格 | [wechat-openapi-foundation](../openspec/specs/wechat-openapi-foundation/spec.md) |
| 限制 | 不使用 Bearer 或 JSON 错误信封；`text/plain success` |

### 2.8 能力发现

| 项 | 内容 |
| --- | --- |
| 客户端接口 | `GET /platform/capabilities` |
| 门 | 分组门 `app_enabled`（与 `platform-auth` 共用），操作匿名（`security: []`），不要求会话或游客凭据；任一平台域或产品域关闭时仍返回 `200`，不因域关闭而 `404` |
| 返回 | `app`、`product`（未声明产品为 `null`）、`capabilities`（实际装配的域：`profile_privacy`、`phone_verification`、`profile_avatar`、`private_files`）、`modules`（URL 第一段：`platform` 加产品键） |
| 规格 | [capability-discovery](../openspec/changes/rebuild-api-scopes-and-config-domains/specs/capability-discovery/spec.md)（该变更未归档，规格增量尚未并入 `openspec/specs/`） |
| 验收 | [缺依赖实例的装配与发现](../tests/bruno/test_capability_skipped.py)：真实进程同时核对启动日志与响应；[OpenAPI 形状断言](../tests/requests/openapi.rs) |
| 限制 | 只报告装配结果：显式 `enabled: false` 与因缺依赖被跳过的域都不出现，也不返回跳过原因——原因只在启动日志的 `capability_skipped`（warn）里。未登记、已停用与非标准装配统一 `404`，不区分「不存在」与「已停用」 |

## 三、规划能力

每项标注：预留命名空间、需要解决的硬门、依赖的微信能力。

### 3.1 微信支付

| 项 | 内容 |
| --- | --- |
| 预留 | `/platform/payments` |
| 规划接口 | 下单、查单、退款、退款查询、支付回调 |
| 硬门 | 商户号与 APIv3 证书交付；回调验签与幂等；金额与订单状态机 |
| 依赖 | 微信支付 APIv3 |
| 参考 | 项目已有 `wechatpay-payment-integration` 技能 |

### 3.2 订阅消息

| 项 | 内容 |
| --- | --- |
| 预留 | `/platform/subscriptions` |
| 规划接口 | 发送一次性订阅、查询回执 |
| 硬门 | 逐应用获批模板与类目；发送资格；未知结果不补发 |
| 依赖 | R4 可信执行（同应用出站授权） |
| 现状 | [订阅进展](../openspec/changes/archive/2026-11-29-add-miniapp-customer-text-inbox/proposal.md) |

### 3.3 客服回复

| 项 | 内容 |
| --- | --- |
| 预留 | `/platform/customer-service` |
| 现状 | 收件已实现（内部），回复未实现 |
| 硬门 | R4 可信操作者与独立回复权限；会话窗口与额度 |
| 现状文档 | [客服与反馈进展](../openspec/changes/archive/2026-11-29-add-miniapp-customer-text-inbox/proposal.md) |

### 3.4 用户反馈

| 项 | 内容 |
| --- | --- |
| 预留 | `/platform/feedback` |
| 现状 | `src/platform/feedback/` 只有 `.gitkeep` |
| 硬门 | R4 三向分权；分页同步、受控查询、留存清理 |
| 限制 | 无公开 HTTP，仅内部同步 |

### 3.5 发货与物流

| 项 | 内容 |
| --- | --- |
| 预留 | `/platform/logistics` |
| 规划接口 | 发货信息录入、确认收货提醒 |
| 依赖 | 微信 `/wxa/sec/order/**` |
| 触发条件 | 小程序有实物交易时 |

### 3.6 交易投诉

| 项 | 内容 |
| --- | --- |
| 预留 | `/platform/complaints` |
| 规划接口 | 投诉列表、详情、回应、补充凭证、完成、申诉 |
| 依赖 | 微信交易保障接口 |
| 触发条件 | 小程序有交易时 |

### 3.7 广告

| 项 | 内容 |
| --- | --- |
| 预留 | `/platform/ads` |
| 规划接口 | 广告位清单、结算数据 |
| 依赖 | 微信广告数据接口 |
| 触发条件 | 小程序开通流量主时 |

### 3.8 安全风控

| 项 | 内容 |
| --- | --- |
| 预留 | `/platform/risk-control` |
| 客户端接口 | 无 |
| 用途 | 恶意注册、营销作弊检测，在写入路径内部调用 |

### 3.9 数据分析

| 项 | 内容 |
| --- | --- |
| 预留 | `/platform/analytics` |
| 规划接口 | 访问趋势、留存 |
| 依赖 | 微信数据分析接口 |
| 触发条件 | 需要在小程序内展示运营数据时 |

## 四、产品路线图

产品能力的路线图由各自文档维护，本页只登记入口：

| 产品 | 文档 |
| --- | --- |
| Precision Speed | [需求与迁移路线](miniapps/precision-speed/README.md) |
| miniprogram-demo | 示例小程序（规划，尚未建页） |

## 五、维护规则

1. **能力状态变化时同步两处**：本页的状态表与 [API 作用域设计](api/api-scope-design.md) 的命名空间表。
2. **新增能力先在本页登记规划**，再在 `api-design.yaml` 预留命名空间，最后实现。
3. **已实现能力必须链接 OpenSpec 规格**；没有规格的实现不算已实现。
4. 本页不记录实施过程、提交 SHA 或调试细节，只记录状态、门与依赖。
