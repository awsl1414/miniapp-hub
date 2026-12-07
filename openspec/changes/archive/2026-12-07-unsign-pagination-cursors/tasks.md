# Tasks

## 1. 统一游标实现

- [x] 1.1 在 `community/posts/pagination.rs` 用泛型 `Cursor<S, P>` + `CursorError` 替换 `CursorKey` 与 HMAC；`PageScope::scan(now, limit, cursor)` 承担快照与 TTL 校验，`Scan` 不再借用键。
- [x] 1.2 社区 6 个调用点改为 `PageScope::…().scan(...)`：`feed_with_topics`、`topic_feed`、`replies`、`mine`、`reports`；`Community` 删除 `cursors` 字段与秘密参数。
- [x] 1.3 `results/production/mod.rs` 删除成绩套 `encode_cursor`/`decode_cursor` 与 `Results::cursor_key`，改用共用 `Cursor`，`CursorScope { Own, Leaderboard }` 区分列表；`DeploymentKeys`/`Results::new` 不再接收游标键。
- [x] 1.4 `TTL_MS` 保持具名常量；新增 `MAX_TOKEN_LEN` 具名常量。

## 2. 删除秘密与启动校验

- [x] 2.1 `startup.rs` 删除 `community_cursor_key_env` 字段、独立引用校验与必填校验；`CommunityStartup` 只记录是否存在启用的 precision-speed 应用，`prepare` 不再读秘密。
- [x] 2.2 `ResultsStartup::prepare` 只解析部署 UUID，删除「UUID:游标键」分支；错误文案改为「成绩部署秘密不可用或不是部署 UUID」。
- [x] 2.3 `src/app.rs` 调整 `community.prepare` 调用。

## 3. 测试与配置校验

- [x] 3.1 `pagination.rs` 单元测试改为无键版，新增「令牌是明文 JSON、不签名」用例；跨 scope（分类、话题、列表）与 TTL 仍断言失败。
- [x] 3.2 `topic_reads/tests.rs`、`tests/precision_speed_community_text.rs`、`tests/precision_speed_community_moderation.rs`：换读者/换应用重放改为断言 `200` 且只含各自可见行；换话题/分类/状态与过期仍 `422`。
- [x] 3.3 `tests/precision_speed_results_http.rs`：夹具部署秘密改为纯 UUID、去掉社区秘密；本人列表与榜单继续验证游标续翻与隔离。
- [x] 3.4 `tests/config_check_cli.rs`：只声明 `product: precision-speed` 即可通过 `config-check` 与 `start` 预检；写入 `community_cursor_key_env` 被拒；`results_deployment_env` 仍须独立大写引用。
- [x] 3.5 `src/app/startup_tests.rs` 与各夹具（candidate、health、text、media、topic_workflow）删除游标秘密。
- [x] 3.6 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`、`cargo test --workspace --locked` 全部通过。

## 4. 文档与配置

- [x] 4.1 `.env.example`、`config/configuration-reference.yaml` 删除 `MINIAPP_COMMUNITY_CURSOR_KEY` 与 `community_cursor_key_env`；`results_deployment_env` 值格式改为仅部署 UUID；快速决策表同步。
- [x] 4.2 `docs/wiki/configuration.md`、`docs/wiki/precision-speed.md`、`docs/api/README.md`：社区无需秘密、游标为明文且只按列表绑定、成绩部署秘密为纯 UUID。
- [x] 4.3 `rg -n "CursorKey|community_cursor_key|cursor_key\b" src/ config/` 只剩配置参考中的删除说明与 config-check 拒绝用例。
- [ ] 4.4 小程序仓：确认客户端把游标当不透明字符串、不解析签名、换账号或换应用时按既有约定重读首页，并在该仓记录无需变更的依据。
