# Proposal

## Why

全仓曾有九处各自定义的外部网络超时，分三层：单次外部调用 2 秒（`access_token::REFRESH_BUDGET`、`wechat::DEFAULT_EXCHANGE_TIMEOUT`）、外部链 3.5 秒（`text_safety` / `media_safety` / `phone` 的 `MAX_BUDGET`、`community::REVIEW_BUDGET`、`users::profile::REVIEW_WINDOW`、`users::phone::WINDOW`）、请求天花板 5 秒（`REQUEST_TIMEOUT_MS`）。三层没有被任何业务约束区分：实测凭证取回 0.25–0.29 秒、判定 0.33–0.48 秒，每一层的上限都比实际小一个量级。它们唯一实际起作用的地方是互相挤压——凭证刷新慢到接近它自己的 2 秒上限时，判定被挤进链上剩余的几百毫秒内而必然失败，可发布的内容被判成审核不可用。

为这件事把链预算从 2 秒抬到 3.5 秒（`fix-community-review-budget`、`raise-external-timeout-layers`）只是把同一道坎往后挪：只要还有内层预算，慢依赖就会把后一段挤没。外部调用本来就发生在一次请求的处理过程中，请求已经有一个截止时间，再造一层更短的只会让同一件事有两个真相，而生效的是那个不表达任何业务约束的较小值。

## What Changes

- **BREAKING**：全仓只有一个网络超时 `server.middlewares.timeout_request.timeout`（`REQUEST_TIMEOUT_MS`），默认值从 `5000` 改为 `30000` 毫秒。它是请求总预算，也是所有外部网络调用的预算。
- 删除 `settings.platform.code_exchange_timeout_ms` 与其环境变量 `WECHAT_TIMEOUT_MS`（三份配置模板、启动校验、配置说明一并删除）。不留旧键别名，不做「旧键存在就用旧值」的回退。
- 删除 8 个超时常量：`access_token::REFRESH_BUDGET`、`wechat::DEFAULT_EXCHANGE_TIMEOUT`、`text_safety::MAX_BUDGET`、`media_safety::MAX_BUDGET`、`phone::MAX_BUDGET`、`community::REVIEW_BUDGET`、`users::profile::REVIEW_WINDOW`、`users::phone::WINDOW`。
- `text_safety::check`、`phone::redeem_guarded` 删除 `deadline.min(now + MAX_BUDGET)` 钳制，直接使用调用链传下来的 `deadline`；`media_safety::submit_once` 由常量改为接收调用方传入的 `deadline`。
- `AppAccessTokens` 不再自带预算，改由装配处传入请求总预算；`Community::new` 的 `review_timeout` 注入点保留，启动装配改传配置值。
- `ValidatedPlatform::validate_start` 返回 `Result<()>`：删除 `exchange_budget`（`0 < code_exchange_timeout_ms < timeout_request.timeout` 的三层校验），改为校验唯一的网络超时必须存在且大于零；`validate_private_root` 与 `phone.validate_keyring` 保留。
- 配置测试模板保留 `timeout_request.timeout: 5000`：它小于 30000，不改变任何语义，只让本就慢的用例不被拖到 30 秒。
- 重写 `docs/wiki/timeouts.md`：从「三层表格」改成「只有一个数」，说明为什么不再分层、哪些预算不属于它（本地 IO、独立调度作业）、客户端预算与它的关系；同步 `configuration-reference.yaml`、`configuration.md`、`content.md`、`platform-configuration.md`、`architecture.md`。

## Capabilities

### Modified Capabilities

- `platform-runtime`：平台只消费一份严格配置——删除「兑换预算」这一层配置，网络超时只有一个来源且必须存在、大于零。
- `miniapp-sessions`：兑换失败语义不变，但「微信兑换预算默认 2 秒且严格短于请求总预算」不再成立；换码与凭证刷新都用请求总预算。

`precision-speed-community` 的主规格没有收录审核预算分层，因此本变更不需要改它；`raise-external-timeout-layers` 与 `fix-community-review-budget` 两个未归档变更里的分层表述与常量描述已被本变更取代，两个目录保留为历史记录并标注取代关系。

## Impact

- 平台运行时：`src/platform/settings.rs`、`src/platform/runtime.rs`、`src/platform/auth/mod.rs`、`src/platform/users/{profile,phone}.rs`、`src/platform/content_safety/media.rs`。
- 微信适配：`src/integrations/wechat/{mod,access_token,text_safety,media_safety,phone}.rs`。
- 小程序业务：`src/miniapps/precision_speed/{startup,community/mod}.rs`（只传配置值，不改业务规则）。
- 配置模板：`config/{development,production,test}.yaml`、`config/configuration-reference.yaml`、`compose.yaml`。
- 客户端可观察行为：慢凭证不再被判成 `review_unavailable`；请求总预算从 5 秒放宽到 30 秒，业务错误码与响应形状不变，OpenAPI 不变。
- 不做：不改本地 IO 与本地服务预算（Redis、封存盘、本地区间库、审核图读取）、不改独立调度作业的采集/健康/域名同步超时（它们不在 HTTP 请求路径，各自有配置键）、不改 `community` 的 60 秒配额窗口、客户端仓不做改动。
