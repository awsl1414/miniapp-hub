# T61 第 1 批死代码删除报告

**范围**：只做 T59 报告第 8 节的第 1 批（F11+F12、F16/F17、H19、H20、F6）。第 2、3 批未动。
**用户裁定**：APP 未发布，无兼容负担；按「简洁但不简单」删除，不留保险性保留。

## 工位

| 仓 | 工作树 | 分支 | 基线 |
| --- | --- | --- | --- |
| Hub | `/home/logan/orca/workspaces/miniapp-hub/t61-deadcode` | `awsl1414/t61-deadcode` | `232e39d` |
| 前端 | `/home/logan/orca/workspaces/precision-speed/t61-deadcode`（本任务新建） | `awsl1414/t61-deadcode` | `98ee2aa`（dev，已含 T58 S0 合流） |

前端工作树按协调者指示用 `orca worktree create --repo name:precision-speed --name t61-deadcode --branch awsl1414/t61-deadcode --base-branch dev` 建立，未与 T55 的 `t55-fe-media` 有文件交叉；`hub-trusted.ts` 只删了 `capabilities` 那一行。

## 总删除行数

| 仓 | 文件数 | 删除行 | 新增行 |
| --- | --- | --- | --- |
| Hub（src 2,198 + 测试 100 + 文档 117 + Cargo.lock 72 + Cargo.toml 等） | 45 | **3,010** | 51 |
| 前端（src 730 + 测试 551） | 18 | **1,281** | 16 |
| **合计** | **63** | **4,291** | **67** |

净删除 4,224 行。T59 预估第 1 批 ≈900 行，实际 ≈4,300 行，差额几乎全部来自 H19 的真实调用链（报告的 137 行只覆盖 `NotificationSettings` 结构本身，不含渠道适配、SMTP 发信器、两个任务和测试）。

---

## 1. F11 + F12：`platform/speed-test` 5 个死模块（前端，717 行 + 494 行测试）

### 删除内容

| 文件 | 行数 | 删前唯一消费者 |
| --- | --- | --- |
| `src/platform/speed-test/egress.ts` | 88 | `index.ts:1` |
| `src/platform/speed-test/qualification.ts` | 243 | `index.ts:3-4` |
| `src/platform/speed-test/transport.ts` | 198 | `index.ts:5-6`、`qualification.ts:13` |
| `src/platform/speed-test/http-request.ts` | 182 | `transport.ts:2,4`、`egress.ts:2,4` |
| `src/platform/speed-test/index.ts` | 6 | 仅 3 个测试文件 |
| `tests/speed-test-http/egress.test.ts` | 193 | 随 `egress` 模块 |
| `tests/speed-test-http/transport.test.ts` | 301 | 随 `transport` 模块 |

外加 `tests/speed-test-http/fixture.ts:3` 的导入从 `./index.ts` 改指 `./manifest.ts`（`fixture.ts` 保留，被 `cloud-ranking`、`network-info`、`speed-test-home` 4 个测试文件共用）。合计 **717 行 src + 494 行测试**（14 用例）。

### `rg` 核实

```
$ rg -n "platform/speed-test/" src/ -g '*.ts'
(0 命中)

$ git grep -nE "from '\./(egress|qualification|transport|http-request)" HEAD -- src/platform/speed-test/
HEAD:src/platform/speed-test/egress.ts:2:import type { HttpRequestDependencies } from './http-request.ts'
HEAD:src/platform/speed-test/egress.ts:4:import { requestBinary } from './http-request.ts'
HEAD:src/platform/speed-test/index.ts:1:export { createUapiEgressAdapter, DEFAULT_UAPI_EGRESS_CONFIG } from './egress.ts'
HEAD:src/platform/speed-test/index.ts:3:export type { QualificationEvidence } from './qualification.ts'
HEAD:src/platform/speed-test/index.ts:4:export { createQualificationHome } from './qualification.ts'
HEAD:src/platform/speed-test/index.ts:5:export type { QualificationSample } from './transport.ts'
HEAD:src/platform/speed-test/index.ts:6:export { createHttpSpeedTestTransport, createQualificationTransport } from './transport.ts'
HEAD:src/platform/speed-test/qualification.ts:13:import type { QualificationSample } from './transport.ts'
HEAD:src/platform/speed-test/transport.ts:2:import type { HttpRequestDependencies } from './http-request.ts'
HEAD:src/platform/speed-test/transport.ts:4:import { rejectedRequest, requestBinary } from './http-request.ts'
```

