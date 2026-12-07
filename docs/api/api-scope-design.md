# API 作用域设计（提案）

**状态：已冻结目标态，待实施。** 契约以 [`api-design.yaml`](api-design.yaml) 为唯一真相源，由 OpenSpec 变更 `rebuild-api-scopes-and-config-domains` 冻结，实施批次见其 `tasks.md`。本页解释作用域的划分理由；路径、操作计数与 `operationId` 以设计文件为准。能力清单与实现状态见[平台能力路线图](../platform-capability-roadmap.md)。

## 一、模型：三条正交的轴

作用域不是一条轴，是三件事，必须分开表达：

| 轴 | 回答的问题 | 表达位置 | 例子 |
| --- | --- | --- | --- |
| **归属** | 这段资源属于谁 | URL 路径 | `/apps/{app}/precision-speed/...` |
| **门** | 什么配置决定它可用 | OpenAPI 分组 | `platform-phone` |
| **认证** | 调用者要证明什么 | 操作级 `security` | `sessionBearer` / `precisionGuest` |

**不变量：**

1. `{app}` 之后的第一段永远是**模块名**：保留名 `platform`，或已登记产品键。
2. 每个操作恰好属于一个模块、恰好属于一个分组。
3. 分组的粒度 = 门的粒度：同组内所有操作启停条件相同、失败形态相同。
4. `/me` 只作为模块或能力内的当前用户资源出现，不出现在应用根。
5. 已规划但未实现的能力**预留命名空间**，不因未实现而改结构。

三条轴正交意味着：URL 表达归属，不表达门；分组表达门，不表达归属。把两者混在一起（例如按交付批次切分组）会同时破坏两个不变量。

## 二、平台与小程序的关系

平台不是网关，不代理产品请求。三者同进程、同数据库、同 `{app}` 作用域：

| 通道 | 谁调用谁 | 走什么 |
| --- | --- | --- |
| 客户端 → 平台 | 小程序前端 → `/platform/**` | HTTP，与产品接口同一客户端 |
| 客户端 → 产品 | 小程序前端 → `/{product}/**` | HTTP |
| 产品 → 平台 | 产品控制器 → 平台模块 | 进程内函数调用，不经 HTTP |
| 平台 → 产品 | 无 | 平台不依赖任何具体产品 |

平台是「一组所有小程序都能用的接口 + 一组所有产品都能复用的代码」，不是挡在产品前面的中间层。

## 三、平台命名空间：按微信官方能力分类

微信小程序的服务端能力有明确分类。平台按这些分类组织，**不受当前实现进度约束**：已实现的进入契约，未实现的预留命名空间并记入路线图。

```
/api/v1/apps/{app}/platform/
  auth/              登录、会话、当前身份
  profile/           本人资料
  privacy/           隐私声明、同意、副本与擦除
  phone/             手机号绑定
  avatar/            本人头像
  files/             私有文件
  capabilities       能力发现（规划）
  payments/          微信支付（规划）
  subscriptions/     订阅消息（规划）
  customer-service/  客服回复（规划）
  feedback/          用户反馈（规划）
  logistics/         发货与物流（规划）
  complaints/        交易投诉（规划）
  ads/               广告（规划）
  risk-control/      安全风控（内部，规划）
  analytics/         数据分析（规划）
```

### 3.1 契约内（目标态）：平台操作

路径相对 `/api/v1/apps/{app}/platform`。分组 = 门；`operationId` 用点号命名空间，与 URL 模块和门一一对齐

