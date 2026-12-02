# T67 删除 leaderboard_enabled / comparison_enabled 两个开关

**基线：** Hub `dev@6e7968e`（本工作树 HEAD `b6fefd9`，与基线之间只有 T66 配置审计合并）。行号均为**删除前的基线行号**。

## 一、行为变化

| 操作 | 删除前 | 删除后 |
|---|---|---|
| `publication_preview` 预览上榜 | 配置为假时 `403 leaderboard_disabled` | 永远可用 |
| `publish` 确认发布 | 配置为假时 `403 leaderboard_disabled` | 永远可用 |
| `leaderboard()` 读榜单 | 本来就不挡 | 不变 |
| `comparison()` 匿名比较 | 配置为假时 `403 comparison_disabled` | 永远可用 |
| `withdraw` 撤回 | 本来就不挡 | 不变 |

**这是行为放宽，不是收紧。** 仍保留的部署开关只有 `reporting_enabled`（是否接收用户成绩上报）：关闭时保存返回 `{outcome:"disabled"}` 且不落库，不影响发布、榜单读取、比较与撤回。

## 二、逐处删除

### 1. 配置 yaml（4 行）

| 文件:行 | 内容 |
|---|---|
| `config/development.yaml:57` | `leaderboard_enabled:` 模板行 |
| `config/development.yaml:58` | `comparison_enabled:` 模板行 |
| `config/production.yaml:59` | 同上 |
| `config/production.yaml:60` | 同上 |

两个文件上方 `# 成绩域：…` 两行注释同时改写（原文「上报由部署总开关控制（默认接收）；上榜与比较默认对外提供（D-10），仅在某个部署确实要隐藏时显式置 false。」→「是否接收上报由部署总开关控制（默认接收）；上报是唯一的受理开关，上榜与匿名比较是产品直接功能，不设开关。」）。

### 2. 配置结构（6 处）

| 文件:行 | 改动 |
|---|---|
| `src/miniapps/precision_speed/startup.rs:37` | 删除 `pub(crate) leaderboard_enabled: bool,` 与其字段注释 |
| `src/miniapps/precision_speed/startup.rs:39` | 删除 `pub(crate) comparison_enabled: bool,` 与其字段注释 |
| `src/miniapps/precision_speed/startup.rs:63` | 删除默认值 `leaderboard_enabled: true,` |
| `src/miniapps/precision_speed/startup.rs:64` | 删除默认值 `comparison_enabled: true,` |
| `src/miniapps/precision_speed/startup.rs:265` | 删除 `assert!(settings.leaderboard_enabled);` |
| `src/miniapps/precision_speed/startup.rs:266` | 删除 `assert!(settings.comparison_enabled);` |

同文件 `ResultsSettings` 的文档注释（26-31 行）与默认值用例一并改写：用例由 `results_flags_default_to_available` 改为 `results_default_to_accepting_reports`，只断言 `reporting_enabled`。

### 3. 业务判断（6 处）

| 文件:行 | 改动 |
|---|---|
| `src/miniapps/precision_speed/results/production/mod.rs:827-829` | 删除 `publication_preview` 开头的 `if !self.settings.leaderboard_enabled { return Err(Failure::LeaderboardDisabled); }` |
| `src/miniapps/precision_speed/results/production/mod.rs:873-875` | 删除 `publish` 开头的同一判断 |
| `src/miniapps/precision_speed/results/production/mod.rs:1173-1175` | 删除 `comparison` 开头的 `if !self.settings.comparison_enabled { return Err(Failure::ComparisonDisabled); }` |

`publication_preview` 的文档注释「公共预览；不发布。本部署未提供公开投影时显式拒绝。」改为「公共预览；不发布。」。

### 4. 错误类型（4 处）

| 文件:行 | 改动 |
|---|---|
| `src/miniapps/precision_speed/results/production/mod.rs:63-66` | 删除 `LeaderboardDisabled` 的文档注释 |
| `src/miniapps/precision_speed/results/production/mod.rs:67` | 删除 `LeaderboardDisabled,` |
| `src/miniapps/precision_speed/results/production/mod.rs:68` | 删除 `ComparisonDisabled` 的文档注释 |
| `src/miniapps/precision_speed/results/production/mod.rs:69` | 删除 `ComparisonDisabled,` |

### 5. HTTP 映射（3 处）

| 文件:行 | 改动 |
|---|---|
| `src/controllers/miniapps/precision_speed_results.rs:236` | 删除 `Failure::LeaderboardDisabled | Failure::ComparisonDisabled => StatusCode::FORBIDDEN,` 及其上一行注释 |
| `src/controllers/miniapps/precision_speed_results.rs:249-253` | 删除 `LeaderboardDisabled` 的 `("leaderboard_disabled", "上榜公开服务暂不可用，请稍后重试", None)` |
| `src/controllers/miniapps/precision_speed_results.rs:254-258` | 删除 `ComparisonDisabled` 的 `("comparison_disabled", "匿名比较服务暂不可用，请稍后重试", None)` |