删前 `platform/speed-test/index.ts` 的全部 importers（只有测试）：

```
HEAD:tests/speed-test-http/egress.test.ts:4:import { createUapiEgressAdapter } from '../../src/platform/speed-test/index.ts'
HEAD:tests/speed-test-http/fixture.ts:3:import { SPEED_TEST_METHODS } from '../../src/platform/speed-test/index.ts'
HEAD:tests/speed-test-http/transport.test.ts:5:import { createHttpSpeedTestTransport, SPEED_TEST_METHODS } from '../../src/platform/speed-test/index.ts'
```

（`src/features/speed-test/index.ts` 是另一个模块，仍活，未动。）

### 保留并复核

```
$ rg -n "speed-test/(manifest|public-egress|http-response|network-metadata|anonymous-hub|candidate-dto-v1|candidate-source-v1|home-v1)" src/ server/ -g '*.ts'
src/platform/wechat/candidates.ts:2 / :3        → candidate-source-v1.ts、home-v1.ts
src/platform/wechat/speed-test-runtime.ts:3 / :4 → home-v1、public-egress
server/adapters/cloudbase/business/ranking-release.ts:3 → manifest.ts
```

`http-response.ts` ← `public-egress.ts`；`network-metadata.ts` ← `manifest.ts`；三者均活，未动。

---

## 2. F16 / F17：3 个死 env key（前端）

`VITE_PRECISION_NETWORK_INFO_PUBLIC_IP`、`VITE_PRECISION_SPEED_TEST_EGRESS`、`VITE_PRECISION_SPEED_TEST_QUALIFICATION`

| 文件:行 | 改动 | 行数 |
| --- | --- | --- |
| `tests/support/clean-env.ts:21-23` | 删 3 个清单项 | -3 |
| `tests/hub-trusted/rendered-wiring.test.ts:34-36` | 删 3 个键 | -3 |
| `tests/speed-test-home/rendered-start.test.ts:38-40` | 删 3 个键 | -3 |
| `tests/speed-test-home/rendered-start.test.ts:22,50` | `buildHome()` 去掉 `legacyDetails` 参数与 `process.env` 赋值 | -2 / +1 |
| `tests/speed-test-home/rendered-start.test.ts:335-346` | 删 `legacyDetails` 合成夹具，页面断言全部保留（`暂不可用`、零请求、无查询按钮） | -17 / +2 |
| `tests/speed-test-home/release-runtime.test.ts:41-43` | 删 3 个 `define` 注入 | -3 |
| `tests/speed-test-home/release-runtime.test.ts:14-24,51` | 删 `LEGACY_DETAILS` 常量与 `retired-egress\|retired-details-ip\|VITE_PRECISION_NETWORK_INFO_PUBLIC_IP` 反向断言 | -13 / +1 |

**没有需要删的声明**：`env.d.ts` 只声明了 6 个 `VITE_PRECISION_SPEED_HUB_*` 键，这 3 个键从未被声明（这也是它们早已无法在 src 里被类型安全引用的原因）；`.env.example` 同样只有那 6 个键。

### `rg` 核实

```
$ rg -n "NETWORK_INFO_PUBLIC_IP|SPEED_TEST_EGRESS|SPEED_TEST_QUALIFICATION" -g '!node_modules' .
./server/adapters/cloudbase/business/ranking-integration.md:46:  VITE_PRECISION_SPEED_TEST_EGRESS='' pnpm build
```

仅剩 1 处：旧 CloudBase 交付脚本的文档命令前缀，属 T56/T58 的旧云交付面，**未动**（见「发现但没删」）。

---

## 3. H19：Hub 的 notifications 全组（整条链）

### 删除内容