| 分组 | 门（`x-gate`） | 操作 | 路径 | 方法 |
| --- | --- | --- | --- | --- |
| `platform-auth` | `app_enabled` | platform.auth.createSession | `/auth/sessions` | POST |
| | | platform.auth.readMe | `/auth/me` | GET |
| | | platform.auth.revokeSession | `/auth/sessions/current` | DELETE |
| `platform-profile` | `profile_privacy` | platform.privacy.readNotice | `/privacy/notice` | GET |
| | | platform.profile.read | `/profile` | GET |
| | | platform.profile.patch | `/profile` | PATCH |
| | | platform.privacy.listConsents | `/privacy/consents` | GET |
| | | platform.privacy.grantConsent | `/privacy/consents` | POST |
| | | platform.privacy.withdrawConsent | `/privacy/consents/{purpose}` | DELETE |
| | | platform.privacy.copyData | `/privacy/data` | GET |
| | | platform.privacy.eraseData | `/privacy/data` | DELETE |
| `platform-phone` | `phone_verification` | platform.phone.verify | `/phone/verifications` | POST |
| | | platform.phone.unlink | `/phone` | DELETE |
| `platform-avatar` | `profile_avatar` | platform.avatar.reserveUpload | `/avatar/uploads` | POST |
| | | platform.avatar.completeUpload | `/avatar/uploads/{uploadId}` | PUT |
| | | platform.avatar.read | `/avatar` | GET |
| | | platform.avatar.head | `/avatar` | HEAD |
| | | platform.avatar.delete | `/avatar` | DELETE |
| `platform-files` | `private_files` | platform.files.reserve | `/files` | POST |
| | | platform.files.upload | `/files/{uploadId}` | PUT |
| | | platform.files.uploadViaPost | `/files/{uploadId}` | POST |
| | | platform.files.read | `/files/{uploadId}` | GET |
| `platform-capabilities` | `app_enabled` | platform.capabilities.read | `/capabilities` | GET |

`platform-profile` 把资料与隐私合并为一组，因为两者共用 `profile_privacy` 一个门；URL 仍按资源分 `/profile` 与 `/privacy`。分组合并、URL 不合并，是「分组 = 门」而不是「分组 = 资源」的直接体现。

私有文件在目标态是「预留—上传—读取」三步，全部匿名访问：`uploadId` 既是对象标识，也是不可猜测的读权限。字节读写不转交通用签发令牌，也不暴露存储路径。`PUT` 与 `POST /files/{uploadId}` 是同一个实现的两个方法，`uploadViaPost` 只是让固定用 POST multipart 的小程序上传 API 也能提交；两者认证与错误面一致，不是两个能力。

### 3.2 规划中：预留命名空间

| 能力 | 预留前缀 | 客户端接口（规划） | 微信服务端 API |
| --- | --- | --- | --- |
| 微信支付 | `/platform/payments` | 下单、查单、退款、回调 | 微信支付 APIv3 |
| 订阅消息 | `/platform/subscriptions` | 发送一次性订阅、查询回执 | `subscribeMessage.send` |
| 客服回复 | `/platform/customer-service` | 回复、查询会话窗口 | 客服消息接口 |
| 用户反馈 | `/platform/feedback` | 提交、查询 | — |
| 发货与物流 | `/platform/logistics` | 录入发货、提醒确认收货 | `/wxa/sec/order/**` |
| 交易投诉 | `/platform/complaints` | 查询、回应、完成 | `/wxa/sec/order/**` |
| 广告 | `/platform/ads` | 广告位清单、结算数据 | `get_adunit_list` 等 |
| 安全风控 | `/platform/risk-control` | 无客户端 HTTP，仅内部调用 | 安全风控接口 |
| 数据分析 | `/platform/analytics` | 访问趋势、留存 | 数据分析接口 |

内容安全（文本与图片审核）**没有客户端 HTTP**：它是平台内部能力，由产品和平台在写入路径上调用微信接口，客户端不可直接送审或读取结论。它不出现在 `/platform` 命名空间，也不进入客户端册。

## 四、产品命名空间

产品键是 `product` 配置的合法值，也是 URL 第一段。

### 4.1 `precision-speed`

| 分组 | 门 | 操作数 | 路径前缀 |
| --- | --- | --- | --- |
| `precision-speed-candidates` | `product_precision_speed`（`product: precision-speed`） | 2 | `/precision-speed/candidates`、`/precision-speed/public-egress` |
| `precision-speed-community` | `community_enabled`（`product` + `community.enabled`） | 24 | `/precision-speed/community/**` |
| `precision-speed-results` | `results_deployment`（`product` + `results_deployment_env`） | 13 | `/precision-speed/me/results/**`、`/precision-speed/leaderboard`、`/precision-speed/comparisons`、`/precision-speed/guest-credentials` |

资源重构（语义修正）：

