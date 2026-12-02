# T34 Hub 清理功能禁用式表述（D-10）报告

范围：`src/controllers/miniapps/precision_speed_results.rs`、`src/controllers/miniapps/precision_speed.rs`、
`src/miniapps/precision_speed/results/production/mod.rs`、`src/middleware/api_errors.rs`、`tests/precision_speed_results_http.rs`、
`docs/api/openapi.json`（cargo api-docs 再生成）、`docs/api/README.md`、`docs/wiki/precision-speed.md`、`docs/wiki/status.md`。

未改动：`leaderboard_enabled`、`comparison_enabled` 的默认值（仍为 `false`）、前端、数据库结构。

## 1 逐个位置的分类判断

先读代码确认触发条件，再决定措辞。结论是三类，不是两类：

| 位置 | 实际触发条件 | 分类 | 依据 |
| --- | --- | --- | --- |
| `precision_speed_results.rs:245`（原「上榜功能当前未启用」） | `settings.leaderboard_enabled == false`，只在 `publication_preview`、`publication_change`（发布/撤回）前置检查 | **部署范围**（不是未实现，也不是临时故障） | 榜单读取 `Results::leaderboard` 根本不检查该参数：同一部署下 `GET /leaderboard` 仍返回 `200`（空页或既有公开项），`tests/precision_speed_results_http.rs::leaderboard_and_comparison_follow_config_switches` 已断言这一点。所以旧文案「上榜功能未启用」既把部署参数说成产品策略，也把「只挡发布」说成「整个上榜不可用」，两处都不准。 |
| `precision_speed_results.rs:246`（原「比较功能当前未启用」） | `settings.comparison_enabled == false`，`Results::comparison` 前置检查 | **部署范围** | 比较只读已公开投影、无写入，功能本身完整实现；关闭时无替代路径，属部署参数，不属产品策略。 |
| `precision_speed_results.rs:824,849`（原「当前生产装配未开放游客凭证」） | 无运行条件：`Results::claim_preview` / `Results::claim` 是固定返回错误的桩 | **未实现（未接线）** | 两个方法只返回 `Err(...)`，参数全部 `_` 前缀；`private_store::claim::issue_guest` 存在但生产侧无调用方（只有 `claim_tests.rs` 调用），即没有游客凭证签发入口，也没有服务端 verifier 解析。这不是配置关闭，也不是临时故障。 |
| `precision_speed.rs:109`（原「功能未启用、无可信公网连接来源或暂不可用」） | `PublicEgress::read_at` 三个来源：配额锁中毒、`public_egress.enabled == false`、`ingress.source()` 取不到可信来源 | **临时/前置不可用（混了三种情况）** | 三者在同一 503 分支，旧描述把「功能未启用」和一个运维前置（可信反代入口）并列，读起来像产品开关。自查依赖真实入口完成防旁路与脱敏验收，属部署前置。 |

补充判断：`reporting_enabled`（`SaveOutcome::Disabled`、`200 {outcome:"disabled"}`）按 D-01／D-10 例外保留，但把描述从「上报开关关闭时」改为「本部署不接收新上报时」——同一个事实，不再暗示功能被禁用。行为未变。

## 2 改了什么文案

### 2.1 403 文案（保留状态码与错误码，只改 message）

- `Failure::LeaderboardDisabled` → `leaderboard_disabled` / **「上榜公开服务暂不可用，请稍后重试」**
- `Failure::ComparisonDisabled` → `comparison_disabled` / **「匿名比较服务暂不可用，请稍后重试」**

状态码仍是 `403`，错误码仍是 `leaderboard_disabled` / `comparison_disabled`：这两者是 OpenSpec、`docs/api/README.md`、wiki 和前端已按码分流的既有合同，本轮不擅改。message 改成 D-10 允许的「暂不可用」句式，主语限定为「服务」，不再出现「功能未启用」。同时在 `status_of` 和 `error_response` 上方写明分类依据，避免下次又被改回禁用式表述。

### 2.2 未实现能力：503 → 501（本轮唯一的对外行为变化）

`Failure::Unavailable` → 新增 `Failure::NotImplemented`：