| 位置 | 行数 | 说明 |
| --- | --- | --- |
| `src/platform/notifications/mod.rs` | 220 | 派发编排、`check`、`smoke`、渠道构造 |
| `src/platform/notifications/settings.rs` | 137 | `NotificationSettings`/`Route`/`SmtpSettings`/`TelegramSettings`/`BarkSettings` + `validate()` |
| `src/platform/notifications/templates.rs` | 135 | 事件枚举、环境标签、有界模板 |
| `src/platform/notifications/dispatch.rs` | 229 | 逐路派发、重试提示、抑制 |
| `src/platform/notifications/tests.rs` | 135 | 内部用例 |
| `src/integrations/notifications/{mod,http,http_mock,bark,telegram}.rs` | 7+189+85+135+158=574 | Bark/Telegram 适配与共享 HTTP 客户端 |
| `src/integrations/notifications/{http_tests,bark_tests,telegram_tests}.rs` | 136+228+261=625 | 适配器用例 |
| `src/mailers/{mod.rs,operations.rs,operations/tests.rs}` | 4+183+387=574 | `Operations`/`SmtpSettings`，除通知外零调用方 |
| `src/tasks/notifications_check.rs` | 22 | 受管任务 |
| `src/tasks/notifications_smoke.rs` | 22 | 受管任务 |
| `tests/notifications_ops.rs` | 79 | 任务级集成用例 |
| `docs/wiki/notifications.md` | 73 | 使用页 |
| `docs/server-notifications.md` | 22 | 技术参考页 |
| `Cargo.lock` | 72 | 去掉 `lettre`/`email-encoding`/`email_address`/`hostname` 等 |

引用点改动：

| 文件:行 | 改动 |
| --- | --- |
| `src/platform/settings.rs:17,64,75,197,318,409` | 删导入、`PlatformSettings.notifications` 字段与默认值、`validate()` 调用、`ValidatedPlatform.notifications` 字段与构造 |
| `src/platform/mod.rs:7` / `src/integrations/mod.rs:3` / `src/lib.rs:6` | 删模块声明（`mailers` 整模块删除） |
| `src/tasks/mod.rs:9-10` | 删两个任务声明 |
| `src/app.rs:301-302` | 删两个 `register_tasks` 注册 |
| `src/tasks/purge_miniapp_sessions.rs:3,20-25` | **只删通知派发**，`Session::purge_inactive` 与「小程序会话清理完成」日志原样保留；失败改为 `?` 直接冒泡（退出码语义不变） |
| `Cargo.toml:16` | `loco-rs` 特性去掉 `mailer` |

### `rg` 核实

```
$ git grep -n "notifications" HEAD -- config/
(0 命中：四份 yaml 都没有 notifications 段)

$ rg -n "notifications|NotificationSettings|mailers::|SmtpSettings" src/ config/ tests/
(0 命中，删后)
```

`purge_miniapp_sessions` 的非通知职责确认：清理逻辑与 `tests/tasks/purge_miniapp_sessions.rs`（批次上限、可重复、不删活跃会话）完全保留。

### 文档退役（同交付）

- 删 `docs/wiki/notifications.md`、`docs/server-notifications.md`。
- `docs/wiki/README.md:12` 导航去掉「三渠道告警」。
- `docs/wiki/status.md`：删表格行与「## 三渠道服务端告警」整节。
- `docs/wiki/configuration.md:81,114`：去掉 `settings.platform.notifications` 候选键与「Redis / 通知」合并行。
- `docs/wiki/applications.md:71`：清理任务的「告警参考」句改为「失败只体现为任务退出码，不再触发任何告警」。
- `docs/wiki/deployment.md:56`：删「外部通知」。
- `docs/wiki/precision-speed.md:245,255`：删指向已删页面的通知路由链接与「通知开关」措辞。
- `docs/miniapp-platform-roadmap.md:47`：运维基础能力行改为「三路告警已随通知子系统退役」。
- `docs/configuration-design.md:35`：过时的「被通知语义错误拦住」例子换成 `Redis` 配置结构。
- **历史验收记录按证据保留**：`docs/miniapps/precision-speed/d5-*.md`、`docs/verification/*`、`docs/archive/*` 仍提到通知，未改写。

