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

## 小程序会话回归

`platform/sessions/` 需按 `seq` 顺序整体运行。P0 覆盖两应用登录签发、当前身份、双向跨应用查询和撤销拒绝、拒绝后原会话仍有效，以及成功撤销、撤销后查询和重复撤销。P1 覆盖缺少凭据、应用未知或停用、无效及复用登录码、额外身份字段、空登录码和不支持的媒体类型。每个请求检查状态、`no-store`、请求 ID 回传与认证挑战；有正文的请求检查公开 JSON，撤销成功检查空正文。事务、并发、配额和微信协议细节仍由 Rust 测试覆盖。

在仓库根目录为本机或 CI 的测试角色准备独立数据库 `miniapp_hub_bruno_implementation_test`，允许创建 schema。通过本机环境或 CI secrets 显式提供 `TEST_DATABASE_URL`，不要用开发、生产或共享测试库。启动专用入口：

```sh
cargo run --locked --example bruno_sessions
```

它使用真实 Loco 路由、中间件和 PostgreSQL，只替换微信兑换和密钥读取。`bruno-a` 和 `bruno-b` 启用，各自使用一次性合成码 `bruno-login-a` 和 `bruno-login-b`，兑换结果故意使用相同的合成 OpenID；`bruno-c` 已登记但停用。`bruno-invalid` 无效。此入口只绑定 `127.0.0.1`，默认由系统分配端口并打印实际地址；也可用 `BRUNO_PORT=5150` 指定端口。普通应用二进制没有启用此替身的配置。

另开终端，从仓库根目录运行两个文件夹（将 `PORT` 替换为入口打印的端口）：

```sh
mkdir -p target/bruno
cd tests/bruno
npx --yes --package=@usebruno/cli@latest bru run smoke platform/sessions \
  --env local --env-var baseUrl=http://127.0.0.1:PORT --noproxy --bail \
  --reporter-json ../../target/bruno/sessions.json \
  --reporter-skip-all-headers --reporter-skip-body
```

令牌从登录响应写入本轮的 Bruno 运行变量，不写入共享环境。不要并行执行，不要仅运行依赖登录的单个请求，也不要使用 `--verbose`。核对执行摘要：应有 24 个请求、48 个测试、22 个 `assert` 块断言通过，无失败或跳过。完成后用 Ctrl+C 停止入口并清理本轮专用 schema；每次重跑前重新启动入口，以重置一次性码和数据库隔离空间。若进程被强制终止，可能在专库留下一份 `bruno_` 开头的独立 schema；新一轮不会复用它。此回归不验证真实微信或小程序真机。

## 目录与维护

- `bruno.json` 定义集合。`environments/` 存放可共享的环境配置，请求通过 `{{baseUrl}}` 读取目标地址。
- `smoke/` 存放快速、无副作用的探针用例。新增业务用例时，平台接口放入 `platform/<模块>/`，小程序接口放入 `miniapps/<应用>/`。
- 每个请求单独维护一个 `.bru` 文件，文件名使用短横线分隔的动词和资源名。按 [OpenAPI](../../docs/api/openapi.json) 设置请求结构，按 OpenSpec 验收场景断言业务行为。接口变更时，在同一个 PR 更新受影响的用例。
- 需要写入数据的回归用例使用隔离的测试环境和数据。凭据通过本机密钥或 CI secrets 注入。运行报告放在 `target/bruno/` 或作为 CI 产物保存，含认证数据的用例应省略报告中的请求与响应头和正文。
