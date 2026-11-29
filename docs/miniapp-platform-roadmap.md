# 微信小程序通用能力实施规划

首期交付自有小程序直连微信的应用识别、登录、当前身份查询和会话撤销。用两个合成应用、三个身份和独立 PostgreSQL 验证应用间及应用内的身份隔离。Precision Speed 是当前唯一登记在代码中的小程序，个人测速历史可作为首个消费平台能力的业务切片，按独立 OpenSpec 推进。[后端架构](architecture.md)

## 当前基线

分析基于 `dev` 的 `7f780ae`。现有运行探针、统一错误响应、请求 ID 和业务日志可复用。微信适配和业务迁移待建立。`scaffold-miniapp-platform` 的任务已完成，当前仍为活跃变更，可单独归档并同步 `platform-runtime`。现有 Rulesync 改动及小程序客户端均在本规划的改动范围之外。[脚手架设计](../openspec/changes/scaffold-miniapp-platform/design.md)

## 首期交付范围

- **应用识别**。区分客户端使用的应用键、内部应用 ID 和微信 `AppID`。服务端按已知应用选择密钥引用，未知或停用应用拒绝交换。会话、用户查询和后续后台任务以服务端解析出的应用为准。真机接入时，在对应小程序配置 API 的 HTTPS 通信域名。[网络配置](https://developers.weixin.qq.com/miniprogram/dev/framework/ability/network.html)
- **登录与会话**。客户端提交 `wx.login` 的一次性 `code`，后端以对应应用凭据调用 `code2Session`。使用 `(内部应用 ID, OpenID)` 确定用户，签发应用内可过期、可撤销的会话。首期采用服务端存摘要的不透明令牌作为设计起点。登录、当前身份查询和撤销的路由、响应、时效与错误行为在 OpenSpec 中定稿。网络结果不确定时让客户端获取新 `code`。首期只持久化业务所需的标识，日志和追踪排除登录码、密钥、令牌、OpenID 和完整上游请求 URL。[小程序登录](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/login.html) · [登录凭证校验](https://developers.weixin.qq.com/miniprogram/dev/server/API/user-login/api_code2session.html)
- **身份隔离**。同一应用用新有效码反复登录时保持同一个用户，数据库约束覆盖并发首次登录。会话绑定应用及应用内用户。微信 `UnionID` 仅在同一微信开放平台账号内用于身份关联，在出现跨应用账号需求时再设计合并与授权规则。`code2Session` 直接使用应用凭据，稳定 `access_token` 缓存随第一个依赖它的接口接入。[UnionID 机制](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/union-id.html) · [稳定版调用凭据](https://developers.weixin.qq.com/miniprogram/dev/server/API/mp-access-token/api_getstableaccesstoken.html)
- **可观测性**。首期候选版本覆盖登录请求的 OpenTelemetry、PostgreSQL 和微信调用子 span，关联已有 `x-request-id` 与 `trace_id`，并验证 Collector 不可用时请求及本地日志可用。[链路追踪规划](architecture.md#链路追踪)

## 实施批次与派发边界

每个实现 Worker 交付一个可独立验收的提交。先完成契约，随后从同一基线并行派发持久化和微信适配。两项各自验收、依次合入并通过检查后，路由 Worker 从合并后的基线开始。链路追踪从路由变更合入后的基线开始。后续阶段均以已验收的提交为输入。

| 批次 | 前置输入 | 允许改动 | 验收证据 |
| --- | --- | --- | --- |
| 1. OpenSpec 与接口契约 | 当前基线与本规划 | `openspec/changes/add-miniapp-sessions/` | 中文提案、设计、规格和任务通过严格校验。定稿应用配置、持久化与微信适配接口、会话生命周期、多端行为、限流、超时、脱敏及失败映射。 |
| 2. 应用归属与持久化 | 批次 1 的契约，独立测试 PostgreSQL | `migration/src/`、`src/models/`、`src/platform/applications/`、`tests/models/` | 空库可迁移；同应用 OpenID 唯一，跨应用允许相同 OpenID 文本；拒绝跨应用的会话归属；验证并发去重、撤销、过期和写入失败的原子性。 |
| 3. 微信协议适配 | 批次 1 的契约，与批次 2 并行 | `src/integrations/wechat/`，有必要时由本批次独占 `Cargo.toml`、`Cargo.lock` | 本地 HTTP 替身验证各应用使用各自配置，覆盖有效码、不可重用的码、畸形响应、限流和超时。测试替身由测试注入，生产请求无法改写上游地址或切换到替身。 |
| 4. 会话接口与 OpenAPI | 批次 2、3 已合入，测试数据库和微信替身可用 | `src/app.rs`、平台控制器和认证模块、相关 DTO 与注册点、应用环境配置、请求测试和 `docs/api/openapi.json` | 登录、当前身份、撤销的请求测试通过；运行路由与 OpenAPI 方法和路径一致。覆盖会话跨应用拒绝、同应用用户区分、停用、失败无副作用和现有探针回归。 |
| 5. 链路追踪与整体验收 | 批次 4 已合入，受控 OTLP 接收端可用 | `src/telemetry/`、请求日志中间件、涉及的数据库与微信调用观测点、配置、追踪测试及架构文档 | 用同一请求 ID 找到服务端及依赖 span；验证依赖超时定位和 Collector 停机降级。完成工作区检查，记录候选提交与已验证范围。 |
| 6. 真实小程序联调 | 批次 5 的候选提交，已授权测试应用及环境 | 验收记录。部署、域名配置或客户端变动由对应负责人单独安排 | 真机走通获取新码、登录、查询身份、撤销、再次访问被拒。仅一套真实小程序时记录单应用联调和本地双应用隔离证据；有两套授权应用才验真机双向拒绝。 |

派发时把表中的模块落实为具体文件白名单。其余路径只读，尤其是 Rulesync、其他批次的迁移及注册点、客户端和生产配置。允许本地 Git、OpenSpec、Cargo/Loco 和独立测试环境工具；真实微信调用仅用于已授权的联调。生成器若涉及其他批次的文件，先交协调者调整归属，再从新基线继续。OpenAPI、迁移注册、共享模块和依赖锁由对应批次串行更新。

### 首期隔离验收

测试应用 A 包含用户甲、乙，测试应用 B 包含用户丙。替身给甲与丙返回相同的 OpenID 文本，数据库中仍应有三个身份。A、B 的会话双向跨应用访问与撤销均被拒；甲退出后，乙和丙的会话仍可用。甲用不同有效码并发登录时，仍只产生一个应用内用户。兑换失败时，数据库没有新用户或会话残留。

工作区门槛为 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`、`cargo test --workspace --locked` 和 `openspec validate --all --strict --no-interactive`。接口行为变更同时补齐并运行对应 Bruno 用例。实现验证后按实际交付范围同步主规格并归档。真机联调需要目标 AppID 的测试权限、通过秘密渠道配置的凭据、可访问的 HTTPS 测试环境和合规域名配置。

Precision Speed 若采用个人历史切片，单独定义记录来源、单位、重试、留存和客户端兼容。按会话主体创建、列表及读取，额外验证跨应用或同应用他人的记录 ID、列表和分页总数均无法泄露。排行榜及公开资料按各自需求定义发布规则。[业务模块归属](architecture.md#代码归属)

## 第二批通用能力

从[总体派发方案](../openspec/changes/add-wechat-openapi-foundation/dispatch-plan.md)进入实施。规划合入后，A1 先准备微信普通稳定凭证；共享认证与启动装配等现任 B1a 交接。A1 合入后可准备 A2 统一回调、私有文件、文本审核、反馈列表和订阅发送；媒体等回调和文件，资料按需组合审核与存储，反馈附件复用净化，订阅回执和程序客服接唯一回调。每批从最新已合入基线串行接线，先用隔离 PostgreSQL 和回环替身验收，真实启用另按应用签收。现行社区规划的交接条件也在该方案中记录。

- [微信底座](../openspec/changes/add-wechat-openapi-foundation/proposal.md) · [私有文件与内容安全](../openspec/changes/add-miniapp-private-content/proposal.md) · [资料与隐私](../openspec/changes/add-miniapp-profile-privacy/proposal.md) · [一次性订阅](../openspec/changes/add-miniapp-subscriptions/proposal.md) · [反馈与客服](../openspec/changes/add-miniapp-support/proposal.md)

| 触发场景 | 可复用的交付范围 | 接入条件与验收 |
| --- | --- | --- |
| 开放接口首次需要应用级凭证 | 稳定 `access_token` 获取、按应用缓存、刷新和失效恢复 | 验证不同应用的凭证隔离、并发获取及错误处理。按调用语义处理超时、失效和重试。[稳定版调用凭据](https://developers.weixin.qq.com/miniprogram/dev/server/API/mp-access-token/api_getstableaccesstoken.html) |
| 处理个人信息或业务确需手机号 | 资料、隐私要求和手机号授权兑换 | 按应用核对隐私指引、主体和授权。拒绝授权、过期或账号不匹配时不写入。验证访问、保留和删除范围。[隐私协议](https://developers.weixin.qq.com/miniprogram/dev/framework/user-privacy/PrivacyAuthorize.html) · [手机号接口](https://developers.weixin.qq.com/miniprogram/dev/server/API/user-info/phone-number/api_getphonenumber.html) |
| 头像、附件或公开用户内容 | 文件授权、文本审核、媒体异步审核 | 文本可同步审核。异步媒体接应用验签回调并关联 `trace_id`，验证待审内容无法公开及重复回调幂等。[文本审核](https://developers.weixin.qq.com/miniprogram/dev/server/API/sec-center/sec-check/api_msgseccheck.html) · [媒体审核](https://developers.weixin.qq.com/miniprogram/dev/server/API/sec-center/sec-check/api_mediacheckasync.html) |
| 用户订阅某项服务提醒，或首个微信事件需要入站 | 订阅模板、授权、发送记录；按事件实现入站验签、解密、归属校验及去重 | 按应用验证模板、收件人、授权和失败处理。订阅下发可独立接入，事件同步按需要建立入站能力。[订阅消息](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/subscribe-message.html) · [消息推送](https://developers.weixin.qq.com/miniprogram/dev/framework/server-ability/message-push.html) |
| 统一运营需要同步后台反馈或处理客服消息 | 反馈同步、附件、运营权限；按场景接收与发送客服消息 | 验证运营账号权限、分页去重、联系方式最小化和应用间隔离。[反馈接口](https://developers.weixin.qq.com/miniprogram/dev/server/API/operation/api_getfeedback.html) · [客服消息](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/customer-message/customer-message.html) |

## 待后续立项

| 触发场景 | 可复用的交付范围 | 接入条件与验收 |
| --- | --- | --- |
| 需要跨域账户注销、全量副本或法定保留 | 应用内账户生命周期、各业务域数据处置及备份/恢复 | 产品及合规责任人确定账户与会话终止、重注册、逐域清单、案件/财务保全和处理期限，再验防并发复活。第二批的本人资料擦除只覆盖资料隐私域，不是账户注销。 |
| 线下物料、邀请或站外渠道 | 小程序码生成、`scene` 解析和按场景启用 URL Link | 核对主体和发布版本。验证跳入目标应用与页面，落地资源继续按用户权限读取。[小程序码](https://developers.weixin.qq.com/miniprogram/dev/server/API/qrcode-link/qr-code/api_getunlimitedqrcode.html) · [URL Link](https://developers.weixin.qq.com/miniprogram/dev/server/API/qrcode-link/url-link/api_generateurllink.html) |
| 开始收费 | 商品定性后选择普通小程序支付或虚拟支付，共用各自的交易、退款、核验和对账流程 | 核对商户、AppID、商品及主体资格。验证重复通知和主动查单只触发一次履约，退款和账务可复核。普通支付通知、虚拟支付事件各按对应协议实现。[普通支付](https://pay.wechatpay.cn/doc/v3/merchant/4012791911) · [虚拟支付](https://developers.weixin.qq.com/miniprogram/dev/server/API/VirtualPayment/) |
| 外部商家授权代运营或代收款 | 开放平台第三方授权及代登录；有代收款需求时独立规划微信支付服务商能力 | 按授权应用和权限集隔离微信令牌，支付按服务商及特约商户隔离。验收授权、撤销和无权限拒绝。[开放平台授权](https://developers.weixin.qq.com/doc/oplatform/Third-party_Platforms/2.0/getting_started/how_to_read.html) · [支付服务商开发指引](https://pay.wechatpay.cn/doc/v3/partner/4012069859) |
| 同一主体的小程序需要关联账号 | 按微信开放平台账号作用域关联 `UnionID` | 核对各 AppID 的开放平台绑定，定义账号关联、冲突和解除规则，验证应用数据访问仍受各自授权范围约束。[UnionID 机制](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/union-id.html) |

每项能力出现实际场景后，先核实目标 AppID 的主体、类目、权限和额度，再将契约、验收条件及路径白名单写入独立的 OpenSpec 变更。共享注册点排入串行合入批次。
