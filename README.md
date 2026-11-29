# Miniapp Hub

基于 Rust、Loco 和 PostgreSQL 的多微信小程序后端。当前唯一的小程序是 Precision Speed，应用已提供运行探针和 API 文档生成能力。[架构文档](docs/architecture.md)

[功能使用 Wiki](docs/wiki/README.md)：按开发接入、日常运行和问题排查查找使用步骤与能力状态。

## 本地启动

使用 Compose 启动 API 和 PostgreSQL。

```sh
docker compose up --build --wait
curl -fsS http://127.0.0.1:5150/_readiness
```

也可以仅通过 Compose 启动数据库，再在主机上运行 Rust 应用。

```sh
docker compose up -d --wait postgres
cargo loco start
```

Compose 首次初始化数据库卷时会创建开发库 `miniapp_hub_development` 和测试库 `miniapp_hub_test`。本机可从 `.env.example` 复制 `.env`。Compose 自动读取 `.env`，在主机运行 Cargo 命令时可用以下方式导出变量。[环境变量模板](.env.example)

```sh
set -a
. ./.env
set +a
```

- `POSTGRES_PORT` 控制开发 PostgreSQL 的宿主机映射端口。调整它时，同步修改主机的 `DATABASE_URL`。不要将 Compose 测试库或模板里的 `TEST_DATABASE_URL` 用作写入测试目标。
- `APP_PORT` 控制 Compose 中应用的宿主机映射端口。在主机直接启动应用时，用 `PORT` 配置监听端口，默认 `5150`。

## 开发检查

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo api-docs --check
cargo test --workspace --locked
```

运行带写入的测试前，按 [验证环境](tests/README.md) 准备一次性回环专库并注入 `TEST_DATABASE_URL`。开发库启动后，可用 `cargo loco routes` 查看注册的路由。`/_health` 用于检查进程响应，`/_readiness` 检查 PostgreSQL 等运行时依赖。

### Bruno 接口测试

Bruno 集合位于 `tests/bruno/`。统一运行器在合成回环夹具上执行冒烟和业务回归，仅保留脱敏计数。[运行命令与用例目录](tests/bruno/README.md)

### 编辑器诊断

通过 rustup 使用项目 `rust-toolchain.toml` 声明的稳定工具链，其中包含 `rust-analyzer` 和标准库源码 `rust-src`。在 VS Code 中打开仓库根目录。如果编辑器诊断与下列 Cargo 检查结果不一致，可运行 `rust-analyzer: Restart server` 重新加载工作区和宏展开，再核对 Problems 面板中的诊断来源。[rust-analyzer 安装文档](https://rust-analyzer.github.io/book/installation.html)

```sh
rust-analyzer --version
cargo check --workspace --all-targets --all-features --locked
```

## 运维通知

[服务端维护通知](docs/server-notifications.md)说明会话清理告警、三渠道配置、自检与回退。

## API 文档

在项目根目录运行 `cargo api-docs`，将生成的 JSON 随接口变更一起提交。[OpenAPI 文件](docs/api/openapi.json) · [本地预览和接口标注](docs/api/README.md)

## 项目协作

rulesync 管理工程规则和代理技能。工程规则维护在 `.rulesync/rules/`，上游技能来源声明在 `rulesync.jsonc`，由 `rulesync.lock` 锁定。首次检出时运行以下命令，恢复技能并为 Claude Code 和 Codex 生成入口。

```sh
npm install -g rulesync@latest @fission-ai/openspec@latest
rulesync install --frozen
rulesync generate
```

- Loco 提供框架约定。Rust Skills 补充所有权、类型设计、错误处理和异步并发指导。
- Supabase PostgreSQL 技能用于 SeaORM 迁移、索引、连接池和查询诊断。
- CloudBase 技能用于涉及 `wx.cloud` 身份、云函数或 CloudBase Run 托管的任务。
- `api-design-principles` 用于设计和审查小程序 REST API 契约。

工作区使用 Rust 2024 edition。升级依赖时，采用项目兼容的最新稳定版本，同时更新依赖声明和 `Cargo.lock`。升级 `loco-rs` 时，将 `rulesync.jsonc` 中的 Loco 技能标签同步到 `Cargo.lock` 解析的版本。

修改技能来源后，运行 `rulesync install` 更新技能锁文件。修改规则或恢复技能后，运行 `rulesync generate`。用 `rulesync doctor --strict` 和 `rulesync generate --check` 检查配置及生成结果。

### 本机配置与工作树

`.env` 和各环境的 `.env.*` 覆盖文件用于本机，`.env.example` 随项目维护。可在 `.cargo/config.local.toml` 设置本机 Cargo 选项。Orca 创建工作树时会按 `.worktreeinclude` 复制已存在的本机 Cargo 配置、生成的代理技能和上游技能缓存。各工作树有独立的 `target/`。如果新工作树需要 Postgres MCP，请在该工作树配置其本机环境文件。[工作树同步清单](.worktreeinclude) · [Git 忽略规则](.gitignore)

### MCP

项目级 MCP 定义位于 `.rulesync/mcp.jsonc`。修改后运行 `rulesync generate`，为 Codex 和 Claude Code 生成配置。

- Context7 使用远程 HTTP 和 OAuth。首次使用时，在客户端完成 Context7 授权。
- Postgres MCP 通过 `uvx` 以受限模式启动。从项目根目录运行客户端，并将 `DATABASE_URI` 放在 Git 已忽略的 `.rulesync/postgres.local.env` 中。
- Bruno MCP 通过 `npx` 启动。使用工具时，将 `tests/bruno/` 的绝对路径作为 `collectionPath`。

### OpenSpec

OpenSpec 管理 API 可观察行为的变更。提案、设计、规格增量和验收任务放在 `openspec/changes/`，实施并验证后归档，同步已交付的行为规格到 `openspec/specs/`。项目使用中文撰写 OpenSpec 文档，保留英文结构标题和规范关键词。

```sh
openspec list
openspec list --specs
openspec validate --all --strict --no-interactive
```