- 状态码 `501 Not Implemented`，错误码 `not_implemented`，message **「该能力尚未实现」**。
- `claim_preview` / `claim` 由 `Err(Failure::Unavailable)` 改为 `Err(Failure::NotImplemented)`。
- `src/middleware/api_errors.rs` 的归一化表补 `NOT_IMPLEMENTED => ("not_implemented", "该能力尚未实现")`。否则 `/api` 的 501 会落到 `_ if status.is_server_error()` 分支，被改写成 `internal_error` /「服务处理失败」，比原来的 503 更不诚实。补表后领域正文与归一化结果一致，不需要改归一化的判定顺序，也不影响其它 5xx。

理由：503 的语义是「稍后重试可能成功」，用它承载「解析与签发都还没写」的接口，正是任务要求消除的「把未实现伪装成临时故障」。改 501 之后，前端和运维都能从状态码本身读出「不是故障，是没做」，不需要靠猜。

**这一项改变了客户端可观察的契约**：`claim-previews` / `claim` 由 503 变 501。前端工位若有 `status === 503` 的兜底分支需要同步；OpenAPI 已声明 501（见 2.3）。

### 2.3 OpenAPI（`cargo api-docs` 重新生成）

- `claim-previews`、`claim`：描述改为「游客凭证的服务端解析与签发尚未实现，因此如实返回 `501 not_implemented`」，并新增 `501` 响应声明；删掉「当前生产装配未开放游客凭证」。
- `publication-preview`、`publication`（PUT）：新增 `403 leaderboard_disabled` 响应声明（原文档只声明 200，与实际会返回 403 不符）。
- `leaderboard/comparisons`：新增 `403 comparison_disabled` 响应声明。
- `savePrecisionResult`：描述改为「本部署不接收新上报时返回 `200 {outcome:"disabled"}`」。
- `GET .../public-egress`：503 描述改为「服务暂不可用，可稍后重试；本部署未观测到可信公网出口来源时同样返回该状态」；路径描述去掉「默认关闭」。
- `docs/api/openapi.json` 更新（+145 行），`docs/api/openapi-service.json` 无差异。

### 2.4 文档

- `docs/api/README.md`：上榜/比较 403 改为「本部署未提供」+ 新 message，并写明不得说「功能未启用」；游客认领改为 `501 not_implemented`；上报段「关闭时」改「未提供时」。
- `docs/wiki/precision-speed.md`：接口段同上；首屏「游客认领仍闭锁」改为「尚未实现，返回 `501`」。
- `docs/wiki/status.md`：「关闭时分别返回 403」改为「本部署未提供时…（正文为服务暂不可用，不得说成功能未启用）」，「游客认领仍闭锁」改为「尚未实现，如实返回 `501 not_implemented`」。

### 2.5 测试

`tests/precision_speed_results_http.rs`：

- `results_routes_require_session_and_registration`：认领 503 → **501**，并断言 `code == "not_implemented"`、`message == "该能力尚未实现"`（同时验证归一化没有把它改写成 `internal_error`）。
- `leaderboard_and_comparison_follow_config_switches`：新增比较 403 的 message 断言、新增发布预览 403 `leaderboard_disabled` 的 message 断言；保留「榜单读取仍 200」的既有断言，把「只挡发布、不挡读」的事实固定下来。

## 3 `leaderboard_enabled` / `comparison_enabled` 是否应恒真的评估

**评估结论：应为恒真，即默认 `true`，并在一个发布周期后删除这两个参数。本轮不动值。**

- `leaderboard_enabled`：它实际只挡「发布/撤回」，不挡榜单读取。默认 `false` 意味着新部署上线即无法产生任何公开项，榜单永远是空页，而接口却返回 `200`——这正是 D-10 说的「用配置开关决定产品功能是否存在」。按 D-10，公开与否应由「本人逐条确认 + 168 小时固定截止 + 资格校验」决定，不应再加一道部署级闸门。建议改为 `true`，或直接移除该参数（移除后 `Failure::LeaderboardDisabled` 一并删除）。
- `comparison_enabled`：比较是纯读聚合，输入就是已经公开的投影，关闭它不额外降低暴露面，只让一个已实现的功能对外不可用。同属应恒真；若某部署确要隐藏比较，那是产品决策，应该在产品层决定，而不是留一个默认 `false` 的部署参数。
- 附带发现（未修，供排期）：`withdraw` 与 `publish` 共用 `publication_change` 里的 `leaderboard_enabled` 前置检查，因此 `leaderboard_enabled=false` 时**撤回也被 403 拒绝**，与 `openspec/changes/add-precision-speed-result-reporting/specs/.../spec.md`「上榜撤回在关榜后仍可用」（design.md 亦同）冲突。这是行为缺陷，不是文案问题，本轮只记录：修复应在 `publication_change` 里按 `PublicationAction` 区分，或把检查移到 `publish` 专用路径。参数改为恒真后该缺陷自然消失，但在此之前属真实违约。
- 建议保留的两个参数不属于同一类，不必恒真：`public_egress.enabled` 依赖真实入口完成防旁路与脱敏验收（安全前置，不是产品开关）；`reporting_enabled` 是 D-01 明确保留的部署受理范围。

