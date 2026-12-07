# Proposal

## Why

用户裁定：6 个分页入口全部不需要签名，授权靠 SQL 的 `owner_id`/`app_id` 过滤或 `Maintainer::require_in`，游标伪造无法越权。签名带来的只有两层复杂度——HMAC 本身，以及同一个项目里社区套（`CursorKey`）与成绩套（`encode_cursor`）两套互不相干的实现——外加一个不配就拒绝启动的必填秘密 `MINIAPP_COMMUNITY_CURSOR_KEY`，而它防的事 SQL 已经防住了。

## What Changes

- 分页游标改为**明文令牌**：Base64url 编码的 JSON，只记录作用域、首屏时间 `asOfMs` 与上一页末位置，不再附带 HMAC 签名。社区帖子列表、话题帖子、本人帖子、举报列表、匿名榜单与本人成绩列表 6 个入口全部改用同一套编解码。
- **BREAKING**：游标不再绑定读者与应用。换账号或换应用重放旧游标，只是把同一位置套到调用方自己的列表上，按调用方自己的可见范围返回；不再返回 `422`。
- **BREAKING**：删除 `settings.products.precision_speed.community_cursor_key_env` 与环境变量 `MINIAPP_COMMUNITY_CURSOR_KEY`。写入该键按未知键被预检拒绝；存在启用的 precision-speed 应用时不再要求任何社区秘密。
- **BREAKING**：`MINIAPP_RESULTS_DEPLOYMENT_SECRET` 只接受「部署 UUID」，不再接受「部署 UUID:游标键 Base64」。
- 保留 `scope` 校验：拿 A 列表（含筛选）的游标翻 B 列表仍返回 `422`；保留 30 分钟快照有效期与 `asOfMs` 固定。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `precision-speed-community`：「公开帖子、回复与分页」中游标绑定读者与应用的要求改为只绑定列表与筛选；社区不再需要部署秘密。
- `precision-speed-result-reporting`：新增匿名榜单与本人成绩列表的游标合同（明文、按列表区分作用域、本人列表按当前主体过滤）。该能力的主规格仍在未归档的 `add-precision-speed-result-reporting` 变更中，本变更的增量只写游标相关要求。

## Impact

- Hub 代码：`src/miniapps/precision_speed/community/posts/pagination.rs`（共用游标编解码 `Cursor<S, P>`，删除 `CursorKey` 与 MAC）、`community/mod.rs`、`community/workflow.rs`、`community/moderation/reports.rs`、`community/posts/{reads,topic_reads}.rs`、`results/production/mod.rs`（删除成绩套 HMAC，`DeploymentKeys`/`Results` 不再持有游标键）、`startup.rs`（删除 `community_cursor_key_env` 与必填校验，部署秘密只解析 UUID）、`src/app.rs`、`src/controllers/miniapps/precision_speed_community{.rs,/topics.rs}`、`src/controllers/miniapps/precision_speed_results.rs`。
- 配置：`.env.example`、`config/configuration-reference.yaml` 删除社区游标键；`results_deployment_env` 的值格式简化。
- 测试：`src/app/startup_tests.rs`、`tests/config_check_cli.rs`、`tests/precision_speed_community_text.rs`、`tests/precision_speed_community_moderation.rs`、`src/miniapps/precision_speed/community/posts/topic_reads/tests.rs` 及各夹具去掉游标秘密；跨读者/跨应用重放改为断言各自可见范围内的结果。
- 客户端可观察变化：游标仍是不透明字符串，客户端不需要解析；旧版签发游标在新版上无法解码，返回 `422 cursor_invalid`/`invalid_input`，客户端按既有约定从第一页重读。OpenAPI 无变化。
- 小程序仓：无需变更。客户端把游标当不透明字符串回传，换账号或换应用时的本地游标由客户端自行清理或按 `422` 重读。
