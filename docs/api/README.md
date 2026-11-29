# API 文档

## 生成和预览

```sh
cargo api-docs
npx --yes @scalar/cli@latest document serve docs/api/openapi.json --watch
```

`cargo api-docs` 从 Rust 源码导出 OpenAPI 3.1 JSON。导出和浏览文档均无需启动 Loco 或连接 PostgreSQL。接口变更时，将生成的 [`openapi.json`](openapi.json) 随 Rust 源码一起提交。[Scalar CLI 文档](https://scalar.com/tools/cli/getting-started)

当前导出包含小程序会话的登录、当前用户查询和会话撤销操作，以及共享的 `ApiError` 定义。Loco 的 `/_ping`、`/_health` 和 `/_readiness` 由部署系统使用。

## 新增接口

1. 用 Loco 注册 `/api` 下的接口。在 handler 上使用 `#[utoipa::path]` 声明 HTTP 方法、完整路径、参数和响应。平台能力使用 `platform` 标签，Precision Speed 接口使用 `precision-speed` 标签。
2. 请求和响应 DTO 从 `utoipa::ToSchema` 生成 schema。分页响应引用具体的 `Page<T>` 类型。错误响应可用 `(status = 404, response = ApiError)` 引用共享定义，其中 `x-request-id` 是响应头。
3. 将标注后的 handler 放入 [`ApiDoc` 的 `paths(...)`](../../src/openapi.rs) 清单，再运行 `cargo api-docs` 更新 JSON。接口行为和验收场景继续记录在 OpenSpec。

CI 使用 `cargo api-docs --check` 检查导出文件是否同步。请求测试通过 `TEST_DATABASE_URL` 连接独立测试库，并比较 `/api` 及其子路径上实际注册的 HTTP 方法和路径与 OpenAPI 操作。两边有遗漏或多余的操作时，测试都会失败。

修改接口行为时，按 OpenSpec 验收场景补充或更新适用的 Bruno 用例，并与接口和 OpenAPI 一起提交。通过运行中的服务检查状态码、稳定错误码和关键响应字段。[Bruno 用例目录与运行方式](../../tests/bruno/README.md)
