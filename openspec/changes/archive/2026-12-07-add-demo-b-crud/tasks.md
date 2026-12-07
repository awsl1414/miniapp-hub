# Tasks

## 1. 目录结构约定

- [x] 1.1 在 `src/miniapps/mod.rs` 写明三层职责（业务模块 / 控制器 / DTO·模型·迁移）、内部按应用业务切分而不追求跨应用同层，以及四处接入登记点。
- [x] 1.2 写明没有必须实现的 trait 及理由；写明共同点上提 `src/platform/` 的判据，并说明请求解析与错误信封为何留在各控制器。
- [x] 1.3 核对 Precision Speed 现有结构，确认不因对称而调整目录；只在文档中记录两种形状并存是预期。

## 2. 测试小程序 `demo-b`

- [x] 2.1 在 `src/platform/applications/products.rs` 增加 `Product::DemoB` 与 `demo-b` 声明值；配置参考同步 `product` 的合法值。
- [x] 2.2 新增 `demo_b_items` 表与迁移（`id`、`app_id` 外键级联、`title` 80 字符约束、`done` 默认 false、`app_id` 索引），并在 `migration/src/lib.rs` 登记。
- [x] 2.3 实现 `src/miniapps/demo_b/items.rs`：标题裁剪与长度判定、按应用列出/读取/创建/更新/删除，所有过滤都带 `app_id`。
- [x] 2.4 实现 `src/controllers/miniapps/demo_b.rs`：五个入口、应用门先于会话、公共错误信封、指定状态码；在 `src/app.rs` 注册 `routes()`。
- [x] 2.5 在 `ROUTE_POLICIES` 声明 `no_store` 与 `timeout_as_unavailable`，并说明不需要重复声明 `normalize_errors` 的依据。
- [x] 2.6 登记 OpenAPI 标签与五个操作，运行 `cargo api-docs` 更新 `docs/api/openapi.json`。

## 3. 验证

- [x] 3.1 `tests/requests/demo_b.rs`：CRUD 闭环、401、404（应用门/非 UUID/已删除）、422（标题、未知字段、空 PATCH、多余查询键）、415、400、跨应用隔离与行归属断言。
- [x] 3.2 Bruno 套件 `demo-b`：登录、空列表、创建、列表、单条、更新、删除、删除后 404、未认证、跨产品应用键、非 UUID、空 PATCH、多余查询键、非法标题/未知字段、415、跨应用读取；`tests/bruno/run.py` 增加套件并同步期望计数。
- [x] 3.3 `cargo loco routes` 能看到五个入口；`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`、`cargo test --workspace --locked` 通过。
- [x] 3.4 `openspec validate --strict` 通过。

## 4. 文档

- [x] 4.1 新增 `docs/wiki/demo-b.md`：说明它是测试靶子、登记片段、能力选择、五个接口的请求与预期、跨应用隔离、失败判断、Bruno 用法与停用方式；在 `docs/wiki/README.md` 挂入口。
- [x] 4.2 更新 `config/configuration-reference.yaml` 的 `product` 合法值与本地登记示例。
- [x] 4.3 在 `tests/bruno/README.md` 增补套件行与请求数。