### OpenSpec

新建 `openspec/changes/retire-server-notifications/`（`proposal.md`、`tasks.md`、`specs/server-notifications/spec.md`），以 `## REMOVED Requirements` 退役全部 3 条 requirement，每条附 Reason/Migration（REMOVED 只需名称，不需 Scenario）。`openspec/specs/server-notifications/spec.md` 保留到归档时由 delta 移除。

---

## 4. H20：`public_egress` 的 `enabled`

| 文件:行 | 改动 | 行数 |
| --- | --- | --- |
| `src/miniapps/precision_speed/public_egress.rs:20,27` | 删 `PublicEgressSettings.enabled` 字段与默认值 | -3 |
| `src/miniapps/precision_speed/public_egress.rs:99-101` | 删 `if !self.settings.enabled { return Err(Unavailable) }` | -3 |
| `src/miniapps/precision_speed/public_egress_tests.rs:36-41` | `settings(enabled, limit)` → `settings(limit)` | -1 |
| `src/miniapps/precision_speed/public_egress_tests.rs` | 默认值用例改写：默认不再闭锁，改为「不可确认来源仍计配额」；`enabled` 作为未知键被拒绝 | -19 / +17 |
| `src/miniapps/precision_speed/candidate_tests.rs:178` | 夹具去掉 `"enabled":true` | -1 / +1 |
| `tests/requests/precision_speed_public_egress.rs:311-352` | 「closed」分支删除，循环改为 3 组 ingress 断言（未知/直连/错误对端仍 503、配额仍 429） | -13 / +8 |
| `tests/requests/precision_speed_public_egress.rs:363-379` | 线上用例去掉 `enabled` | -1 / +1 |
| `tests/config_check_cli.rs:252-268` | 用例改名，`enabled` 列入非法键，合法值改为 `{}`/`{requests_per_minute: 1}` | -3 / +3 |
| `docs/api/README.md:83` | 去掉 `public_egress.enabled`、「功能关闭」措辞与「启用条件」锚点 | -1 / +1 |
| `docs/wiki/precision-speed.md:99,104,111` | 去掉「默认关闭」与 `enabled: true` 启用步骤；停用改由 `ingress`/`trusted_proxies` 承担 | -6 / +6 |
| `docs/wiki/deployment.md:48-50` | 节标题「额外启用条件」→「入口前提」，说明没有独立开关 | -3 / +3 |
| `docs/wiki/status.md` 公网自查条 | 「默认关闭」→「没有独立启用开关，来源无法确认时仍 503」 | -1 / +1 |

**顺序问题**：删掉开关后剩余顺序为「查询语法 → 配额 → 来源」，`source()` 只在配额扣减成功后调用，超限时不读取连接来源（`public_egress_tests.rs` 的 `no_source` panic 探针覆盖）。

### OpenSpec

新建 `openspec/changes/remove-public-egress-switch/`，规格增量只加一条 `ADDED Requirement: 公网自查不设独立启用开关`，含 4 个验收场景（可信来源 200 / 来源不可确认 503 / 超限 429 且不读来源 / 写入 `enabled` 预检失败）。`docs/api/openapi.json` 无需结构变更（`cargo api-docs --check` 报「已同步」）。

---

## 5. F6：`capabilities()` 的 5 个死判断（前端）