## 4 测试结果与残留

环境：本机无可用专库，按 `tests/README.md` 新建一次性回环实例（`initdb` 到 `/tmp`、随机端口、只监听 `127.0.0.1`、专库 `miniapp_hub_test`、最小权限角色 `miniapp_hub_test_runner`、撤 `public` schema 的 `CREATE`），跑完销毁；未使用系统实例。

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 通过 |
| `cargo api-docs --check` | 同步，无差异 |
| `TEST_DATABASE_URL=… cargo test --workspace --locked --no-fail-fast` | **通过**，exit 0；`-p miniapp-hub --lib` 361 passed / 0 failed / 7 ignored，其余 20 余个集成目标全绿。之后只改了注释与文档，`cargo fmt --check`、`cargo clippy -D warnings`、`cargo api-docs --check` 和定向 `--test precision_speed_results_http`（11 passed）已复验。 |

残留与既有问题（均与本次改动无关，已单独复跑确认）：

1. **avatar flaky**：本轮全量运行未出现；未复跑该项（无触发）。
2. **kache 未装全（本工作树环境问题）**：`.cargo/config.local.toml` 指向 `/home/logan/.cargo/bin/kache`（不存在），且 kache 的 rustdoc shim `~/.local/lib/kache/shims/rustdoc` 缺失。表现是：直接 `cargo clippy` 报 `could not execute process .../kache`；`cargo test --workspace` 的 3 个 doc 目标报 `No such file or directory (os error 2)`。用 `RUSTC_WRAPPER= RUSTDOC=$(rustup which rustdoc)` 绕过后全绿。证据：`cargo test --doc -p migration` 单跑同样报该 shim 缺失，与代码无关。按规则未改 `.cargo/config.local.toml`（本机配置，不入库），需在本机 `cargo install kache` 或修 wrapper 路径。
3. **与时区/语言相关的既有用例**：`private_store::publication::tests::postgres_public_migration_reversible_and_rejects_dirty_rows` 在 `lc_messages=zh_CN` 下失败（断言英文字面 `check constraint`），把实例 `lc_messages` 设为 `C` 后通过。属测试对本地化报错文本的依赖，与本次改动无关，未改。
4. **OpenSpec 未落增量（需协调者决定）**：本轮改变了两处客户端可观察行为（认领 503→501；403 的 message 文本）。按工程规则应由 OpenSpec 记录，但归属的 `openspec/changes/add-precision-speed-result-reporting/` 仍在进行中，其 `design.md` 错误表明确写着「503 仅表示依赖或配置读取失败，不提示盲重试」「关榜/关比较为运维配置状态而非重试提示」，与新的 501 与「服务暂不可用，请稍后重试」表述有出入。为避免与其它工位抢改同一份规格，本轮未动 OpenSpec，建议在同一阶段的收尾里补一条 delta（覆盖 501 `not_implemented` 与 403 新 message），再归档。
5. **未处理的相邻表述（判定不属本任务）**：`src/middleware/api_errors.rs` 的 `application_disabled` /「小程序未启用」、`wechat_access_token` 的「应用未启用微信凭证」、`wechat_callback` 的「应用未登记或未启用回调」，描述的是应用登记状态而非产品功能，按 D-10 例外保留；`docs/wiki/precision-speed.md` 里候选「未启用两个内部作业」同理（内部作业，不是产品功能）。
6. **Bruno**：`tests/bruno/` 下没有成绩/认领/榜单集合（只有 candidates、community、network-info），本轮无对应用例可改；这是既有的覆盖缺口，建议后续补 `miniapps/precision-speed/results/` 用例锁定 403／501／200 三条路径。
