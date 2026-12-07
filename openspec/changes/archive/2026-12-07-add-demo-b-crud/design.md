# Design

## 目标与边界

`demo-b` 只承担一件事：给 Bruno 与联调提供能独立复现的「请求 → 会话 → 表」链路。它不是产品雏形，不预留扩展点，也不承诺兼容。任何将来可能的需求都不进入本设计。

## 结构判断

### 一个小程序由三处组成，职责不重叠

| 位置 | 放什么 | 为什么 |
| --- | --- | --- |
| `src/miniapps/<name>/` | 应用自己的规则：校验、状态判定、表读写、运行时装配 | 这些规则只对这个应用成立，换应用就要重写，不能上提成通用能力 |
| `src/controllers/miniapps/<name>.rs` | 路径常量、`routes()`、请求解析、错误到状态码映射、OpenAPI 注解 | HTTP 形状与框架类型集中一处，业务模块不依赖 axum |
| `src/dtos/<name>.rs`、`src/models/`、`migration/` | 请求/响应形状、表结构与行映射 | 与 Loco/SeaORM 的既有分层一致 |

`src/miniapps/<name>/` 内部按该应用自己的业务切分。Precision Speed 分 catalog / community / ip_region / results，`demo_b` 只有 items。两者形状不同是正常的，不为对称调整 Precision Speed。

### 没有必须实现的 trait

三个应用的装配方式差别很大：Precision Speed 有匿名候选、带产品开关的社区运行时和需要秘密的成绩域；`demo_b` 是无状态 CRUD，只依赖平台会话。抽一个 `Miniapp` trait 只会得到一半是空实现或 `None` 的方法，且下一次接入仍要改 trait。

接入新应用的登记点固定为四处，都是既有代码本来就要改的地方：

1. `src/miniapps/mod.rs` 声明模块；
2. `src/controllers/miniapps/<name>.rs` 提供 `routes()`，在 `src/app.rs` 的 `routes()` 里 `add_route`；
3. 需要按应用键解析绑定时，在 `src/platform/applications/products.rs` 的 `Product` 加变体；
4. 客户端可见接口登记进 `src/openapi.rs` 并重新生成 `docs/api/`。

### 共同点上提到 platform，只在真有第二个使用者时

- **应用绑定解析**上提：`Product`、`ProductBindings`、`AppId` 已在 `src/platform/applications/`。`demo_b` 直接调用 `PlatformRuntime::products.resolve`，不自己维护应用表。理由是换任何应用都要同一套解析和唯一性校验。
- **会话与鉴权**上提：`Sessions`、`Bearer` 解析在 `src/platform/auth/`。`demo_b` 只判断「本应用会话是否有效」，不复刻口令格式、时限或撤销语义。
- **HTTP 请求解析与错误信封**不上提：仓库内 `demo_b` 与 Precision Speed 都会遇到「路径 id 不是 UUID」「多余查询键」，但两者错误细节与状态码来源不同（`demo_b` 是 `404`/`422`，成绩域带自己的领域码）。合并成通用提取器会把两套语义塞进一个分支，改一处影响另一处。重复的是十几行直白代码，不是规则。
- **条目表与标题规则**不离开 `demo_b`：没有第二个应用使用它，上提即制造没有调用方的抽象。

### 路由策略只声明需要改变默认行为的部分

`demo-b` 的两个路径在 `ROUTE_POLICIES` 里声明 `no_store`（响应只属于当前应用与会话，不得进入任何缓存）和 `timeout_as_unavailable`（数据库等待超时按依赖不可用返回，与控制器把存储故障映射成 `503` 一致）。`normalize_errors` 对 `/api` 派生默认已开启，不再重复声明；`force_request_id` 是公开入口的语义，登录后接口保留调用方的关联 ID。

## 数据模型

`demo_b_items(id uuid pk, app_id uuid fk → miniapp_applications on delete cascade, title text, done boolean)`，`app_id` 建索引。

`app_id` 进入每一行而不是靠 id 的全局唯一性：跨应用隔离由 SQL 的 WHERE 保证，不依赖「另一个应用猜不到 UUID」。删除与更新把 `app_id` 写进 WHERE，`rows_affected = 0` 即 `404`，避免先读后写之间的竞态。

标题在迁移里有 `CHAR_LENGTH(title) <= 80` 约束，模块里做裁剪与长度判定；两处一致，不以数据库约束代替 422 的字段判断。

## 鉴权与错误

- 顺序固定：解析路径 → 应用门（`product: demo-b` 且启用）→ 会话校验 → 请求体解析 → 业务规则。
- 应用门先于会话：未绑定本产品的应用键无论是否带令牌都是 `404`，不泄露「这个应用存在但不是 demo-b」。
- `401` 统一带 `WWW-Authenticate: Bearer`；`422` 覆盖字段取值、未知字段、空 PATCH 与多余查询键；`404` 覆盖应用门、非 UUID 的 id 与不存在的条目。
- 未声明查询键在列表入口拒绝并回显键名，与平台其他入口一致。

## 未验证/不涉及

- 不验证真实微信兑换：`demo-b` 不需要真实凭证，测试用受控依赖提供合成兑换。
- 不设计分页、排序参数、批量接口、软删除或审计列。当前没有调用方。
