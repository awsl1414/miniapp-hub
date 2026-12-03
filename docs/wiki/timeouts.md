# 请求与依赖超时

全仓只有**一个**网络超时：`server.middlewares.timeout_request.timeout`（环境变量 `REQUEST_TIMEOUT_MS`，默认 `30000` 毫秒）。它既是单个请求从进入到响应的总预算，也是所有外部网络调用（微信换码、凭证刷新、文字审核、图片送审、手机号换取）的预算。没有第二个键，没有按调用类型分层的常量。

## 为什么只有一个数

外部调用都发生在一次请求的处理过程里。请求已经有一个截止时间，外部调用再用一个更短的预算，只是给同一件事又定了一个真相：两个数字里较小的那个生效，而它不表达任何业务约束。删掉自造的那层后，剩下的判断仍然成立——请求走不完就是没走完，返回的是可识别的业务错误或 `408`，不是别的。

历史取值（单次外部调用 2 秒 / 外部链 3.5 秒 / 请求天花板 5 秒）反复证明这条路走不通：实测凭证取回 0.25–0.29 秒、判定 0.33–0.48 秒，每一层的上限都比实际小一个量级，唯一实际起作用的是「凭证慢到接近它自己的上限时，判定被挤进剩余的几百毫秒内而必然失败」。为此把链预算从 2 秒抬到 3.5 秒只是把同一道坎往后挪：只要还有内层预算，慢依赖就会把后一段挤没。统一成一个数之后，请求的剩余时间是唯一刻度，凭证慢了判定就少拿一点时间，而不是换一个更早的死线。

## 外部调用怎么拿到这个数

| 调用 | 预算来源 |
| --- | --- |
| `integrations::wechat::text_safety`（文字审核） | 调用链传下来的 `deadline`，不再用 `deadline.min(...)` 钳制 |
| `integrations::wechat::phone`（手机号换取） | 同上 |
| `platform::users::profile`（昵称审核）与 `platform::users::phone`（换绑手机号） | 请求开始时的 `Instant::now() + timeout_request.timeout` |
| `miniapps::precision_speed::community`（发帖、回复、话题审核） | 启动装配把 `timeout_request.timeout` 作为审核窗口注入 |
| `platform::auth::Sessions`（登录换码） | `WechatClient::new(timeout_request.timeout)` |
| `integrations::wechat::access_token`（凭证刷新） | 刷新由 `get` 派生成独立任务，签发后不随请求取消，因此拿不到请求的 deadline；它以 `timeout_request.timeout` 为上界 |
| `integrations::wechat::media_safety`（图片送审） | 送审由清扫任务 `sweep_media_reviews` 驱动，不在 HTTP 请求里；同样以 `timeout_request.timeout` 为上界 |

在请求路径上的调用共用同一个 deadline，不在请求路径上的两个（凭证后台刷新、图片送审清扫）用配置值作为自己那条任务的上限。两种情况的数值都来自同一个键。

## 依赖挂死时客户端看到什么

外部依赖（例如文字审核）返回错误时，业务代码立即给出可识别的失败：社区发帖与资料修改是 `503` 且 `details.kind` 为 `review_unavailable`。依赖**完全挂死**、一直等到请求总预算时，结束这次请求的是请求层自己，客户端拿到 `408 request_timeout`（在声明 `timeout_as_unavailable` 的公开路由上映射为 `503 service_unavailable`）。两种情况都没有写入内容，都可以换幂等键重试。

这层区别来自统一本身：只有一个数时，内层链路的截止时间与外层请求是同一个瞬间，先到先结束的是请求层；再想要「总是业务错误」，就必须重新引入一个更短的内层预算。

## 不在本配置内的时间预算

以下预算不是外部网络调用的预算，所以不取 `REQUEST_TIMEOUT_MS`。本地慢就是真故障，抬时限只会把故障拖成更长的挂起；独立调度任务不在请求路径上，各自有配置键或固定上限。

| 位置 | 值 | 性质 |
| --- | --- | --- |
| `integrations/redis.rs`（`CONNECT_ATTEMPT` / `STARTUP` / `OPERATION`） | 1s / 2500ms / 500ms | 本地 Redis，超时即真故障 |
| `platform/storage/sealing.rs`（`IO_TIMEOUT`） | 20s | 本地私有文件盘 IO |
| `miniapps/precision_speed/results/private_store/public_read.rs`（`READ_BUDGET`） | 2s | 本地区间库读取 |
| `miniapps/precision_speed/candidates.rs`（`query_timeout_ms`） | 1000ms（校验 1..=1500） | 本地候选查询；改默认值须同步改校验范围 |
| `controllers/webhooks/wechat_media_read.rs` | 2s | 审核图读取回调，本地库 + 本地盘；该路径豁免全局超时 |
| `platform/content_safety/media.rs` | 900ms | 本地读 ≤5 MiB 审核图 |
| `middleware/private_file_limits.rs` | 60s（上传）/ 全局 `timeout`（其余） | 上传单独放行 |
| `tasks/miniapp_phone_purge.rs` | 2s | 后台清扫，超时下轮再清 |
| `miniapps/precision_speed/ip_region/mod.rs`（`DEFAULT_LOOKUP_BUDGET`） | 10ms | 本地 XDB 查询，超时只少一个选站提示 |
| `miniapps/precision_speed/catalog/web_job`（`timeout_ms`，`PS_CATALOG_TIMEOUT_MS`） | 4000ms（校验 1_000..=15_000） | 独立调度进程采集 |
| `miniapps/precision_speed/catalog/health.rs`（`timeout_ms`） | 4000ms（校验 1_000..=15_000） | 独立调度健康探测 |
| `miniapps/precision_speed/catalog/domain_sync.rs`（`TOKEN_BUDGET` / `FETCH_BUDGET`） | 2s / 4s | 独立调度任务，不受请求预算约束 |
| `telemetry/tracing.rs`（`EXPORT_TIMEOUT` / `SHUTDOWN_TIMEOUT`） | 2s / 3s | 遥测导出与关闭，不阻塞业务响应 |

## 客户端（小程序仓）

小程序自己的请求预算是「用户愿意等多久」，与 Hub 的请求总预算互不依赖。Hub 的 30000 毫秒是依赖挂死时的兜底，不是客户端应该等满的目标：榜单与对比页的 8000 毫秒会先于 Hub 的上限触发，这是有意的取法——真实外部调用在亚秒级，等到 8 秒仍无响应时，用户看到的应当是本地可重试的失败，而不是把一个 30 秒的连接挂在界面上。

## 什么时候才需要新预算

只有在下面两种情况之一成立时，才应该新增一个时限，并且要能说清它挡住了什么具体坏事：

1. 这段等待不在任何请求里（调度任务、后台作业），拿不到请求的 deadline。此时优先复用已有的作业配置键，而不是再造常量。
2. 这段等待不是网络调用（本地库、本地盘、本地缓存）。此时按本地故障设上限，不套用请求预算。

「将来可能需要分开调」不是理由：项目没有发版，没有需要兼容的历史用户，一条分层路径同时存在时，删掉不用的那条比维护两套语义便宜。
