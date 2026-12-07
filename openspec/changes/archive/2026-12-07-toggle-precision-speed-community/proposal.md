# Proposal

## Why

用户裁定：「前端：关了禁用社区入口和社区相关内容；后端，整组路由不可用。」社区目前随标准启动无条件挂载，部署没有任何办法说「这个部署不提供社区」；唯一的近似手段是去掉应用的 `product`，但那会连候选与成绩一起停掉。需要一个默认开启、一个开关拿掉整个模块的部署级决定，前后端各一处、构建与部署时同值。

## What Changes

- 新增 `settings.products.precision_speed.community.enabled`（环境变量 `PS_COMMUNITY_ENABLED`，默认 `true`）。配置块只有这一个键。
- 关闭时 `src/app.rs` 不注册 `/api/v1/apps/{app}/precision-speed/community/**` 整组路由，请求得到 `404`；启动不装配社区运行时。候选与成绩路由不受影响。
- 不用 `503`：`503` 表示临时故障，关闭表示这个部署没有这个资源。
- 不改社区内部业务逻辑，不在 handler 里加判断；开关只回答「有没有社区模块」，不是社区内的功能开关。
- OpenAPI 由 `cargo api-docs` 静态生成，仍列出全部社区路径；在标签说明、`docs/api/README.md` 与 `docs/architecture.md` 写明部署可整组关闭。
- 小程序仓（另一工位）：源码常量 `communityEnabled`（`src/platform/wechat/community-env.ts`）。不做成环境变量，因为 `app.json` 的宏求值读不到 `import.meta.env`。`false` 时 `app.json` 与运行期底栏一起去掉「社区」、说明页不显示举报处理入口、没有跳转进入 `pages/community/*`。与 Hub 的 `PS_COMMUNITY_ENABLED` 必须同值，两边不做运行期同步。

## Capabilities

### Modified Capabilities

- `precision-speed-community`：新增「社区模块的部署级开关」要求。该能力的主规格在 `openspec/specs/precision-speed-community/spec.md`，父变更 `add-precision-speed-community` 尚未归档；本变更只新增一条独立要求，不改写父变更的增量。

## Impact

- Hub 代码：`src/miniapps/precision_speed/startup.rs`（`CommunitySettings` 与 `Startup::community_enabled`）、`src/app.rs`（路由装配与 `before_run` 按开关跳过）、`src/openapi.rs`（标签说明）、`src/app/startup_tests.rs`（登记与 `404` 用例）。
- 配置：`config/development.yaml`、`config/production.yaml`、`config/configuration-reference.yaml`。
- 文档：`docs/api/README.md`、`docs/api/openapi.json`、`docs/architecture.md`、`docs/wiki/precision-speed.md`、`docs/wiki/status.md`。
- 客户端可观察变化：默认部署无变化；`PS_COMMUNITY_ENABLED=false` 的部署里社区整组路径由原有响应变为 `404`。
- 社区游标签名秘密已由 `unsign-pagination-cursors` 变更整体删除（与本变更同批合入），本变更不涉及任何社区秘密。
