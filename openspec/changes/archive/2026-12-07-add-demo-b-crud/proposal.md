# Proposal

## Why

Bruno 全量测试和联调需要一个最小、干净、无外部依赖的 CRUD 靶子。现有唯一小程序的接口都带着测速、社区、成绩或微信凭证的业务前提，用它验证「请求解析 → 会话鉴权 → 表读写 → 状态码」这条通用链路时，失败原因难以归因：可能缺节点、缺审核、缺部署秘密，而不是被测的那段代码有问题。

同时，`src/miniapps/` 目前只有一个小程序，无法判断「目录结构」是按应用切分还是照抄唯一实现。加入第二个形状明显不同的应用，才能把约定写清楚：哪些属于平台、哪些留在应用、接入新应用要改哪几处。

## What Changes

- 新增测试小程序 `demo-b`：登记为一个普通应用，声明 `product: demo-b`，不开启任何需要微信凭证的平台能力。
- 新增 `items` 资源的最小 CRUD：`GET/POST /api/v1/apps/{app}/demo-b/items`、`GET/PATCH/DELETE /api/v1/apps/{app}/demo-b/items/{id}`，全部要求应用 Bearer 会话。
- 新增一张 `demo_b_items` 表，行带 `app_id`，所有读写都按路径解析出的应用过滤。
- 明确 `src/miniapps/<name>/` 与 `src/controllers/miniapps/<name>.rs` 的职责边界和接入登记点，写进 `src/miniapps/mod.rs` 的模块文档。
- 同步 OpenAPI、Bruno 套件与使用文档；`product` 的合法值从只有 `precision-speed` 变为两个。

## Capabilities

### New Capabilities

- `demo-b-crud`：测试小程序 `demo-b` 的条目增删改查、鉴权与应用隔离契约。

### Modified Capabilities

（无。`platform-runtime` 与 `miniapp-sessions` 的既有要求不变：`demo-b` 复用的是已登记的按应用解析与会话能力，不新增平台行为。）

## Impact

- 代码：新增 `src/miniapps/demo_b/`、`src/controllers/miniapps/demo_b.rs`、`src/dtos/demo_b.rs`、模型与迁移；登记点改动 `src/app.rs`、`src/controllers/miniapps/mod.rs`、`src/dtos/mod.rs`、`src/miniapps/mod.rs`、`src/models/`、`src/openapi.rs`、`src/platform/applications/products.rs`。
- 配置：应用登记写在部署的 `config/*.local.yaml`（本机为 `config/development.local.yaml`）；本变更更新配置参考里 `product` 的合法值。
- 测试：新增 `tests/requests/demo_b.rs` 与 Bruno 套件 `demo-b`；不改动 Precision Speed 的用例目录。
- 客户端可观察行为：仅新增一组路径。不涉及已有小程序的任何接口、状态码或响应形状。
- 小程序仓：无需变更。`demo-b` 是测试靶子，不发布给小程序客户端。
