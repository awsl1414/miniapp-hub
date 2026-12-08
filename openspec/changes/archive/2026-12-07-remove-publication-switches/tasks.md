# Tasks

## 1. 删除开关与拒绝分支

- [x] 1.1 删除 `ResultsSettings.leaderboard_enabled`、`comparison_enabled` 及默认值，`results` 配置段只留 `reporting_enabled` 与数值政策；同时删除 `config/development.yaml`、`config/production.yaml` 的两个键与 `PS_RESULTS_LEADERBOARD`、`PS_RESULTS_COMPARISON`。
- [x] 1.2 删除 `production/mod.rs` 中 `publication_preview`、`publish`、`comparison` 的三处开关判断，以及 `Failure::LeaderboardDisabled`、`ComparisonDisabled`；`withdraw` 不加任何判断，只改注释说明撤回不受部署开关影响。
- [x] 1.3 删除控制器的 `403` 状态映射与 `leaderboard_disabled`／`comparison_disabled` 文案，删除对应三条 OpenAPI 响应声明，并重写 `withdraw` 的接口描述。

## 2. 测试与配置校验

- [x] 2.1 `tests/precision_speed_results_http.rs`：删除开关用例，测试设置不再写这两个键；撤回用例改为单部署验证公开后榜单可见、撤回后退出投影。
- [x] 2.2 `startup.rs` 的默认值用例改为只断言 `reporting_enabled` 默认接收，不再断言两个已删除的开关。
- [x] 2.3 跑 `cargo loco config-check` 确认把两个键写进配置会被拒绝（未知键）。

## 3. 文档与生成物

- [x] 3.1 重写 `config/configuration-reference.yaml` 的开关说明块与快速决策表。
- [x] 3.2 同步 `docs/wiki/status.md`、`docs/wiki/precision-speed.md`、`docs/api/README.md`、`docs/miniapps/precision-speed/dispatch-plan.md`、`docs/miniapps/precision-speed/t16-design-reconcile-report.md`，并在 `docs/miniapps/precision-speed/decisions-2026-12-02.md` 的 D-10 下写明结论。
- [x] 3.3 运行 `cargo api-docs` 重新生成 `docs/api/openapi.json`，确认不再出现两个错误码与两个配置键。
- [ ] 3.4 小程序仓：确认客户端没有读取这两个开关，只按 `code` 判断临时不可用，并在该仓记录无需变更的依据。
