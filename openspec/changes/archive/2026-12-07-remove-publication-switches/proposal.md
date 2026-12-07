# Proposal

## Why

用户裁定：榜单与匿名比较是产品直接功能，不对它们设拦截；只有「是否接收用户成绩上报」保留配置开关。此前 `leaderboard_enabled`、`comparison_enabled` 会让公开预览、确认发布和匿名比较在配置为假时返回 `403`，把产品功能说成部署策略，与 D-10 冲突。这两个开关也没有对应的具体风险：能否发布与比较早已由本人权属、私存有效期、公开窗口和事务内复核决定，关掉开关只是让用户少一个入口。

## What Changes

- 删除 `settings.products.precision_speed.results.leaderboard_enabled`、`comparison_enabled` 及环境变量 `PS_RESULTS_LEADERBOARD`、`PS_RESULTS_COMPARISON`。配置里再写这两个键会按未知键被拒。
- 删除 `leaderboard_disabled`、`comparison_disabled` 两个失败分支与对应的 `403`：`GET /me/results/{resultId}/publication-preview`、`PUT /me/results/{resultId}/publication`、`POST /leaderboard/comparisons` 无条件可用。
- 榜单读取与本人撤回本来就不受开关影响，行为不变；撤回仍是用户退出公开投影的唯一路径。
- 保留 `reporting_enabled`：它决定是否接收上报，关闭时保存返回 `{outcome:"disabled"}` 且不落库。
- 同步 `docs/api/openapi.json`、`docs/api/README.md`、`docs/wiki/`、`docs/miniapps/precision-speed/` 与 `config/configuration-reference.yaml`。

## Capabilities

### Modified Capabilities

- `precision-speed-result-reporting`：上榜与匿名比较不再有部署开关，也没有 `403` 拒绝分支。该能力的规格增量目前位于尚未归档的 `add-precision-speed-result-reporting` 变更中，两个变更对同一需求的表述必须一致。

## Impact

- Hub 代码：`src/miniapps/precision_speed/startup.rs`（配置字段与默认值）、`src/miniapps/precision_speed/results/production/mod.rs`（三个开关判断与两个失败变体）、`src/controllers/miniapps/precision_speed_results.rs`（状态映射、错误码文案与 OpenAPI 响应声明）。
- 配置：`config/development.yaml`、`config/production.yaml`、`config/configuration-reference.yaml`。
- 测试：`tests/precision_speed_results_http.rs` 删除开关用例，撤回用例改为单部署验证「公开可见 → 撤回退出投影」。
- 客户端可观察变化：同一次预览、发布或比较请求在原先配置为假的部署上由 `403` 变为正常 `200`。这是行为放宽，不是收紧。
- 小程序仓无影响：客户端不读这两个开关，也只按 `code` 判断临时不可用。
