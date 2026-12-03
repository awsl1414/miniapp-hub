# Tasks

## 1. 删除分层配置与常量

- [x] 1.1 删除 `settings.platform.code_exchange_timeout_ms`：`PlatformSettings` / `ValidatedPlatform` 字段、`config/{development,production,test}.yaml`、环境变量 `WECHAT_TIMEOUT_MS`、`config/configuration-reference.yaml` 整段。
- [x] 1.2 删除 `ValidatedPlatform::exchange_budget` 与 `validate_start` 的 `Result<Option<Duration>>` 契约，改为 `Result<()>`；`validate_private_root` 与 `phone.validate_keyring` 保留。
- [x] 1.3 新增唯一来源 `platform::settings::request_timeout(config)`，读 `server.middlewares.timeout_request.timeout`；`validate_start` 拒绝缺失或为零的值。
- [x] 1.4 删除 8 个常量：`REFRESH_BUDGET`、`DEFAULT_EXCHANGE_TIMEOUT`、`text_safety` / `media_safety` / `phone` 的三个 `MAX_BUDGET`、`REVIEW_BUDGET`、`REVIEW_WINDOW`、`WINDOW`。
- [x] 1.5 `REQUEST_TIMEOUT_MS` 默认值 `5000` → `30000`：`config/{development,production}.yaml`、`compose.yaml`；`config/configuration-reference.yaml` 的默认值与说明同步。

## 2. 外部调用改用调用链的 deadline

- [x] 2.1 `text_safety::check`、`phone::redeem_guarded` 删除 `deadline.min(now + MAX_BUDGET)` 钳制，直接用入参 deadline。
- [x] 2.2 `media_safety::submit_once` 改为接收 `deadline` 入参；`MediaReviews` 装配时收下请求总预算，清扫任务每次提交按它算 deadline。
- [x] 2.3 `AppAccessTokens::prepare` / `new` 接收预算参数，由 `Sessions::prepare` 传入请求总预算（刷新是派生任务，拿不到请求 deadline）。
- [x] 2.4 `Sessions::prepare` 的换码客户端与稳定凭证客户端都用请求总预算；`runtime.rs` 只在有启用应用时构造会话，保持原有「无应用不装配会话」语义。
- [x] 2.5 `Community::new` 保留 `review_timeout` 注入点，`startup.rs` 改传配置值；`users::profile` 与 `users::phone` 改用配置值，`Phones` 以构造成员接收。

## 3. 测试与回归

- [x] 3.1 `access_token::foundation` 的「非法超时配置拒绝启动」回归改为 `timeout_request.timeout = 0`（用 `config.clone()` 避免污染后续用例），删除 `code_exchange_timeout_ms` 断言。
- [x] 3.2 测试夹具补上显式预算参数：`tests/fixtures/miniapp_phone_p3/*`、`tests/fixtures/miniapp_media_safety_m1/tests.rs`、`access_token/tests.rs`、`catalog/domain_sync_tests.rs`；`wechat/tests.rs` 用局部 `EXCHANGE_BUDGET` 替代已删的 `DEFAULT_EXCHANGE_TIMEOUT`。
- [x] 3.3 `config/test.yaml` 的 `timeout_request.timeout` 保持 `5000`：小于 30000，不改变语义，也不拖慢既有用例。

## 4. 文档与门禁

- [x] 4.1 重写 `docs/wiki/timeouts.md`：从三层表格改为「只有一个数」，说明为什么不再分层、复用点、不属于它的本地与调度预算、客户端关系、何时才需要新预算。
- [x] 4.2 同步 `config/configuration-reference.yaml`、`docs/wiki/configuration.md`、`docs/wiki/content.md`、`docs/platform-configuration.md`、`docs/architecture.md`，删除 `WECHAT_TIMEOUT_MS` 与分层表述。
- [x] 4.3 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`、`cargo test --workspace --locked`（隔离 PostgreSQL）。
- [x] 4.4 启动验证：隔离库启动，`/api/_health` 返回 `200`，日志无超时相关 warn。
