# Spec Delta

## ADDED Requirements

### Requirement: 社区模块的部署级开关

Hub SHALL 以 `settings.products.precision_speed.community.enabled`（环境变量 `PS_COMMUNITY_ENABLED`，默认 `true`）决定是否登记社区整组路由。关闭时 Hub SHALL NOT 注册任何 `/api/v1/apps/{app}/precision-speed/community/**` 路径，请求 SHALL 返回 `404`，且启动 SHALL NOT 为社区装配运行时。该开关 SHALL NOT 用于社区内部的单项功能；候选与成绩路由 SHALL 不受影响。小程序 SHALL 以同值的源码常量 `communityEnabled`（`src/platform/wechat/community-env.ts`，不是环境变量）决定是否包含社区 tab、`app.json` 的 `tabBar.list`、说明页的举报处理入口与所有 `pages/community/*` 跳转，关闭时 SHALL NOT 发出任何 `/community/**` 请求；两端不做运行期同步。

#### Scenario: 关闭后整组路径不存在

- **WHEN** 部署以 `PS_COMMUNITY_ENABLED=false` 启动，客户端请求公开列表、发帖、`/me/context`、话题或任一配图路径
- **THEN** 每个请求返回 `404` 与通用错误信封，不是 `503`、`403` 或 `401`；同一次启动里候选与成绩路径的行为不变。

#### Scenario: 缺省即开启

- **WHEN** 配置里不写 `community`
- **THEN** 社区整组路由按原有规则登记并对外提供，行为与本变更前一致。

#### Scenario: 小程序按同值关闭构建

- **WHEN** 把小程序仓的 `communityEnabled` 改为 `false` 后构建小程序
- **THEN** tabBar 只有测速、排行、说明三项，说明页没有举报处理入口，没有任何跳转进入 `pages/community/*`，运行期不发出 `/community/**` 请求。
