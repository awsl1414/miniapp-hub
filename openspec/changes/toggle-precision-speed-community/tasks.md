# Tasks

## 1. Hub 路由装配

- [x] 1.1 `startup.rs` 新增 `CommunitySettings { enabled }`（默认 `true`）与 `Startup::community_enabled`；`config/development.yaml`、`config/production.yaml` 增加 `community.enabled: <%= get_env(name="PS_COMMUNITY_ENABLED", default="true") %>`。
- [x] 1.2 `src/app.rs`：`routes` 按开关决定是否登记社区整组路由；`before_run` 关闭时跳过社区运行时装配。
- [x] 1.3 `src/app/startup_tests.rs`：缺省登记社区路径；关闭时不登记任何社区前缀路径，`GET/POST /posts`、`GET /me/context` 走真实 axum 路由返回 `404`。
- [x] 1.4 `src/openapi.rs` 标签说明写明部署可整组关闭；运行 `cargo api-docs` 同步 `docs/api/openapi.json`。

## 2. 配置与文档

- [x] 2.1 `config/configuration-reference.yaml`：新增 `community.enabled` 键、小程序开关 `communityEnabled` 的说明与快速决策表一行。
- [x] 2.2 `docs/architecture.md`「运行与配置」写明部署级模块开关及其与 D-10 的区别；`docs/api/README.md` 社区分册改为「随标准启动挂载，可整组关闭」。
- [x] 2.3 `docs/wiki/precision-speed.md` 新增「关闭社区模块」（前置、字段、命令、预期、失败判断、恢复）；`docs/wiki/status.md` 社区条目补开关。

## 3. 小程序仓（另一工位）

- [x] 3.1 `src/platform/wechat/community-env.ts` 声明源码常量 `communityEnabled`（默认 `true`）；`README.md` 与 `docs/product/precision-speed.md` 写明默认开启、关闭步骤及必须与 `PS_COMMUNITY_ENABLED` 同值。小程序仓 `884c7ea`。
- [x] 3.2 `src/platform/wechat/navigation.ts` 以纯函数 `tabBarItemsFor(communityEnabled)` 产出 `tabBarItems`，`app.json` 的 `tabBar.list` 与自定义底栏同源；关闭时只剩三项。小程序仓 `884c7ea`。
- [x] 3.3 说明页举报处理入口按同一常量隐藏；`selectTab('community')` 的调用方全在 `pages/community/*` 与 `pages/moderation/*` 内部，关闭后这些页面没有入口，返回目标无需改。小程序仓 `884c7ea`。
- [x] 3.4 验证：`tests/shell/community-switch.test.ts` 锁住纯函数的两个方向与真实构建的 `app.json`（与 `tabBarItems` 逐项一致）；常量翻成 `false` 时 `app.json` 的 `tabBar.list` 为 3 项。`pnpm typecheck` 0 错误，`pnpm build` 开关均成功，`node --test tests/` 673 / 658 pass / 14 fail / 1 skipped（失败集合与基线逐字相同）。小程序仓 `884c7ea`，合入 `20b89a1`。

## 4. 收尾

- [ ] 4.1 两端同值验收：Hub `PS_COMMUNITY_ENABLED=false` 与小程序 `communityEnabled = false` 同时生效时，小程序不发起任何 `/community/**` 请求，手工请求整组路径 `404`。
- [ ] 4.2 归档前 `openspec validate --all --strict` 通过；本变更独立于父变更 `add-precision-speed-community`，可先行归档。