| 文件:行 | 改动 | 行数 |
| --- | --- | --- |
| `src/features/community/hub-r7-client.ts:25` | 删 `CommunityOptions.capabilities` 接口字段 | -1 |
| `:81-83` | `send()` 去掉 `cap` 与 `(write ? cap.write : cap.read) !== true`，只留 `!enabledPort` | -2 / +1 |
| `:129-132` | 删读取完成后的 `capabilities().read !== true` 分支 | -4 |
| `:144` | `readScope` 只判 `!session \|\| session.kind === 'unavailable'` | -1 / +1 |
| `:164-165` | `getProjected` 删二次 `capabilities().read` 判断 | -2 |
| `:229` | `canWrite` 只留 `enabledPort && !disposed && !transportFailed` | -1 / +1 |
| `src/platform/wechat/hub-trusted.ts:352` | 删 `capabilities: () => port ? {read,write:true} : {false,false}` | -1 |
| `src/features/community/hub-r7-integration.md:15` | 去掉「读与写可独立关闭 / `capabilities` 是组合层传入的可用性」 | -1 / +1 |
| `tests/community-hub-r7/client.test.ts:31,74-75` | 删 `controls` 夹具与 `capabilities` 传参 | -2 / +0 |
| `tests/community-hub-r7/client.test.ts:245-262` | 「停写只读」段落删除（该场景随能力门消失），其余断言保留 | -8 / +1 |
| `tests/community-hub-r7/client.test.ts:344-360` | 「读能力」闭锁段删除，用例改名 | -4 / +1 |
| `tests/community-hashtags/hub-topic-client.test.ts:268` | 删 `capabilities` 传参 | -1 / +1 |
| `tests/hub-session/session.test.ts:337` | 删 `capabilities` 传参 | -1 / +1 |

### F7 前置核实（成立）

`hub-r7-client.ts:46-47` 的 `enabledPort` 要求 `base && environment.trim() && port?.appBase === base && port.environment === environment`，严格强于 `capabilities()`（后者只判 `port` 是否存在）。因此 `enabledPort` 为真时 `port` 必存在，`capabilities()` 恒为 `{true,true}`，5 处判断运行时永不成立。删后 `enabledPort` 保留（F7 必留）。

### `rg` 核实

```
$ rg -n "capabilities" src/ tests/
(0 命中，删后)
```

---

## 测试对比

### 前端（`node --test tests/`）

| 时点 | tests | pass | fail | skip |
| --- | --- | --- | --- | --- |
| 删前（`98ee2aa`，本工作树实测） | 678 | 662 | **15** | 1 |
| 删后 | 664 | 648 | **15** | 1 |

删 14 个用例（`egress.test.ts` + `transport.test.ts` 的 14 个），tests 与 pass 同步 -14，**fail 保持 15**。失败集合逐文件比对完全相同（`diff` 空），31 条 `✖` 明细在删前后都是同一批：

```
tests/cloud-media-cos/adapter.test.ts
tests/cloud-media-cos/wechat-review.test.ts
tests/cloud-media-maintenance/execution.test.ts
tests/cloud-media-maintenance/inspection-sdk.test.ts
tests/cloud-media-maintenance/runtime-sdk.test.ts
tests/ranking-client/anonymous-ranking-page.test.ts
tests/result-reporting/original-round.test.ts
tests/speed-test/candidate-core.test.ts
tests/speed-test-home/v1-home.test.ts
```

任务书给的基线 702/686/15 属 `e95f0a4`；本工作树基线是 dev@`98ee2aa`（T58 S0 已合流），所以绝对值不同，判定标准（fail 仍是 15）满足。

其他前端门禁：`pnpm typecheck` 通过；`pnpm build` 通过（主包 1.40 MB）；`pnpm spec`（openspec validate --all --strict）8 passed / 0 failed。

### Hub（`cargo test --workspace --locked`）

| 时点 | `#[test]`/`#[tokio::test]` 函数数 |
| --- | --- |
| 删前（`HEAD`） | 510 |
| 删后 | 476 |

减 34 个用例函数。四个门禁全绿：

```
cargo fmt --all -- --check                      → ok
cargo clippy --workspace --all-targets --locked -- -D warnings → Finished（0 warning）
cargo api-docs --check                          → docs/api/openapi.json、openapi-service.json 已同步
cargo test --workspace --locked                 → 全部 test result: ok（331 lib + 各集成 target，0 failed，8 ignored）
```

`openspec validate --all --strict`：23 passed / **1 failed**。唯一失败是既有的 `extend-precision-speed-throughput-endpoints`（`MODIFIED "候选 API 和排序稳定"` 文本过长 + 一条历史 MODIFIED 找不到目标），删前即 21 passed / 1 failed，与本次无关，未修。

