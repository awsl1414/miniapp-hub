# T45 遗留 leaderboard_enabled / comparison_enabled 违约处理报告

## 1. 撤回缺陷怎么修的

**根因**：`Results::withdraw` 与 `Results::publish` 共用
`publication_change(..., PublicationAction)`，而 `leaderboard_enabled` 的前置检查写在这个
共用函数的第一行，于是「部署不接收新公开」被误当成「本人不得处置已公开内容」。
关榜部署下撤回命中 `Failure::LeaderboardDisabled`，返回 `403 leaderboard_disabled`，
与 `specs/precision-speed-result-reporting/spec.md`（「本人读取、删除与撤回仍按本人权限可用」）
和 `design.md`（「`leaderboard_enabled=false` 时 … 已公开记录保留可撤回状态」）都矛盾。

**修法**（`src/miniapps/precision_speed/results/production/mod.rs`）：

- 把 `if !self.settings.leaderboard_enabled { return Err(Failure::LeaderboardDisabled) }`
  从 `publication_change` 移到 `publish` 自己的开头，`withdraw` 路径完全不读该参数。
- 没有留任何兼容分支或二次判断，检查只存在于「新公开」这一条路径上。
- `withdraw` 的文档注释写明原因：该参数是「部署是否接收新公开」的受理范围，
  不是对本人已公开内容的处置权；关榜后仍须能撤回，否则记录会一直挂在公开投影上。
- `publication_preview` 的前置检查保留（预览是发布的前置步骤，设计上属于新公开）。
- `Failure::LeaderboardDisabled` / `ComparisonDisabled` 两个分支与 403 文案均保留，未删除参数。

**回归证据**：新增 `withdraw_keeps_working_after_leaderboard_closed`。把旧检查临时放回
`publication_change` 后该用例失败（`403 leaderboard_disabled`，断言期望 200），恢复修复后通过。

## 2. 两个参数默认值改了什么

只改默认值，不删参数：

| 位置 | 改前 | 改后 |
|---|---|---|
| `ResultsSettings::default()`（`src/miniapps/precision_speed/startup.rs`） | `false` / `false` | `true` / `true` |
| `config/development.yaml`（`PS_RESULTS_LEADERBOARD`、`PS_RESULTS_COMPARISON` 的 `default`） | `"false"` | `"true"` |
| `config/production.yaml`（同上） | `"false"` | `"true"` |

- 配置块注释与结构体文档注释改为「默认对外提供；只有某个部署确实要隐藏时才显式置 `false`」，
  并标明依据 D-10（不拿开关表达「功能是否存在」）。
- `reporting_enabled` 未动（D-01 保留的部署受理范围）。
- `public_egress.enabled` 未动（安全前置）。
- 新增单元测试 `results_flags_default_to_available` 锁住 `leaderboard_enabled`、
  `comparison_enabled` 默认为真，同时顺带断言 `reporting_enabled` 仍为真。

## 3. 显式关闭时 403 与文案是否仍正确

正确，且用例显式构造 `leaderboard_enabled=false` / `comparison_enabled=false`，不依赖默认值：

- `leaderboard_and_comparison_follow_config_switches`（已扩展）：
  - 匿名比较 → `403`，`code=comparison_disabled`，`message=匿名比较服务暂不可用，请稍后重试`；
  - 公开预览 → `403`，`code=leaderboard_disabled`，`message=上榜公开服务暂不可用，请稍后重试`；
  - 确认发布（本次新增断言）→ `403`，同一 `code` 与同一文案；
  - 榜单读取仍 `200`（该读取不读部署参数，与既有实现一致）；
  - 上报仍默认接收（关闭上榜与比较不影响 `reporting_enabled`）。
- `withdraw_keeps_working_after_leaderboard_closed`：先在开放部署完成预览 + 发布
  （回执 `state=published`），再在关榜部署撤回，得到 `200` 且 `state=withdrawn`，
  随后关榜部署的匿名榜单为空数组——证明撤回不只是返回成功，确实退出了公开投影。

## 4. 有没有影响既有的 `leaderboard_and_comparison_follow_config_switches` 测试

没有改变它的判定依据：该用例一直用 `json!({"leaderboard_enabled": false, "comparison_enabled": false})`
显式覆盖配置，因此默认值从 `false` 改成 `true` 不会让它失去触发条件，它依旧覆盖
「显式关闭 → 403 + 文案」。本任务只是在该用例里补了「确认发布也 403」的断言，
并把它原本手写的预览请求换成公共 helper，行为断言全部保留。

## 附带同步的文档与契约

- `docs/api/openapi.json` / `openapi-service.json`：`withdrawPrecisionResultPublication` 的描述补
  「不受 `leaderboard_enabled` 影响：关榜后仍可撤回本人已公开的成绩」（由 `cargo api-docs` 重新生成）。
- `docs/api/README.md`、`docs/wiki/precision-speed.md`、`docs/wiki/status.md`：默认值改为「默认对外提供」，
  撤回从「预览、公开与撤回都 403」的旧描述里剔除。
- `openspec/changes/add-precision-speed-result-reporting/`：`proposal.md`、`design.md`、
  `specs/precision-speed-result-reporting/spec.md` 同步默认值、撤回不受开关影响、榜单读取不闭锁，
  并把「关榜与关比较各自闭锁」场景改名为「各自拒绝范围」；`openspec validate --strict` 通过。
- 未新增 OpenSpec 变更目录：这些行为属于既有 `add-precision-speed-result-reporting` 的约定范围，
  本任务只把该变更内与 D-10 冲突的描述改回一致。

## 验证结果

在专库 `postgres://…@127.0.0.1:50365/miniapp_hub_test`（隔离回环实例，角色
`miniapp_hub_test_runner`）上执行：

| 命令 | 结果 |
|---|---|
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 通过 |
| `cargo api-docs --check` | 通过（两个 openapi 文件已同步） |
| `cargo test --workspace --locked --no-fail-fast` | 全部 ok；`precision_speed_results_http` 12 passed，lib 371 passed / 7 ignored |
| `cargo test --locked --test precision_speed_results_http withdraw_keeps_working` | 修复后 ok；临时放回旧检查时失败，确认能拦住回归 |
| `openspec validate add-precision-speed-result-reporting --strict` | valid |

未运行 Bruno（`python3 tests/bruno/run.py`）：本轮请求/响应结构未变，只改了撤回的前置条件与两个
默认值；冒烟需要另起一个可访问的 Hub 实例，未在本任务范围内起服务。

## 遗留提示

`config/development.yaml` 与 `config/production.yaml` 的 `results` 块里有多行超过 80 列
（`retention_ms` 94 列、`max_download_bps` 98 列等）。本次改动涉及的两行改前是 91 / 89 列，
改后是 90 / 88 列，仍超 80；这是仓库既有排版，yamllint 默认行长规则会在触达这些行时报警，
不影响构建与测试。要彻底消除需要单独立项调整整个配置块或引入 `.yamllint`，不在本任务范围。
