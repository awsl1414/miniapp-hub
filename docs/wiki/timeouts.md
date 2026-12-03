# 请求与依赖超时

任何一条外部链的时间预算都要回答三件事：它覆盖什么、最坏多久、离请求天花板还有多少。这里列全仓的取值、性质与改或不改的理由。配置项本身见[配置说明](configuration.md)。

## 三层

| 层 | 取值 | 覆盖对象 |
| --- | --- | --- |
| 单次外部调用 | 2 秒 | 一次微信 HTTP 调用（取凭证、登录换码） |
| 外部链 | 3.5 秒 | 「取回凭证 + 一次判定 / 取号 / 送审」两段之和 |
| 请求天花板 | 5 秒（`REQUEST_TIMEOUT_MS`） | 整个 HTTP 处理；任何单次与链预算都必须严格小于它 |

链预算取 3.5 秒的依据是覆盖两段之和的极端组合，不是把实测冷路径（约 0.8 秒）乘倍数。实测凭证 0.25–0.29 秒、判定 0.33–0.48 秒；2 秒只够实测冷路径，凭证一旦慢到接近它自己的 2 秒上限，判定就被挤到几百毫秒内而必然失败。最坏 2 秒（凭证）+ 2 秒（判定）= 4 秒仍在 5 秒内，3.5 秒的链上限再给审核之外的工作留余量。故障时客户端拿到 503，而不是中间件网关超时。

## 清单

### 外部链（HTTP 请求路径）

| 位置 | 原值 | 现值 | 性质 | 最坏总耗时 | 与 5 秒余量 | 改动理由 |
| --- | --- | --- | --- | --- | --- | --- |
| `src/miniapps/precision_speed/community/mod.rs`（`REVIEW_BUDGET`） | 2000ms | 3500ms | 外部链 | 3.5s（内含凭证 ≤2s） | 1.5s | 覆盖「凭证 + 判定」两段；2s 只够实测冷路径，慢凭证会挤没判定 |
| `src/integrations/wechat/text_safety.rs`（`MAX_BUDGET`） | 2s | 3.5s | 外部链（凭证 + 判定） | 3.5s | 1.5s | 同上；它在 check 开始即钳住整条链 |
| `src/integrations/wechat/media_safety.rs`（`MAX_BUDGET`） | 2s | 3.5s | 外部链（凭证 + 送审） | 3.5s | 1.5s | 同上 |
| `src/integrations/wechat/phone.rs`（`MAX_BUDGET`） | 2s | 3.5s | 外部链（凭证 + 取号） | 3.5s | 1.5s | 同上 |
| `src/platform/users/profile.rs`（`REVIEW_WINDOW`） | 2s | 3.5s | 外部链（DB 前置 + 昵称审核） | 3.5s | 1.5s | 与审核链上限对齐 |
| `src/platform/users/phone.rs`（`WINDOW`） | 2s | 3.5s | 外部链（凭证 + 取号） | 3.5s | 1.5s | 与 `phone` 链上限对齐 |

### 单次外部调用

| 位置 | 值 | 性质 | 与 5 秒余量 | 改或不改 |
| --- | --- | --- | --- | --- |
| `src/integrations/wechat/access_token.rs`（`REFRESH_BUDGET`） | 2s | 单次调用 | 3s | 不改：实测 0.25–0.29 秒，4 倍余量 |
| `src/integrations/wechat/mod.rs`（`DEFAULT_EXCHANGE_TIMEOUT`，受 `WECHAT_TIMEOUT_MS`） | 2s | 单次调用 | 3s | 不改：登录换码单次调用，实测同量级 |

单次调用若实测 P99 逼近 2 秒，就不再是「单次 2 秒」的问题，而是外部依赖本身变慢，应缩短链路或改架构，而不是继续加时限。目前没有这样的调用。

### 本地服务与本地 IO（不改）

本地慢就是真故障，抬时限只会把故障拖成更长的挂起。除非是「合法的更大输入」，否则不动。

