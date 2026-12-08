# Miniapp Hub

基于 Rust、Loco 和 PostgreSQL 的多微信小程序后端。当前唯一的小程序是 Precision Speed。

## 使用指南

- [第一次启动：主机 Rust 或 Compose](docs/wiki/local.md#本地启动)
- [按任务查用法：登记小程序、配置、部署与排错](docs/wiki/README.md)
- [功能状态与上线边界](docs/wiki/status.md)：区分标准启动、受控候选和尚待验收的生产能力。

## 开发与架构

[架构与运行边界](docs/architecture.md) · [接口范围与 OpenAPI 预览](docs/api/README.md) · [隔离验证环境](tests/README.md)

## 需求与路线

- [微信小程序通用能力](docs/miniapp-platform-roadmap.md)：多应用共用的登录、资料、审核、文件、客服、订阅和运维。
- [Precision Speed 需求](docs/miniapps/precision-speed/README.md)：测速、社区、成绩、榜单和微信云迁移。

冻结基线和早期调研见[历史文档](docs/archive/README.md)。

## 本机快捷命令

在仓库根目录运行 `make` 或 `make help` 查看入口。GNU Make 可选，不替代 [本机开发配置](docs/wiki/local.md#本地启动)。

| 命令 | 用途 |
| --- | --- |
| `make dev` | 前台启动 Hub；沿用 `.env` 和本机开发配置，需要可用的开发 PostgreSQL。只起 HTTP 服务，定时任务不会运行。 |
| `make scheduler` | 启动独立调度进程；定时任务只在这里按 `config/scheduler.yaml` 运行，`make dev` 不触发。 |
| `make routes` / `make health` | 列出开发路由 / 检查运行中服务的健康与就绪。 |
| `make docs` | 先校验 OpenAPI，再用 Scalar 在 `http://127.0.0.1:8081` 预览；无需启动 Hub 或 PostgreSQL。 |
| `make openapi` / `make openapi-check` | 从源码生成 OpenAPI JSON / 核对 API 设计、生成物与源码同步及文档计数。 |
| `make check` / `make verify` | 依次检查格式、Clippy 和 OpenAPI；`verify` 还运行工作区测试。 |
| `make bruno SUITE=candidates` / `make spec-check` | 运行指定的 Bruno 回归 / 严格校验 OpenSpec。 |

`make dev` 和 `make docs` 各在自己的终端运行，`Ctrl+C` 停止。运行 `make test`、`make verify` 或 `make bruno` 前，按[验证环境](tests/README.md)准备一次性回环专库并注入 `TEST_DATABASE_URL`；不要指向现有开发服务的数据库。

Bruno 的[运行命令与用例目录](tests/bruno/README.md)说明如何使用合成回环夹具及查看脱敏结果。

### 编辑器诊断

通过 rustup 使用项目 `rust-toolchain.toml` 声明的稳定工具链，其中包含 `rust-analyzer` 和标准库源码 `rust-src`。在 VS Code 中打开仓库根目录。如果编辑器诊断与下列 Cargo 检查结果不一致，可运行 `rust-analyzer: Restart server` 重新加载工作区和宏展开，再核对 Problems 面板中的诊断来源。[rust-analyzer 安装文档](https://rust-analyzer.github.io/book/installation.html)

```sh
rust-analyzer --version
cargo check --workspace --all-targets --all-features --locked
```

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
- `open-code-review` 与 `open-code-review-delegate` 使用 OCR 做改动审查，依赖本机安装的 `ocr` CLI（`npm install -g @alibaba-group/open-code-review@latest`）。没有单独配置 OCR 模型供应商时使用 `open-code-review-delegate`，由当前 agent 的模型完成审查。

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

OpenSpec 管理 API 可观察行为的变更。提案、设计、规格增量和验收任务放在 `openspec/changes/`，实施并验证后归档，同步已交付的行为规格到 `openspec/specs/`。项目使用中文撰写 OpenSpec 文档，保留英文结构标题和规范关键词。阶段通过标准及与 Precision Speed 的文档对账见[阶段验收与双仓文档收尾](docs/openspec-stage-closeout.md)。

```sh
openspec list
openspec list --specs
openspec validate --all --strict --no-interactive
```