### 依赖与 Cargo.lock

去掉 `loco-rs` 的 `mailer` 特性后 `Cargo.lock` 自动裁掉 **72 行**：`lettre`、`email-encoding`、`email_address`、`hostname` 及其独占依赖。没有新增依赖，也没有因删代码而残留未使用依赖（clippy `-D warnings` 通过）。

---

## 发现但按边界没删的项

**交给第 2 批**

1. **F12 的 `manifest.ts` 内部校验**：`platform/speed-test/manifest.ts` 按任务要求保留（`ranking-release.ts:3` 仍 import `DEFAULT_SPEED_TEST_MANIFEST`、`readEnabledNodes`）。删掉 egress/transport/qualification 后，`SPEED_TEST_METHODS`、`readSpeedTestQualification`、`supportsProfile`、可变方法/端点校验等已无 src 运行消费者，只剩 `tests/speed-test-http/fixture.ts`（`SPEED_TEST_METHODS`）和发布登记（空清单）。约 200 行，属 F12/F23，改动会牵动 `ranking-release.ts` 与两个发布登记，留第 2 批。
2. **F19 `VITE_PRECISION_SPEED_TEST_MANIFEST`**：仍是**活**键（`src/features/ranking/ranking-services.ts:21` 读取，`import.meta.env?.` 可选链形式），因此不能按死键删；它的简化依附 F12。
3. **F2/F3/F4/F8/F9/F10/F22 与 H4-H7、H11-H13**：第 2 批范围，未动。

**交给第 3 批（需用户裁定）**

4. 广告位（F18/F20）、`Capabilities` 6 项（H1/H2/H18/H21）、旧云整组（F5/F21）、媒体三键（F14/F15）、M1 时间窗。

**本次发现但既不属任何批次、也没删**

5. `server/adapters/cloudbase/business/ranking-integration.md:46` 仍写 `VITE_PRECISION_SPEED_TEST_EGRESS='' pnpm build`，是 F16/F17 删除后唯一的文本残留。该文件属旧 CloudBase 交付面的使用说明（T56/T58 的地盘），改动它会把本次差异扩散到旧云文档，故留在原位。
6. `src/platform/speed-test/README.md` 的验证命令仍写 `tests/speed-test-http/*.test.ts`，该目录删后只剩 `fixture.ts`。文件本身描述的是仍活着的 `home-v1`/`public-egress`/`manifest`，不宜整页删；命令片段属历史验证记录。
7. `docs/product/hub-only-cutover-preparation.md:54` 的「无引用候选判定」把 `{index,egress,qualification}.ts` 记为「不在导入图但属测速范围」，本次已实际删除。该页是退云准备期的判定记录，留作历史。
8. `docs/miniapps/precision-speed/d5-*.md`、`docs/verification/*`、`docs/archive/*` 里对通知与 `public_egress.enabled` 的描述：历史验收证据，按仓库惯例不改写。
9. `src/platform/startup.rs` 的 `catalog`/`health` `#[allow(dead_code)]`（H23）：不在第 1 批，未动；本次也未新增任何 `#[allow(dead_code)]`。
10. 前端 `src/features/ranking/`、`src/features/community/pager.ts`、`src/features/community-media/**`：按任务边界完全未改（本工作树的 `features/ranking/` 仍在，T58 的排名删除只合流了 S0 部分）。

## 未做与限制

- 未跑 Bruno（`python3 tests/bruno/run.py public-egress`）：本机无 `bru` 依赖前置确认，Rust 侧同源护栏用例已覆盖 200/HEAD/参数拒绝/配额/两应用隔离。`remove-public-egress-switch` 的 2.2 因此保留未勾选。
- 前端 lint（`pnpm lint`）未纳入本任务的验证清单，未跑；`pnpm typecheck`/`build`/`spec` 与 `node --test` 全跑。
- Hub 测试库用 `127.0.0.1:5432` 上的专用库 `miniapp_hub_test`（角色 `miniapp_hub_test_runner`，通过 `tests/common/db.rs` 的回环身份与权限护栏），本工作树 `.env` 为本地未提交文件。