- `POST /posts/{postId}/submissions` → `POST /posts/{postId}/revisions`：创建的是帖子新版本。
- 配图：`POST /drafts/{draftId}/images` 预留、`PUT /drafts/{draftId}/images/{imageId}` 就绪、`DELETE /drafts/{draftId}/images/{imageId}` 取消。
- 头像：`POST /avatar/uploads` 创建、`PUT /avatar/uploads/{uploadId}` 完成。
- `POST /leaderboard/comparisons` → `POST /comparisons`：比较不创建榜单子资源。

### 4.2 `miniprogram-demo`

示例小程序，与真实产品同构，作为「新小程序接入」的参考实现。

| 分组 | 门 | 操作 | 路径 | 方法 |
| --- | --- | --- | --- | --- |
| `miniprogram-demo` | `product_miniprogram_demo`（`product: miniprogram-demo`） | list | `/miniprogram-demo/items` | GET |
| | | create | `/miniprogram-demo/items` | POST |
| | | show | `/miniprogram-demo/items/{itemId}` | GET |
| | | update | `/miniprogram-demo/items/{itemId}` | PATCH |
| | | destroy | `/miniprogram-demo/items/{itemId}` | DELETE |

## 五、认证矩阵

认证属于操作，不属于分组。

| 方案 | 使用范围 |
| --- | --- |
| `sessionBearer` | 平台全部需登录入口；产品的写入口与本人入口 |
| 可选会话 `[[], [sessionBearer]]` | 社区公开读（列表、详情、回复、话题、图票签发） |
| `precisionGuest` | 成绩本人读写（游客身份） |
| `precisionGuestClaim` + `sessionBearer` | 游客成绩认领 |
| `imageTicket` | 社区配图字节读取 |
| 匿名 `[]` | 会话创建、隐私声明、私有文件上传、候选、公网自查、游客凭证签发、榜单、比较、能力发现 |

## 六、能力发现（已进入契约，W2 交付）

`GET /platform/capabilities` 返回当前应用启用的能力清单：

```json
{
  "app": "precision-speed",
  "product": "precision-speed",
  "capabilities": ["profile_privacy", "phone_verification", "profile_avatar", "private_files"],
  "modules": ["platform", "precision-speed"]
}
```

这是作用域设计的关键补全：客户端不必靠试错判断某个入口是否可用。没有它，「分组 = 门」只是文档约定；有了它，客户端可以在启动时一次取回门状态，据此渲染入口。它与 `platform-auth` 共用应用启用门（`x-gate: app_enabled`），不额外增加开关；因依赖缺失被跳过的域不出现在返回清单里，所以响应描述的是**实际装配**结果，不是配置声明。

## 七、可机器校验的不变量

新作用域让下列规则写进 `scripts/check-api-design.py`，而不只靠评审：

1. 客户端路径匹配 `^/api/v1/apps/\{app\}/([a-z0-9-]+)(?:/|$)`（`PATH_PATTERN`）。
2. 第一段是 `platform` 或已登记产品键。
3. 每个操作恰好一个分组；每个分组在设计文件与生成物中各恰好一条门登记，两处取值相同。
4. 分组内所有操作的门相同。
5. 同一分组的失败形态相同（404 或 503）。
6. `/me` 不出现在 `{app}` 的直接子级。

## 八、实施边界

**要改：** 路径常量、`routes()` 注册、OpenAPI `path`/`tag`、设计文件、Bruno 集合、OpenSpec 规格、前端调用点、`demo-b` → `miniprogram-demo` 的全部对外命名。

**不改：** 错误信封 `{code,message,details}`、分页 `{items,nextCursor,asOfMs}`、幂等键语义、状态码集合、服务间回调册、`/api/v1` 前缀、`{app}` 的位置。

**分阶段：**

1. 建 OpenSpec 变更，冻结本页的路径与分组。
2. 平台下移 `/platform`，同步生成物与 Bruno。
3. 精准测速按模块重排，社区与配图改资源生命周期。
4. `demo-b` → `miniprogram-demo`，同步产品键与配置。
5. 补能力发现接口。
6. 前端按新路径更新，跑 `make openapi-check` 与受影响 Bruno 用例。

每一步可独立验收；第 2 步之后平台与产品的作用域规则即成立。
