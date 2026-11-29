# Bruno 接口测试

Miniapp Hub 在后端仓库维护一个 Bruno 集合，通过真实 HTTP 请求验证运行中的服务。首批冒烟请求覆盖 `GET /_health` 和 `GET /_readiness`，检查状态码、响应体和请求 ID。模型、事务和受控依赖测试由 Rust 测试覆盖。

## 本地运行

在仓库根目录启动应用和 PostgreSQL，再从集合目录运行冒烟测试。

```sh
docker compose up --build --wait
cd tests/bruno
npx --yes --package=@usebruno/cli@latest bru run smoke --env local --bail
```

Bruno 桌面端可直接打开 `tests/bruno/`，选择 `local` 环境并运行 `smoke`。该环境默认连接 `http://127.0.0.1:5150`。如果服务改用 `15150` 端口，在 CLI 命令末尾加上 `--env-var baseUrl=http://127.0.0.1:15150`。使用 Bruno MCP 时，将集合目录的绝对路径作为 `collectionPath`，执行时选择 `local` 环境。[Bruno CLI](https://docs.usebruno.com/bru-cli/run/overview) · [Bruno MCP](https://github.com/usebruno/bruno-mcp#tools)

## 目录与维护

- `bruno.json` 定义集合。`environments/` 存放可共享的环境配置，请求通过 `{{baseUrl}}` 读取目标地址。
- `smoke/` 存放快速、无副作用的探针用例。新增业务用例时，平台接口放入 `platform/<模块>/`，小程序接口放入 `miniapps/<应用>/`。
- 每个请求单独维护一个 `.bru` 文件，文件名使用短横线分隔的动词和资源名。按 [OpenAPI](../../docs/api/openapi.json) 设置请求结构，按 OpenSpec 验收场景断言业务行为。接口变更时，在同一个 PR 更新受影响的用例。
- 需要写入数据的回归用例使用隔离的测试环境和数据。凭据通过本机密钥或 CI secrets 注入。运行报告放在 `target/bruno/` 或作为 CI 产物保存，含认证数据的用例应省略报告中的请求与响应体。
