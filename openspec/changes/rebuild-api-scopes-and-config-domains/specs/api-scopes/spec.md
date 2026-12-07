# Spec Delta

## Purpose

冻结小程序客户端 API 的作用域模型：URL 表达归属、OpenAPI 分组表达启停门、操作级 `security` 表达认证。契约本体以 [`api-design.yaml`](../../../../docs/api/api-design.yaml) 为唯一真相源，本规格只规定可校验的结构不变量与退役行为。

## ADDED Requirements

### Requirement: URL 第一段必须是模块名

所有客户端路径 MUST 匹配 `^/api/v1/apps/\{app\}/(platform|[a-z0-9-]+)(/|$)`，`{app}` 之后的第一段 MUST 是保留名 `platform` 或已登记产品键。模块名 MUST NOT 由能力、交付批次或资源类型命名。

#### Scenario: 平台与产品各自落位

- **WHEN** 请求 `POST /api/v1/apps/{app}/platform/auth/sessions` 或 `GET /api/v1/apps/{app}/precision-speed/candidates`
- **THEN** 第一段分别是保留名 `platform` 与已登记产品键 `precision-speed`，客户端无需查配置即可判断归属

#### Scenario: 未登记模块名

- **WHEN** 路径第一段既不是 `platform` 也不是已登记产品键
- **THEN** 设计核对报告该分组未登记并失败；运行期该路径不存在，返回 `404 not_found`

### Requirement: `/me` 不得出现在应用根

当前用户资源 MUST 只作为模块内的路径段出现，例如 `/platform/auth/me`、`/platform/profile`、`/precision-speed/me/results`。`/api/v1/apps/{app}/me` 及其子路径 MUST NOT 注册。

#### Scenario: 应用根下的旧身份路径

- **WHEN** 客户端请求 `GET /api/v1/apps/{app}/me`
- **THEN** 返回 `404 not_found`，不重定向到 `/platform/auth/me`，不保留别名

#### Scenario: 模块内的当前用户资源

- **WHEN** 客户端请求 `GET /api/v1/apps/{app}/platform/auth/me`
- **THEN** 返回同一应用会话对应的本人身份，认证要求由该操作的 `security` 单独声明

### Requirement: 分组与门一一对应

每个 OpenAPI 分组 MUST 恰好标注一个 `x-gate`，取值 MUST 来自闭集 `app_enabled`、`profile_privacy`、`phone_verification`、`profile_avatar`、`private_files`、`product_precision_speed`、`community_enabled`、`results_deployment`、`product_miniprogram_demo`。每个操作 MUST 恰好属于一个分组；同一分组内所有操作 MUST 共用同一个门与同一种失败形态（`404` 或 `503`）。分组 MUST NOT 按交付批次划分。

#### Scenario: 分组描述一次交付批次

- **WHEN** 设计文件出现只按时间或批次命名、且操作分属不同启停条件的分组
- **THEN** `scripts/check-api-design.py` 报告该分组缺少 `x-gate` 或与其他分组冲突并失败

#### Scenario: 同组内的失败形态

- **WHEN** 门对应的配置域被显式关闭
- **THEN** 该分组下所有操作统一返回 `404`；仅成绩域因部署秘密缺失例外地返回 `503 service_unavailable`

### Requirement: 认证声明在操作级

每个操作 MUST 显式声明 `security`：匿名操作用 `[]`，需认证的操作列出方案，可接受多种身份时用「满足其一」的数组。认证 MUST NOT 靠分组或路径前缀推断。

#### Scenario: 同组内的匿名与登录操作

- **WHEN** 客户端分别请求 `GET /platform/privacy/notice`（匿名）与 `GET /platform/profile`（会话）
- **THEN** 前者 `security` 为 `[]`，后者为 `[sessionBearer]`；两者同属 `platform-profile` 分组，认证要求不同

#### Scenario: 会话与游客身份并列

- **WHEN** 客户端以 `Authorization: Bearer` 或 `Authorization: PrecisionGuest` 访问成绩本人入口
- **THEN** 设计声明 `[{sessionBearer}, {precisionGuest}]`，任一方案满足即可；都不满足返回 `401`

### Requirement: 旧路径退役为 404 且无别名

本变更退役的旧路径 MUST 返回 `404 not_found`，MUST NOT 重定向、MUST NOT 保留别名或兼容分支。退役清单以设计文件为准，包含 `/me`、`/sessions`、`/privacy-notice`、`/private-file-uploads/{upload}`、`/community/**`、`/leaderboard/comparisons`、`/posts/{postId}/submissions`、`/speed-test-candidates`、`/demo-b/**`。

#### Scenario: 客户端仍用旧路径

- **WHEN** 客户端请求退役路径，例如 `POST /api/v1/apps/{app}/sessions` 或 `GET /api/v1/apps/{app}/demo-b/items`
- **THEN** 返回 `404 not_found`，响应体使用既有错误信封，不带指向新路径的 `Location` 或提示字段

### Requirement: 命名空间预留不因未实现改结构

已规划未实现的平台能力 MUST 在设计文件外只登记前缀（如 `/platform/payments`、`/platform/subscriptions`），MUST NOT 为将来可能的实现预先注册路由或占位操作。新增能力的第一个操作出现时，MUST 同时新增其分组与 `x-gate`。

#### Scenario: 规划中的支付能力

- **WHEN** 客户端请求 `/api/v1/apps/{app}/platform/payments/**`
- **THEN** 返回 `404 not_found`；设计文件与生成物都不含该操作，计数不因规划变化

### Requirement: 产品键即模块名

`x-modules` 与各分组的 `x-module` MUST 与 `apps[].product` 的合法取值一致：`precision-speed`、`miniprogram-demo`。产品改名 MUST 同时改 URL 第一段、配置取值、`operationId` 命名空间与全部前端调用点，不留旧产品键别名。

#### Scenario: 旧产品键

- **WHEN** 配置仍写 `product: demo-b`，或客户端请求 `/api/v1/apps/{app}/demo-b/items`
- **THEN** 配置预检拒绝启动并列出合法取值；旧路径返回 `404`