| 位置 | 值 | 理由 |
| --- | --- | --- |
| `src/integrations/redis.rs`（`CONNECT_ATTEMPT` / `STARTUP` / `OPERATION`） | 1s / 2500ms / 500ms | 本地 Redis，500ms 已是操作上限，超时即真故障 |
| `src/miniapps/precision_speed/results/private_store/public_read.rs`（`READ_BUDGET`） | 2s | 本地区间库读取，2s 对索引查询很宽 |
| `src/miniapps/precision_speed/candidates.rs`（`query_timeout_ms`） | 1000ms（校验 1..=1500） | 本地候选查询；改默认值须同步改校验范围 |
| `src/controllers/webhooks/wechat_media_read.rs` | 2s | 审核图读取回调，本地库 + 本地盘；该路径豁免全局超时，由自身 2s 兜底 |
| `src/platform/content_safety/media.rs` | 900ms | 本地读 ≤5 MiB 审核图，页缓存热态几十毫秒 |
| `src/platform/storage/sealing.rs`（`IO_TIMEOUT`） | 20s | 本地私有文件盘 IO，宽松上限 |
| `src/middleware/private_file_limits.rs` | 60s（上传）/ `global.timeout`（其余） | 上传单独放行；其余走全局超时 |
| `src/tasks/miniapp_phone_purge.rs` | 2s | 后台清扫，超时下轮再清，无用户可见损失 |

### 选择性能力与后台任务（不改）

| 位置 | 值 | 理由 |
| --- | --- | --- |
| `src/miniapps/precision_speed/ip_region/mod.rs`（`DEFAULT_LOOKUP_BUDGET`） | 10ms | 可选选站提示，超时只是少一个提示；抬它会给每个候选请求增加等待 |
| `src/miniapps/precision_speed/catalog/web_job/mod.rs`（`timeout_ms`，受 `PS_CATALOG_TIMEOUT_MS`） | 4000ms（校验 1_000..=15_000） | 独立调度进程采集，不在 HTTP 路径，失败只影响本轮批次，可配置调整 |
| `src/miniapps/precision_speed/catalog/health.rs`（`timeout_ms`） | 4000ms（校验 1_000..=15_000） | 同上，健康探测 |
| `src/miniapps/precision_speed/catalog/domain_sync.rs`（`TOKEN_BUDGET` / `FETCH_BUDGET`） | 2s / 4s | 独立调度任务，不在 HTTP 路径；最坏 6s 不受 5 秒天花板约束 |
| `src/telemetry/tracing.rs`（`EXPORT_TIMEOUT` / `SHUTDOWN_TIMEOUT`） | 2s / 3s | 遥测导出与关闭，不阻塞业务响应 |

### 客户端（小程序仓）

| 位置 | 原值 | 现值 | 理由 |
| --- | --- | --- | --- |
| `src/features/ranking/anonymous-board.ts`（`REQUEST_TIMEOUT_MS`） | 5000ms | 8000ms | 必须大于 Hub 的 5000ms 天花板才能拿到服务端 408/503；等于它会在同一瞬间被本地超时抢先 |
| `src/features/ranking/anonymous-comparison.ts`（`TIMEOUT_MS`） | 5000ms | 8000ms | 同上 |
| `src/platform/wechat/hub-exchange.ts` / `hub-trusted.ts` | 8000ms | 8000ms | 已大于 5 秒天花板，不改 |

下游测速的时序预算（`measurement.ts`、`candidate-round-contract.ts`、`measurement-adapter.ts`）属于另一项正在进行的协议变更，不在此表。

## 判断一条预算够不够

1. 这条预算覆盖的是**一段**还是**整条链**？若链上还有「取凭证」「取 openid」等前置，必须按整链求和，不能只看最后一段。
2. 把链路各段的**声明的上限**相加，与 5 秒天花板比。链上限要 ≥ 常态最坏，且各段之和不应超过天花板。
3. 本地服务和后台任务不套用外部链的算法：本地慢是故障，后台任务不在请求路径。
4. 改默认值要同步改校验范围和配置说明；单次调用若实测 P99 逼近上限，先查依赖本身而不是继续加时限。
