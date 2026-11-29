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

## Precision Speed 社区文字回归

使用独享的本机 PostgreSQL 测试库 `miniapp_hub_community_text_test` 或工作区回归库 `miniapp_hub_test`。显式传入指向 `127.0.0.1` 的 `TEST_DATABASE_URL`，测试角色需要创建和删除独立 schema 的权限。

```sh
cargo run --locked --example bruno_precision_speed_community
```

此入口只监听回环，打印实际端口；也可以通过 `BRUNO_PORT` 指定端口。它启用两个合成应用，复用 Hub 会话，只替换微信兑换、文字审核及业务时钟。普通应用未装配该能力，不注册社区路由。每轮从登录开始，令牌只保存在 Bruno 本次运行变量里。

```sh
mkdir -p target/bruno
cd tests/bruno
npx --yes --package=@usebruno/cli@latest bru run miniapps/precision-speed/community/text \
  --env local --env-var baseUrl=http://127.0.0.1:PORT --noproxy --bail \
  --reporter-json ../../target/bruno/community-text.json \
  --reporter-skip-all-headers --reporter-skip-body
```

预期 24 个请求、48 个测试、24 个状态断言通过，无跳过。套件覆盖游客、作者、同应用他人和跨应用会话，验证三种作者视图、审核失败、版本重提、回复及删除。退出入口后清理本轮 schema；重跑前重启入口。并发和回执回滚由 `cargo test --locked --test precision_speed_community_text` 验证。

## Precision Speed 社区举报与维护回归

沿用社区文字回归的独享 PostgreSQL，在仓库根目录单独启动带合成维护角色的入口：

```sh
BRUNO_COMMUNITY_SUITE=moderation cargo run --locked --example bruno_precision_speed_community
```

在 `tests/bruno/` 中沿用上节的回环地址、环境和脱敏报告参数，将套件改为 `miniapps/precision-speed/community/moderation`，报告名改为 `community-moderation.json`。预期 19 个请求、38 个测试、19 个状态断言通过，无跳过。套件自行登录和创建数据；合成角色只在本轮隔离 schema 中预置。角色撤销、作者删除与下架竞态、事务回滚及到期拒读由 `cargo test --locked --test precision_speed_community_moderation` 验证。

## 目录与维护

- `bruno.json` 定义集合。`environments/` 存放可共享的环境配置，请求通过 `{{baseUrl}}` 读取目标地址。
- `smoke/` 存放快速、无副作用的探针用例。新增业务用例时，平台接口放入 `platform/<模块>/`，小程序接口放入 `miniapps/<应用>/`。
- 每个请求单独维护一个 `.bru` 文件，文件名使用短横线分隔的动词和资源名。按 [OpenAPI](../../docs/api/openapi.json) 设置请求结构，按 OpenSpec 验收场景断言业务行为。接口变更时，在同一个 PR 更新受影响的用例。
- 需要写入数据的回归用例使用隔离的测试环境和数据。凭据通过本机密钥或 CI secrets 注入。运行报告放在 `target/bruno/` 或作为 CI 产物保存，含认证数据的用例应省略报告中的请求与响应头和正文。
