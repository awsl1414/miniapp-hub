# Proposal

## Why

`POST /api/v1/apps/{app}/precision-speed/results/guest-credentials` 是匿名端点：不需要任何凭据，每次请求写一行 `precision_speed_guest_credentials`，且不消耗调用方的任何配额。生产实测连续 30 次全部 `201`，响应里没有 `Retry-After`，也没有任何 `ratelimit-*` 头。放大一次请求的成本几乎为零，这是资源耗尽面，不是业务限制。

同一个接口的 OpenAPI 早已声明 `429 too_many_requests`（`src/openapi.rs` 的签发分支显式列出 422/429/503，并带 `Retry-After` 头），但代码里没有任何路径能产生它。文档承诺了 `429`，实现给不出 `429`，这是既存的文档与实现不一致；客户端也已经写好了对应的处理分支（`guest-credential.ts` 把 `429` 判为 `rate-limited`，并按 `Retry-After` 秒数退避）。

仓库里已有可复用的限流设施：进程内 60 秒配额窗 `QuotaWindow`（`src/miniapps/precision_speed/mod.rs`）与 `429` + `Retry-After` 的响应构造 `limited()`（`src/controllers/miniapps/precision_speed.rs`），已用于 `candidates`、`public_egress` 与 `community`。本次只把签发接到同一套设施上。

## What Changes

- 游客凭证签发按应用限流：同一应用每个 60 秒配额窗最多 60 次签发，与公开自查（`public_egress`）同口径。命中时返回 `429` + `Retry-After`（正整数秒）。
- 配额在写库前取用，并且在校验之后：带动作头的 `422` 与未绑定应用的 `404` 不占用名额，也不会因配额已满而改变状态码。
- 不新增开关、不新增配置项：这是资源耗尽防护，没有「关掉它更合适」的部署场景；配额大小写进代码常量，需要调整时改常量而不是加旋钮。
- 已持有游客凭证的保存、读取、回执路径不变：限流只作用于签发。
- 把 `QuotaWindow` 所在的模块从 `public_read` 改名为 `quota`：它现在同时服务签发（写入口），旧名字会误导后续维护者。
- `docs/api/openapi.json` 不新增声明：`429` 与 `Retry-After` 原本就已声明，本次只是让实现兑现它；重新生成后应无差异。

## Capabilities

### Modified Capabilities

- `precision-speed-result-reporting`：匿名签发从「无上限」变为「按应用限流」，新增一个客户端可观察的状态码 `429`。该能力的规格增量目前位于尚未归档的 `add-precision-speed-result-reporting` 变更中，两处对同一需求的表述必须一致。

## Impact

- Hub 代码：`src/miniapps/precision_speed/results/production/mod.rs`（`Results` 持有按应用的配额窗，新增 `admit_issue`）、`src/controllers/miniapps/precision_speed_results.rs`（签发前取配额，命中复用 `limited()`）、`src/controllers/miniapps/precision_speed.rs`（`limited()` 提升为 crate 可见）、`src/miniapps/precision_speed/mod.rs` 与两个调用点（模块改名）。
- 客户端可观察变化：同一应用 60 秒内第 61 次签发得到 `429`，`Retry-After` 为整数秒。小程序侧 `guest-credential.ts` 已有 `429` 分支，按 `Retry-After` 秒数退避，无需改动；未带该头时退回 `GUEST_RETRY_FALLBACK_MS = 60_000`。
- 配额是进程内状态：多副本部署时实际上限按副本数放大。与既有 `candidates`、`public_egress` 一致，本次不引入共享计数存储。
- 小程序仓无影响。