删除后 `error_response` 的匹配仍然穷尽（其余分支不变）。

### 6. OpenAPI 描述（3 处 + 1 处措辞）

| 文件:行 | 改动 |
|---|---|
| `src/controllers/miniapps/precision_speed_results.rs:735` | 删除 `publication-preview` 的 `(status = 403, description = "leaderboard_disabled…")` |
| `src/controllers/miniapps/precision_speed_results.rs:765` | 删除 `publish` 的同一行 |
| `src/controllers/miniapps/precision_speed_results.rs:1022` | 删除 `comparison` 的 `(status = 403, description = "comparison_disabled…")` |
| `src/controllers/miniapps/precision_speed_results.rs:805` | `withdraw` 描述改写，见下 |

### 7. 注释（2 处，改写而非删除）

见第四节。

### 8. 配置参考手册（6 处 + 1 处指引）

| 文件:行 | 改动 |
|---|---|
| `config/configuration-reference.yaml:483-489` | 「三个开关的含义（T66 报告 R-3 / U-1，属待裁定项）」块改写为「唯一的部署开关」+ 一句「上榜与匿名比较是产品直接功能，不设开关，也没有拒绝分支」 |
| `config/configuration-reference.yaml:496-498` | 删除 `leaderboard_enabled` 键说明与示例 |
| `config/configuration-reference.yaml:500-502` | 删除 `comparison_enabled` 键说明与示例 |
| `config/configuration-reference.yaml:678` | 快速决策表「要隐藏榜单 → 注意 leaderboard_enabled 只挡发布，不挡读取」改为「要发布成绩与读榜单 → 无开关，路由可用即可」 |

### 9. 测试（3 处）

| 文件:行 | 改动 |
|---|---|
| `tests/precision_speed_results_http.rs:88-89` | `settings_with` 不再写两个键（`deny_unknown_fields` 会直接拒启） |
| `tests/precision_speed_results_http.rs:968-1042` | 删除 `leaderboard_and_comparison_follow_config_switches` 整个用例（它只断言 `403`） |
| `tests/precision_speed_results_http.rs:1043-1106` | `withdraw_keeps_working_after_leaderboard_closed` 改写为 `withdraw_retires_own_publication_from_leaderboard`：单部署下公开 → 榜单可见 1 条 → 撤回 → 榜单为空 |

### 10. 文档

- `docs/wiki/status.md:37`：删除「上榜与比较由同节的 `leaderboard_enabled`、`comparison_enabled` 控制…预览与公开分别返回 `403`…」整段，改为「上榜与匿名比较不设开关、无条件可用」。
- `docs/wiki/precision-speed.md:150`：前置说明改为「不设开关，始终可用」。
- `docs/wiki/precision-speed.md:163`：删除 `403 leaderboard_disabled` / `403 comparison_disabled` 段落，改写为「不存在『本部署不提供』的错误码」。
- `docs/wiki/precision-speed.md:174`：用例清单末尾「以及上榜/比较配置开关」改为「以及公开后榜单可见、撤回后退出投影」。
- `docs/api/README.md:133`：删除两个环境变量与两个 `403` 的说明。
- `docs/miniapps/precision-speed/dispatch-plan.md:16`、`:62`：删掉「配置开关控制」表述。
- `docs/miniapps/precision-speed/api-integration-audit.md:99`：同上。
- `docs/miniapps/precision-speed/decisions-2026-12-02.md:184-196`：D-10「待评估」段落给出结论。
- `docs/miniapps/precision-speed/t16-design-reconcile-report.md:6`：在已有的「已被取代」提示里补一句，说明两个键与对应 `403` 只作当时记录。
- `docs/api/openapi.json`：`cargo api-docs` 重新生成，删除三处 `403` 响应（`-82` 行）。

## 三、模块文档改写（`production/mod.rs:1-6`）

**删除前**

```rust
//! 成绩/榜单的生产适配：把领域事务接到会话、部署配置与 HTTP 调用方。
//!
//! 上榜与匿名比较是产品直接功能，不是可开关的能力；`leaderboard_enabled`、
//! `comparison_enabled` 只应表达本部署当前的公开投影范围（D-10），
//! 不表达「功能是否存在」，对外文案也不得使用「功能未启用」这类表述。
//! 上报受理范围同样来自部署配置 `reporting_enabled`，属履行服务所必需。
```

**删除后**

```rust
//! 成绩/榜单的生产适配：把领域事务接到会话、部署配置与 HTTP 调用方。
//!
//! 上榜与匿名比较是产品直接功能（D-10），不设部署开关：发布、榜单读取与匿名比较
//! 始终可用，对外文案也不得使用「功能未启用」这类表述。
//! 唯一的部署受理范围来自 `reporting_enabled`：它决定是否接收用户成绩上报，
//! 属履行服务所必需。
```

## 四、`withdraw` 注释改写（`production/mod.rs:888-891`）

**删除前**

