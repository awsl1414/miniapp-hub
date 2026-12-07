# Spec Delta

## ADDED Requirements

### Requirement: 上榜与匿名比较不设部署开关

公开上榜与匿名比较 MUST 是产品直接功能，不得由部署配置开关决定是否可用。`GET /me/results/{resultId}/publication-preview`、`PUT /me/results/{resultId}/publication` 与 `POST /leaderboard/comparisons` MUST 在任何部署上都可用，只受本人权属、成绩版、私存有效期、168 小时公开窗口与请求自身合法性约束；这些路由 MUST NOT 返回 `403 leaderboard_disabled` 或 `403 comparison_disabled`。`settings.products.precision_speed.results` 只接受 `reporting_enabled` 与数值政策，写入已删除的键 MUST 被配置预检拒绝。撤回 MUST 始终可用：本人撤回自己已公开成绩不受任何部署开关或配置影响。`reporting_enabled` 只决定是否接收上报，MUST NOT 影响发布、榜单读取、比较或撤回。

#### Scenario: 配置无法挡住发布与比较

- **WHEN** 部署配置的 `results` 块只含 `reporting_enabled` 与数值政策，未提及任何公开开关
- **THEN** 公开预览返回当前版状态与 `publicationRevision`，确认发布返回 `200` 回执，匿名比较返回样本数与百分位（不足 20 条时两个百分位为 `null`），三者都不出现 `403`

#### Scenario: 写入已删除的公开开关

- **WHEN** 部署配置在 `settings.products.precision_speed.results` 写入 `leaderboard_enabled` 或 `comparison_enabled`
- **THEN** 配置预检与启动以「平台设置格式无效」失败，不静默忽略该键，也不退化成隐藏榜单

#### Scenario: 关闭上报不挡住公开与比较

- **WHEN** 部署把 `reporting_enabled` 设为 false 后请求公开预览、确认发布、读榜单或匿名比较
- **THEN** 新上报仍返回 `{outcome:"disabled"}` 且不落库；预览、发布、榜单读取、比较与撤回按各自记录与期限继续可用

#### Scenario: 撤回结果不依赖配置

- **WHEN** 本人撤回一条已公开成绩，且该部署的配置项没有变化
- **THEN** 返回 `200` 回执、状态为 `withdrawn`，该条在下一次榜单读取中不再出现
