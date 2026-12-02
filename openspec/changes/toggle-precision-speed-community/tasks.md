# Tasks

## 1. Hub 路由装配

- [x] 1.1 `startup.rs` 新增 `CommunitySettings { enabled }`（默认 `true`）与 `Startup::community_enabled`；`config/development.yaml`、`config/production.yaml` 增加 `community.enabled: <%= get_env(name="PS_COMMUNITY_ENABLED", default="true") %>`。
- [x] 1.2 `src/app.rs`：`routes` 按开关决定是否登记社区整组路由；`before_run` 关闭时跳过社区运行时装配，不读游标签名秘密。
- [x] 1.3 `src/app/startup_tests.rs`：缺省登记社区路径；关闭时不登记任何社区前缀路径，`GET/POST /posts`、`GET /me/context` 走真实 axum 路由返回 `404`。
- [x] 1.4 `src/openapi.rs` 标签说明写明部署可整组关闭；运行 `cargo api-docs` 同步 `docs/api/openapi.json`。

## 2. 配置与文档

- [x] 2.1 `config/configuration-reference.yaml`：新增 `community.enabled` 键、小程序构建期键 `VITE_PRECISION_COMMUNITY_ENABLED` 与快速决策表一行。
- [x] 2.2 `docs/architecture.md`「运行与配置」写明部署级模块开关及其与 D-10 的区别；`docs/api/README.md` 社区分册改为「随标准启动挂载，可整组关闭」。
- [x] 2.3 `docs/wiki/precision-speed.md` 新增「关闭社区模块」（前置、字段、命令、预期、失败判断、恢复）；`docs/wiki/status.md` 社区条目补开关。

## 3. 小程序仓（另一工位）

- [ ] 3.1 `env.d.ts` 声明 `VITE_PRECISION_COMMUNITY_ENABLED`；`.env.example` 写明默认开启及必须与 `PS_COMMUNITY_ENABLED` 同值。
- [ ] 3.2 `src/platform/wechat/navigation.ts` 的 `tabBarItems` 按 `VITE_PRECISION_COMMUNITY_ENABLED !== 'false'` 过滤掉社区项，`app.vue` 的 `tabBar.list` 随之只剩三项；`tests/support/clean-env.ts` 的键清单补该键。
- [ ] 3.3 说明页举报处理入口与所有 `openPage({ path: 'pages/community/...' })` 调用点按同一常量隐藏或确认不可达；`pages/moderation/*` 里 `selectTab('community')` 的返回目标改为可用 tab。
- [ ] 3.4 验证：`VITE_PRECISION_COMMUNITY_ENABLED=false` 构建后 `app.json` 的 `tabBar.list` 只有 3 项；`pnpm typecheck && pnpm build && pnpm spec && node --test tests/`。

## 4. 收尾

- [ ] 4.1 两端同值验收：Hub `PS_COMMUNITY_ENABLED=false` 与小程序 `VITE_PRECISION_COMMUNITY_ENABLED=false` 同时生效时，小程序不发起任何 `/community/**` 请求，手工请求整组路径 `404`。
- [ ] 4.2 归档前 `openspec validate --all --strict` 通过；本变更独立于父变更 `add-precision-speed-community`，可先行归档。
