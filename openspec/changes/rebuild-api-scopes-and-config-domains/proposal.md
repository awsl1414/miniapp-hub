# Proposal

## Why

现行 API 作用域只有一条轴：URL 里看不出「这段资源属于谁」，也看不出「什么配置决定它可用」。

- `/api/v1/apps/{app}/me` 在应用根下，而 `/api/v1/apps/{app}/precision-speed/me/results` 又在产品内，`/me` 出现二义：前者是平台身份，后者是产品成绩。客户端没法只看 URL 判断归属。
- OpenAPI 分组按交付批次长出（`platform`、`precision-speed`、`precision-speed-community`、`precision-speed-results`、`demo-b`）。批次是历史，不是启停条件；`platform` 一个分组里混着应用启用即有的会话、要 `profile_privacy` 的资料、要独立开关的手机号与头像。
- 配置上 `capabilities.*` 默认全关：新小程序接入要逐项点亮，漏写一项就是静默 404。同一块里又把「开关」和「内容」混在一起（`profile_privacy` 既是开关，又要求 `version` 与 `purposes` 写满），内容校验失败会直接拒启。
- 结果是三件事共用一条表达：归属、门、认证。任何一项变化都会推动另外两项。

本次变更冻结目标态契约与配置模型，供后续实施工位按图施工；不改任何运行期行为。

## What Changes

- **URL 第一段永远是模块名**：`/api/v1/apps/{app}/<module>/**`，模块是保留名 `platform` 或已登记产品键。平台整体下移 `/platform`，其下再按能力分 `auth`、`profile`、`privacy`、`phone`、`avatar`、`files`，加能力发现 `capabilities`。
- **分组 = 门**：每个 OpenAPI 分组用 `x-gate` 标注唯一启停门，闭集十个符号；同组内所有操作共用同一个门与同一种失败形态（`404` 或 `503`）。分组不再表达交付批次。
- **认证回到操作级**：`security` 逐操作声明，匿名写成 `[]`，不再靠「分组默认需要登录」推断。
- **配置域方案 D**：`platform.auth`、`platform.content_safety`、`platform.customer_service`、`platform.profile.{privacy,phone,avatar}`、`files` 各有一个 `enabled`，默认 `true`；每个域对应一个 API 模块。
- **默认全开、缺依赖跳过**：依赖不满足时跳过该域并记 `warn` 的 `capability_skipped`，不拒启。只有写错的配置键与互相矛盾的声明才拒启。
- **不保留兼容**：旧 `capabilities.*` 键删除，写入旧键启动失败并列出新键路径；旧路径返回 `404`，不留别名与重定向。
- **新增能力发现** `GET /platform/capabilities`，返回当前应用实际装配的能力与模块清单。
- **资源语义修正**：配图走「预留—就绪—取消」、帖子修订用 `/revisions`、比较退出榜单子资源、私有文件走「预留—上传—读取」、`demo-b` 改名为 `miniprogram-demo`。
- **服务间回调册不变**：`/webhooks/wechat/apps/{app}` 仍是唯一微信回调入口，不进客户端册。

## Capabilities

### New Capabilities

- `api-scopes`：模块化 URL、分组 = 门、操作级认证、旧路径 `404`。
- `platform-configuration`：配置域方案 D 的默认全开、显式关闭、缺依赖降级与旧键拒启。
- `capability-discovery`：`GET /platform/capabilities` 的响应形状、门与降级语义。

### Modified Capabilities

无。本变更只冻结契约与配置模型，运行期行为由后续批次变更。

## Impact

- **设计文件**：`docs/api/api-design.yaml` 是唯一 API 真相源，`docs/api/api-scope-design.md`、`docs/platform-configuration-domains.md`、`docs/platform-capability-roadmap.md` 解释理由与状态。
- **实现**（本变更不写代码）：`src/platform/settings.rs` 的 `Capabilities` 结构、`src/openapi.rs` 的分组、各模块 `routes()`、`src/telemetry/log.rs` 新增平台域事件。
- **验收工具**：`scripts/check-api-design.py` 核对设计目标态与生成物；`make openapi-target` 列出差异并导出 `target/api/api-design.json`；`make openapi-check` 在实施完成后要求零差异。
- **客户端**：前端与 Bruno 集合要按新路径改一次；`operationId` 全部改成点号命名空间，代码生成与调用点需要同步。
- **不涉及**：数据库结构、错误信封 `{code,message,details}`、分页形状、幂等键语义、状态码集合。