```rust
    /// 撤回公开；已撤回/未公开按当前版幂等无副作用。
    ///
    /// 撤回不读 `leaderboard_enabled`：那是部署是否接收新公开的受理范围，
    /// 不是对本人已公开内容的处置权。关榜后仍须能撤回，否则记录会一直挂在公开投影上。
```

**删除后**

```rust
    /// 撤回公开；已撤回/未公开按当前版幂等无副作用。
    ///
    /// 撤回不受任何部署开关影响，本人始终能撤回自己的公开：否则记录会一直挂在
    /// 公开投影上，用户没有其他退出路径。
```

同时 `controllers/miniapps/precision_speed_results.rs:805` 的 OpenAPI 描述由「不受 `leaderboard_enabled` 影响：关榜后仍可撤回本人已公开的成绩。」改为「本人始终能撤回自己的公开，不受任何部署配置影响。」

## 五、`rg` 清零证明

```sh
$ rg -n "leaderboard_enabled|comparison_enabled|LeaderboardDisabled|ComparisonDisabled" src/ config/
（无输出，退出码 1）
```

全仓（排除 `target/`、`.git/`）仍有两类有意保留的出现：

1. `docs/miniapps/precision-speed/decisions-2026-12-02.md`：D-10 结论本身说明「已删除」。
2. `docs/miniapps/precision-speed/t16-design-reconcile-report.md`：带「已被取代」提示的历史对账记录。
3. `openspec/changes/remove-publication-switches/`：本变更的提案、任务与规格增量。

## 六、验证输出

```sh
$ cargo fmt --all -- --check
（无输出，退出码 0）

$ cargo clippy --workspace --all-targets --locked -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 13.63s
（退出码 0）

$ cargo api-docs --check
docs/api/openapi.json 已同步。
docs/api/openapi-service.json 已同步。
（退出码 0）

$ cargo test --workspace --locked
test result: FAILED. 335 passed; 1 failed; 7 ignored; 0 measured; 0 filtered out
    miniapps::precision_speed::results::private_store::publication::tests::postgres_public_migration_reversible_and_rejects_dirty_rows
    assertion failed: err.to_string().contains("check constraint")

$ cargo test --workspace --locked -- --skip postgres_public_migration_reversible_and_rejects_dirty_rows
test result: ok. 335 passed; 0 failed; 7 ignored; 0 measured; 1 filtered out; finished in 6.91s
（其余 20 个测试目标同样全部 ok：config_check_cli 9、mod 42、precision_speed_results_http 11、wechat_foundation_a2 6 等）

$ cargo test --locked --test precision_speed_results_http
test result: ok. 11 passed; 0 failed
  … withdraw_retires_own_publication_from_leaderboard ... ok
```

`postgres_public_migration_reversible_and_rejects_dirty_rows` 是本机 PG 18 的既有失败：断言 PostgreSQL 错误文本里要有 `check constraint`（PG 18 的措辞不同），与本次改动无关，未触碰该文件。

配置预检双向验证：

```sh
$ cargo loco config-check --environment development --target start
配置预检通过；未验证运行依赖。

# 临时在 development.yaml 的 results 块写回 leaderboard_enabled: true 后
$ cargo loco config-check --environment development --target start
配置预检失败：平台设置格式无效
```

生产环境 `config-check` 在本次改动前后同样报「无法加载应用配置」（缺生产环境变量），属既有状态。

测试库为一次性回环实例：`/tmp/t67pg/data`，`127.0.0.1:55450`，库 `miniapp_hub_test`，角色 `miniapp_hub_test_runner`（无 superuser/createdb/createrole，仅在数据库上有 `CONNECT, CREATE`，不在任何 schema 上持 `CREATE`）。

## 七、OpenSpec

**变更名：`remove-publication-switches`**（`openspec/changes/remove-publication-switches/`）

- `proposal.md`：说明为什么删而不是改成恒真、行为放宽范围与影响。
- `specs/precision-speed-result-reporting/spec.md`：新增需求「上榜与匿名比较不设部署开关」，四个验收场景（配置无法挡住、写入旧键被拒、关闭上报不挡公开与比较、撤回不依赖配置）。
- `tasks.md`：实现与文档条目，剩余的只有小程序仓对账一项。

`openspec validate remove-publication-switches --strict` 与 `openspec validate add-precision-speed-result-reporting --strict` 均通过。

## 八、注意事项

- `add-precision-speed-result-reporting` 变更尚未归档，`precision-speed-result-reporting` 的能力主规格还不存在。本次在该变更的 `design.md`／`proposal.md`／`spec.md`／`tasks.md` 里删掉了开关与 `403` 的表述，把「不设开关」这条需求交给 `remove-publication-switches` 单独持有，避免同一需求标题在两个变更里重复。归档时两个变更的先后顺序不影响结果。
- `docs/miniapps/precision-speed/t16-design-reconcile-report.md` 正文仍保留当时的 `403` 与两个键的描述，这是有意的历史记录，已由文件顶部的「已被取代」提示覆盖。
- Bruno 集合本次未跑（接口集合里没有针对这两个键的用例）；如需，跑 `python3 tests/bruno/run.py all`。
