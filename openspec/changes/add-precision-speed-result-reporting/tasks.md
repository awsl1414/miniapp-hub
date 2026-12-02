# Tasks

## 1. 私存与权属

- [ ] 1.1 实现配置读取与严格校验（`settings.products.precision_speed.results`）、规范摘要、可读截止、默认开启的上报开关及原动作模型；定向单测字段、时窗、开关关闭不落库、异摘要和未确认。
- [ ] 1.2 提供同应用游客签发、私存/读删与短票逐条认领；在隔离专库以独立连接验原键、账号竞争、关闭开关围栏、不可改绑、跨应用无泄露、已到期断读与事务回执。补开关关闭与保存先后、写先/关闭先与重新开启不复活；不把完全重构的合法请求列为后端可辨原物理轮次的断言。
- [ ] 1.3 上报开关改为部署配置：`settings.products.precision_speed.results.reporting_enabled`（环境变量 `PS_RESULTS_REPORTING`，默认 `true`）；关闭时保存路径在开启事务前直接返回 `{outcome:"disabled"}`，不写任何行、不占原动作键。不提供用户级开关接口，也不持久化用户级上报偏好。
- [ ] 1.4 新增删除迁移：撤除 `precision_speed_result_notices`、`precision_speed_result_purposes`、`precision_speed_result_policies`、`precision_speed_result_registrations` 及私有结果行的 `consent_generation`、`consent_revision` 列。删除 `production/registry.rs` 的 `admission()`／`ApprovedPolicy`／`registration()` 及因缺登记返回 `Unavailable` 的路径。
- [ ] 1.5 撤除用户级上报开关（2026-12-02 用户裁定：上报由部署配置控制，用户无权关闭）：删除 `GET/PUT /me/results/reporting` 路由与 `receipts/reporting` 查证分支、`production` 层的 `reporting_preference`／`set_reporting_preference`／`reporting_receipt`、`registry.rs` 的开关读取、`results/preference.rs` 域模型、`private_store` 的 `Target::Preference` 与 `set_reporting`；新增可回退迁移 `m20261202_040000_drop_precision_speed_result_reporting_prefs` 撤表（down 按原定义重建），供已按 030000 建过表的库收敛。

## 2. 公开与消费者

- [ ] 2.1 合成数据先验证最小公开投影、排序游标及匿名比较，覆盖 19/20、同分、排本轮、到期/撤回/删除；接私存当前版预览和明确确认，隔离验证竞态及原回执；覆盖 `leaderboard_enabled`／`comparison_enabled` 关闭时的 403 与本人撤回仍可用。
- [ ] 2.2 只提供已确认本人私存、精确私存令牌和权威摘要/口径；定向测串 app、旧私存版和撤榜不推进私存版。附件登记及不可变 userShared 投影由社区接缝验证。
- [ ] 2.3 正式接线后生成 OpenAPI，按变动跑受影响 Bruno；更新使用/隐私/状态页和两仓合同对照；不做双仓联调。
  - 进度（本工位）：成绩/榜单 9 条路径、11 个操作已进 `docs/api/openapi.json` 与使用页；路由与错误语义见 `docs/wiki/precision-speed.md#成绩与榜单接口`。四表登记合同与旧 `reporting-consent`／`consentRevision`／`403 consent_required` 已于 2026-12-02 作废，当前运行代码与 OpenAPI 仍按旧合同，待 1.3／1.4 改造。Bruno 与双仓合同对照未完成，任务保持未勾。

## 3. 外部未验

- [ ] 3.1 经授权核正式隐私政策、合法登录、配置值与清理作业；缺证据不新增写。前端自己的最短测试与用户手测交接另记，不作为当前已过证据。

## 候选验收记录

- `05ce42f`：成绩比较改为同部署、同应用、同站及同方法读取。原查询受 1,026 条其他口径数据影响而不可用；修改后 19 条有效样本返回两个 `null`，20 条返回下载 60、上传 40。隔离 PostgreSQL 成绩组 43 项通过，含合法升级/降级、拒绝单边改标、两个物理连接的缓存计划复用、公开确认与撤回竞态以及原回执。单口径超过 1,024 行仍明确不可用，不截尾计算百分位。迁移未写入标准登记；真实用途登记、公开 HTTP、生产容量和 SQL 聚合未验，不代签 2.1。
- Hub `d04785a`（成绩净迁 `74fd1d8`）：在 B2 标准候选之后追加四份成绩迁移，干净库、已有 B2 账本升级、降四条再升级，以及脏旧成绩原子拒绝均在独享 PostgreSQL 验证。成绩/B2/迁移定向分别 43/45/3 项通过，Bruno 共 49 请求通过，两册 OpenAPI 不变。未接标准成绩路由或启用写入权威；生产库存、停旧排空和迁移锁预算仍待验。
- Hub `d846bf6`：新增隔离验证的三用途登记结构，独立批准历史、明确否定、应用政策与私存来源，不带生产批准数据。登记 3 项、成绩邻接 43 项通过，实际 PostgreSQL 见证应用锁与首次建槽、更新竞争；数据面与批准写者按隔离角色分权。`111000` 未登记进标准账本；真实写入资格、时钟、认证和路由仍未验。
- Hub `a6ede6a`：以实际登记 SQL 在同一只读快照验证原公开材料、原批准终止和独立比较用途。47 项成绩用例及 6 项迁移用例通过；缺证、断链与坏材料不会被误报为空，撤销后新快照退出样本，旧快照仍一致。本窗未启标准路由或生产批准；写入侧精确凭据与同事务批准、真实时源仍待验。
- Hub `4e7c651`：成绩保存与发布确认改为只消费 PostgreSQL 的真实登记写适配器。同一事务按应用锁、精确会话/游客、主体、原动作与公开槽加锁，最后采时点复核政策、批准、同意、凭据和期限。独享 PostgreSQL 三条物理连接验证阻塞关系，成绩 50 项、迁移 6 项、lib 275 项通过。模块仍在 `cfg(test)`，无 HTTP、真实政策签核或可信时源；标准账本登记与生产启用仍待后续窗口。
- 小程序 `d69a64d`：匿名排行页及主动确认的独立比较，85 项相关合成测试与 1 项实际编译 Web 离线交互通过。固定发行无匿名出站端口，不出站也不调用旧云；真实比较登记、原回执及本机轮次接线未验，不是 Hub 或双仓运行证据。

## Workflow follow-up

收口后独立审本仓本轮全部差异，再由协调者核对双仓文档和未验；达到变更验收后同步主规格、归档。
