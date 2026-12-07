# Design

## 配额为什么放在 `Results` 上

签发路径是 `controllers::precision_speed_results::guest_credential` → `Results::issue_guest`。限流必须发生在 `issue_guest` 落库之前，否则它挡不住自己本来要防的那次写入。

两个候选位置：

1. `Results` 持有按应用的配额窗，控制器在调用 `issue_guest` 前取用（本次采用）。
2. 新增独立的运行时对象放进 `shared_store`。

选 1：`Results` 已经是成绩域在 `shared_store` 里的唯一网关（`Results::in_context`），签发策略（`guest_ttl_ms`、部署标识）本来就挂在这里。再建一个只为这一个端点存在的对象，等于把一个概念拆成两处。配额表只按已解析的 `AppId` 建键，长度受已绑定应用数约束，不会随任意路径参数增长。

## 配额取值：每应用每分钟 60 次

真实客户端 24 小时才需要一次签发（`guest_ttl_ms` 默认 24h），页面重载后重签也远低于每秒一次。60/分钟是每秒一次的上限，比任何真实重载模式都宽，同时把最坏情况下的写入放大压到与公开自查（`public_egress`，同样 60/分钟/应用）同一量级：一个应用持续打满也只有 60 行/分钟。

不新增配置项：这个数值没有「按部署不同」的真实差异，`candidates`、`public_egress` 之所以可配是因为它们有明确的按部署调参需求（候选预算、自查入口）。这里加一个只有测试会改的旋钮，属于为假设场景增加抽象。

## 窗口语义与多副本

`QuotaWindow` 是固定 60 秒窗（从该应用第一次请求起算，到点归零），不是滑动窗。它够用：目标是把无人值守的放大成本压到可忽略，不是精确计费。

配额是进程内状态。多副本部署时实际天花板是 `60 × 副本数`。这与既有 `candidates`、`public_egress` 完全一致；引入共享计数（Redis）会把一个资源耗尽防护变成一个新的一致性依赖，本次不做。

## 为什么复用 `limited()`

`limited()` 是仓库里唯一的 `429` + `Retry-After` 构造点，`candidates` 与 `public_egress` 都用它。另写一份会让两个 `429` 形状各自漂移。

`Retry-After` 只能是正整数秒：小程序 `readRetryAfterSeconds` 用 `/^[1-9]\d*$/` 校验，HTTP 日期形式会被当成「没有给出等待时间」，退回到 `GUEST_RETRY_FALLBACK_MS = 60_000`。`QuotaWindow::take` 返回的是向上取整的剩余秒数，至少 1，正好是这个形状。

响应正文由平台中间件归一：成绩路由 `normalize_errors = true`，`limited()` 给出的空正文会被补成 `{"code":"too_many_requests","message":"请求过于频繁","details":null}`，`Retry-After` 头保留。这与 `src/openapi.rs` 为签发声明的 `429`（`ApiError` 正文 + `Retry-After` 头）一致，也和夹具里 `candidates` 的 `429` 形状一致。

## 顺序：校验 → 应用解析 → 配额 → 落库

- 带动作头先判 `422`：被拒的请求不写库，没有放大面，不该占名额。
- 应用解析先于配额：未绑定本产品的应用回 `404`，不会在配额表里建键。
- 配额先于落库：命中即返回，不再查询时钟、不再写行。

## 未改动但值得记录

- `GUEST_CREDENTIALS_PATH` 没有登记在 `ROUTE_POLICIES` 里，因此签发响应没有 `no-store`、也不强制重置 `x-request-id`。这是既存状态，改它会额外改变 `201` 的响应头，属于另一个客户端可观察变更，本次不动。
- 限流不影响已持有凭证的路径：配额只在签发入口取用，`resolve_guest`、保存、读取、回执都不经过它。
