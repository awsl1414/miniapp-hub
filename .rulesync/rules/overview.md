---
root: true
targets: ["codexcli"]
description: "Miniapp Hub 工程与协作规则"
globs: ["**/*"]
---

# Miniapp Hub 工程指引

<!-- 由 rulesync 根据 .rulesync/rules/overview.md 生成。 -->

Miniapp Hub 是基于 Loco 的多微信小程序后端。遇到框架用法问题时，遵循 Loco 沿用的 Rails 约定。[Loco](https://loco.rs)

## 项目协作

- 新建或修改项目文档（如 README、工程规则和开发文档）及代码注释（含文档注释）时，使用简体中文。使用上游写作技能时，以本项目的语言约定为准。
- 编写、修改或审查代码注释时，使用 `writing-code-comments` 等相关技能。从后续维护者的角度记录业务约束、设计原因、边界条件和已验证的踩坑。省略能从代码直接读出的内容、实施过程和对话背景。
- 禁止使用已弃用的代码、API、依赖、工具、配置项、编程范式及其他已弃用内容。发现弃用项时，查阅官方文档并采用仍受支持的替代方案。
- 开发工具和 CLI 优先使用上游的 `latest`。因兼容性需要固定版本时，记录固定版本的原因。
- 工程规则维护在 `.rulesync/rules/`，项目自编技能维护在 `.rulesync/skills/`。用 `rulesync install --frozen` 恢复上游技能，修改源文件后运行 `rulesync generate`。用 `rulesync doctor --strict` 和 `rulesync generate --check` 验证配置和生成结果。
- 项目级 MCP 配置统一维护在 `.rulesync/mcp.jsonc`，通过 `rulesync generate` 同步到各客户端。
- 更新依赖时，采用与项目兼容的最新稳定版本，同步更新依赖声明和 `Cargo.lock`。共享框架类型使用兼容的依赖版本。Loco 技能标签与 `Cargo.lock` 解析的 `loco-rs` 版本保持一致。
- 工作区各 crate 统一使用最新稳定的 Rust edition。升级时先运行 `cargo fix --edition`，再同步更新各 crate 的 Cargo 清单，并验证整个工作区。
- 新增或修改 API 客户端可观察的行为前，在 `openspec/changes/<name>/` 建立 OpenSpec 变更，记录提案、必要设计、规格增量、验收场景和任务。只有整个变更的约定范围及必需验收完成后才归档，将已交付的行为同步到 `openspec/specs/`。
- 阶段是可独立验收并交接的一组任务，开工前确定涉及仓库、产物和通过标准。协调者核对证据并完成双仓文档对账后才签收；一个 worker 回执或切片通过不代表整个变更完成。涉及 Precision Speed 时，在同一阶段整理 Hub 与小程序两仓受影响的 OpenSpec、使用说明和验收证据；另一仓无需变更也要记录依据。判据与清单见[阶段验收与双仓文档收尾](docs/openspec-stage-closeout.md)。
- 设计或审查小程序 REST 契约时，使用 `api-design-principles` 技能，将客户端可观察的行为和验收场景记入 OpenSpec。修改 `/api` 及其子路径的接口后，运行 `cargo api-docs`，将更新后的 `docs/api/openapi.json` 随接口提交。
- OpenSpec 文档使用简体中文，保留英文结构标题和规范关键词，以 `openspec/config.yaml` 为准。
- 新增、改变或退役能力时，在同一交付中更新 `docs/wiki/` 的使用页和次级状态页。首页按用户任务导航；使用页写明前置、要改的文件和字段、可复制的命令或请求、预期结果、失败判断和停用或恢复。验收时从干净配置照走受影响的最短闭环，例如复制 `.env.example` 后启动并读两个探针，或用合成会话验证一次调用和失败路径；把需外部权限、受控验证和生产启用分开，不将测试或源码阅读作为操作步骤。核对 OpenAPI、OpenSpec、Bruno 及相对链接，架构、开发和测试细节链接既有参考，全局计划由路线图维护。

## 可维护性与可扩展性

- 设计和评审变更时，优先保证职责清晰、依赖方向明确、行为可独立验证。平台模块承载跨小程序的共用规则，各小程序模块维护自己的业务，微信等外部协议集中在对应适配层。
- 扩展功能时优先复用已有模块和接口。接入新小程序时，将该应用的差异收敛在对应模块、配置和注册点。跨模块调用通过明确的接口，保留现有调用方依赖的行为。
- 提取共享组件应有明确的复用场景或变化边界。保持接口和配置满足当前需求，避免增加只有假设场景才会使用的抽象层。

## 缺陷诊断与修复

- **先整体，后局部。** 修改前先确认预期行为、实际现象和影响范围。从项目架构、模块职责和业务约束出发，梳理受影响的调用链、数据流与状态变化，再聚焦故障点。范围随证据收窄，不做无关的全仓重构。
- **用证据验证根因。** 优先用最小复现、日志或测试区分触发条件、表面症状和实际成因，定位最早失效的约束或放任错误传播的责任边界。无法稳定复现时，写明已有证据、待验证假设和缺失信息，不把推测当结论。
- **在责任边界修复。** 用足以消除根因的最小改动恢复正确约束，检查共享调用方是否受同一成因影响。不用吞错、盲目重试或调用方特判掩盖问题；必要的临时止损须与根因修复分开。补充能在修复前失败、修复后通过的回归验证，并在交付中说明根因、影响范围和验证结果。

## 工作树

- Orca 创建工作树时，按主工作树的 `.worktreeinclude` 复制可选的本机 Cargo 配置 `.cargo/config.local.toml`、rulesync 生成的 `.agents/skills` 和 `.claude/skills`，以及下载的上游技能缓存 `.rulesync/skills/.curated`。各工作树可以独立修改本机 Cargo 配置和运行 `rulesync generate`。
- Cargo 的 `target/` 保持工作树独立。启用 Kache 时，APFS 上的相同编译产物通过写时复制共享磁盘块。禁止把整个 `target/` 加入 `.worktreeinclude` 或设置跨工作树共用的 `CARGO_TARGET_DIR`，以免 Cargo 复用其他分支的二进制。
- 每个阶段验收后，协调者确认提交和验收证据已保留，释放已完成的 Orca worker，再移除已无运行会话、下游依赖或未保存改动的工作树。保留仍需交接的工位，记录待清理原因，避免强制删除。

## 阅读 Loco 技能

`rulesync.jsonc` 将上游 Loco 技能固定到 `Cargo.lock` 解析的 `loco-rs` 版本。运行 `rulesync install --frozen` 和 `rulesync generate` 后，Codex 从 `.agents/skills/loco/` 读取技能，Claude Code 从 `.claude/skills/loco/` 读取。下表路径相对于技能目录。

| 文件 | 用途 |
|---|---|
| `SKILL.md` | 了解路由、`AppContext`、目录结构和 CLI。 |
| `doctrine.md` | 编写 Loco 代码前阅读框架约定。 |
| `api-index.md` | 查阅由 rustdoc 生成的 `loco_rs` 公开 API 索引。 |
| `recipes/` | 查阅模型、接口、后台任务、管理命令、邮件、中间件、认证和测试的用法。 |

Rust 语言问题参考已选的 Rust 技能。数据库设计和诊断参考 Supabase PostgreSQL 技能。应用结构、队列和错误处理遵循 Loco 约定。涉及 CloudBase 集成或托管时使用对应技能。

## Bruno 接口测试

- Bruno 集合维护在 `tests/bruno/`，随接口代码提交。`smoke/` 存放无副作用的冒烟用例，业务用例按 `platform/<模块>/` 或 `miniapps/<应用>/` 组织。
- 使用 `api-testing` 设计接口用例，使用 `api-test-bruno` 编写和运行集合，使用 `test-case-reviewer` 评审用例。以 OpenAPI 核对请求结构，以 OpenSpec 验收场景确定断言。接口行为变更时，同步更新并运行受影响的 Bruno 用例。事务、并发和受控依赖继续用 Rust 测试验证。
- 请求通过 `{{baseUrl}}` 指向本地或隔离测试环境。凭据通过本机密钥或 CI secrets 注入，报告保存在 `target/bruno/` 或 CI 产物中。运行方式见 `tests/bruno/README.md`。

## Loco 开发约定

1. 新增模型、控制器等框架组件时，先用 `cargo loco generate <thing>` 生成文件和注册代码，再按业务需求编辑。
2. 优先使用 Loco 提供的 ORM、队列、调度器、任务运行器、存储、缓存和测试组件。按实际业务接入邮件等可选能力。
3. 控制器负责解析请求、调用模型方法和返回响应。将数据相关的业务逻辑放在模型中。

## 提交规范

- 提交标题使用 `type: 简短说明`，冒号后留一个空格。说明用简体中文概括本次变更，例如 `feat: 支持订阅消息`。
- 按主要变更选择类型。`feat` 用于新增功能，`fix` 用于修复缺陷，`docs` 用于文档或规格，`test` 用于测试，`refactor` 用于保持行为的重构，`perf` 用于性能改进，`build` 用于构建或依赖，`ci` 用于持续集成，`style` 用于格式调整，`chore` 用于其他工程维护，`revert` 用于撤销提交。
- 需要记录原因、影响或验证结果时，在标题下空一行再写正文。

## 提交前验证

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo api-docs --check
cargo test --workspace --locked
```

## 参考资料

- [Loco 文档](https://loco.rs/docs/)
- [Loco 框架工程指引](https://loco.rs/AGENTS.md)
