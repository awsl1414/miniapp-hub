# Hub 仓 README 与相关文档按最新代码更新

基线 `dev@14e7220`，全部改动在 `docs/` 与 `README.md` 内，未触碰 `src/`、`config/`、`tests/`、`openspec/`，未切分支。

真相源：`config/development.yaml`、`config/configuration-reference.yaml`、`docs/api/openapi.json`、`src/platform/settings.rs`（`LEGACY_CAPABILITIES`、`Domain::enabled`、`assemble()`、`validate_standard_callbacks()`）。

## 结论速览

- 缺口 1–5 全部核实为真，已按源码改成 `platform.<域>` 写法，并补上「域缺省开、写 `enabled: false` 才关」的实际语义。
- 缺口 6（旧 API 路径）核实后**未发现需要修改的条目**：`/platform/auth/*`、`claim-preview`（单数）、`precision-speed/candidates`、`public-egress` 均已是现行路径；残留的旧路径都出现在「已退役／返回 404」的合法叙述里。
- 另修两处清单外的事实错误：`docs/architecture.md` 里已改名的「测试小程序 b」，以及两处「游客认领尚未实现、返回 501」的过期状态（代码与 OpenAPI 均已实现该认领）。
- README 原有五节与命令表基本准确，只补了 `make scheduler` 一行并修正 `make openapi-check` 的说明。

## 逐条核实

### 1. `docs/wiki/privacy.md` 三处 `capabilities:` 配置块 —— 已改

核实：`src/platform/settings.rs:reject_legacy_capabilities` 与 `LEGACY_CAPABILITIES`（`:484-494`）确认 `capabilities` 写入即拒启，`profile_privacy → platform.profile.privacy`、`profile_avatar → platform.profile.avatar.enabled`、`phone_verification → platform.profile.phone`。实测旧写法确实拒启（见「验证」第 4 项）。

三处块分别改为：

| 位置 | 原文 | 现状 |
| --- | --- | --- |
| 本人资料与隐私（昵称） | `capabilities.profile_privacy` | `platform.profile.privacy`（`version` + `purposes`） |
| 设置和清除本人头像 | `capabilities.profile_avatar: true` + `capabilities.profile_privacy` | `platform.content_safety.media.origin` + `platform.profile.privacy`（`avatar` 用途）；显式写出头像的依赖链，不写 `enabled: true` |
| 验证、查看和解绑本人手机号 | `capabilities.profile_privacy` + `capabilities.phone_verification` | `wechat.stable_token` + `platform.profile.privacy` + `platform.profile.phone` |

描述文字同步：「在目标应用的 `capabilities` 添加 `profile_avatar: true`」→ 说明 `platform.profile.avatar` 缺省开、等图片审核与声明装配后即可用、写 `enabled: false` 才停用；两段停用步骤改为写 `platform.profile.avatar.enabled: false`、`platform.profile.phone.enabled: false`。三处段首的「默认关闭」改为域缺省开 + 装配条件（隐私声明没有内容不算装配，与 `assemble()` 中 `profile.privacy.enabled() && is_configured()` 一致）。

### 2. `docs/wiki/content.md` 三处 —— 已改

核实：`content_safety.text` 缺省开，装配只缺 `wechat.stable_token`（`assemble()` 文本分支）；`media` 缺省开但需要 `stable_token` + `callback` + `private_files` + 合法 `origin`，缺任一项按 `media_skip_reason` 跳过。

- L54：`给同一条目的 capabilities 添加 text_safety: true` → 说明 `platform.content_safety.text` 缺省开、装配只缺稳定凭证、写 `enabled: false` 才关。
- L56：`去掉 text_safety 或设为 false` → `platform.content_safety.text.enabled: false`。
- L64：`在该应用的 capabilities 配置中加 media_review.origin` → `在该应用条目的 platform.content_safety.media 下写 origin`。

同段「M1 默认关闭」与「停用…再移除 `media_review`」也属同一处旧语义，一并改为「缺省不装配（缺依赖时跳过并告警）」和 `platform.content_safety.media.enabled: false`。

### 3. `docs/wiki/wechat.md` 第 22 行配置块 —— 已改

核实：`customer_service` 缺省开，仅依赖 `wechat.callback`；有回调却没有任何消费者时，`validate_standard_callbacks()` 在预检阶段就以「已启用的微信回调应用缺少消费者」拒绝（实测见验证第 5 项）。原文的 `capabilities.customer_service_inbox: true` 已删除，块内只保留 `wechat`；并在正文写明「客服收件域缺省开，登记回调即作为文本消费者装配」以及必须至少有一个消费者的约束。

同文件「用上方 `customer_service_inbox: true` 开始收取」「再关闭消费者」两处旧键改为 `platform.customer_service` 的写法。

### 4. `docs/wiki/precision-speed.md` 第 594 行 —— 已改

`capabilities.text_safety: true` → 说明 `platform.content_safety.text` 缺省开、装配只缺 `wechat.stable_token`、写 `enabled: false` 才停用。

L19 / L194 / L477 的 `capabilities.speed_test_candidates` 是「旧键已退役、写入即拒启」的正确叙述，**保留未改**（`src/platform/settings.rs` 已无该键，`reject_legacy_capabilities` 只覆盖 `LEGACY_CAPABILITIES` 六项，预检仍会因未知键失败，叙述成立）。

### 5. `docs/architecture.md` 第 18 行 —— 已改

`settings.platform.apps[].capabilities` + 「默认关闭」→ `settings.platform.apps[].platform` 下每域一个 `enabled`、缺省全开、依赖不满足时跳过并告警。只改这一句的路径与默认语义，未扩写。

### 6. `docs/wiki/*.md` 的旧 API 路径 —— 无需改动（已逐条核对）

以 `docs/api/openapi.json` 全路径表逐条比对：

- `/platform/auth/sessions`、`/platform/auth/me`、`/platform/auth/sessions/current`：现行路径，`docs/wiki/applications.md`、`configuration.md`、`docs/api/README.md` 已正确。
- `claim-previews`：现行 OpenAPI 是 `claim-preview`（`src/controllers/miniapps/precision_speed_results.rs:55`）。`docs/wiki/` 内无 `claim-previews`；唯一出现处是 `docs/miniapps/precision-speed/design-conflicts-audit.md:13`，那是引用旧提交 `src/controllers/...:72-89` 的审计快照，改它会使历史证据失真，**保留**。
- `speed-tests/candidates`：现行是 `/precision-speed/candidates`。`docs/wiki/status.md:34` 与 `precision-speed.md` 中的出现均为「旧路径已 404」的说明，**保留**。
- `network-info/public-egress`：`docs/` 内无此写法，现行 `public-egress` 已在各页正确使用。

### README.md —— 小改

五节链接逐个校验均存在（`docs/wiki/local.md#本地启动`、`docs/wiki/README.md`、`docs/architecture.md`、`docs/api/README.md`、`tests/README.md`、`docs/miniapp-platform-roadmap.md`、`docs/miniapps/precision-speed/README.md`、`docs/archive/README.md`、`docs/openspec-stage-closeout.md`、`.worktreeinclude`、`.gitignore`）。命令表与 `Makefile` 对照后只有两处不准确，已修正：

- 缺 `make scheduler`：`Makefile` 明确区分 `dev`（`ServerOnly`，不跑调度）与 `scheduler`，README 只列 `make dev` 会让人以为定时任务随服务启动。补一行，并在 `make dev` 行注明只起 HTTP 服务。
- `make openapi-check` 说明写成「校验 OpenAPI JSON」，实际是三步：`cargo api-docs --check`、`check-api-design.py`、`check-api-docs-counts.py`。改为「核对 API 设计、生成物与源码同步及文档计数」。

其余行（`routes`/`health`/`docs`/`openapi`/`check`/`verify`/`bruno`/`spec-check`）与 `Makefile` 行为一致，未动。

## 清单外发现（已修）

1. **`docs/architecture.md` 里「测试小程序 b」是个已不存在的名字**（3 处：第 5、14、29 行）。示例小程序已由 `24c81b8` 改名为 `miniprogram-demo`（`product: miniprogram-demo`，路径 `/api/v1/apps/{app}/miniprogram-demo/items`）。改为「示例小程序 `miniprogram-demo`」。
2. **两处「游客认领尚未实现，如实返回 `501 not_implemented`」是过期状态**（`docs/wiki/status.md:40`、`docs/wiki/precision-speed.md:9`）。实地核对：`src/controllers/miniapps/precision_speed_results.rs` 注册并实现了 `POST /me/results/{resultId}/claim-preview` 与 `PUT /me/results/{resultId}/claim`（自 `ba9ce86`），`docs/api/openapi.json` 有这两个操作，`docs/api/README.md:143` 与 `docs/wiki/precision-speed.md:333` 都写「已实现」；全仓 `src/` 无 `501`/`not_implemented` 的生产返回（仅错误中间件与测试）。两处改为「已在 Hub 侧实现；小程序的游客令牌落盘与认领接线仍未交付」，与 `docs/pending-guest-claim-design.md` 记录的前端缺口一致。
3. **`docs/platform-capability-roadmap.md` 的旧配置键与默认语义**（该页自称平台能力状态的单一来源）。门名 `capabilities.profile_privacy` / `capabilities.phone_verification` / `capabilities.profile_avatar` / `text_safety` 全部换成 `platform.*`；状态列 `已实现·默认关闭` 的图例改为「域开关缺省开，但要写出声明内容或凑齐依赖才装配」。
4. **`docs/wiki/status.md` 一段默认语义**：手机号、头像、图片审核的「默认关闭」改为域缺省开 + 装配条件（与改后的 privacy.md 一致）。
5. **`docs/wiki/wechat.md` 回调消费者约束**：原文只说「启用一个实际消费者」，未写清缺消费者的失败形态；补上预检报错原文（已实测）。

## 保留未改（附依据）

- `docs/archive/**`：冻结，未动。
- `docs/platform-configuration-domains.md:121-123` 的 `profile_privacy` / `phone_verification` / `profile_avatar`：这三列是装配后的**能力视图名**（`Domains` 结构体字段、`/platform/capabilities` 响应取值），不是 YAML 配置键；同页 139-144 行的 `capabilities.*` 是迁移对照表，均正确。
- `docs/api/api-scope-design.md:71-92,164` 的 `profile_privacy` 等同名符号：是 `docs/api/api-design.yaml` 里的 `x-gate` 取值（`grep x-gate` 可确认闭集含 `profile_privacy`/`phone_verification`/`profile_avatar`/`private_files`），与已退役的配置键同名但语义不同，不是旧键残留。
- `docs/miniapps/precision-speed/r7-*.md`、`d5-integration-verification.md`、`docs/verification/**`：冻结的验证/证据快照，其中出现的 `capabilities.*` 描述的是当时事实。
- `AGENTS.md:53` 与 `.rulesync/rules/overview.md:60` 仍有「通用能力按 `settings.platform.apps[].capabilities` 逐应用开启、默认关闭」。这与改后的 `docs/architecture.md` 同源同错，但 `AGENTS.md` 由 rulesync 从 `.rulesync/rules/overview.md` 生成，超出本任务「只改 `docs/` 与 README」的边界，需另起改动后运行 `rulesync generate`。
- `docs/platform-capability-roadmap.md:43` 仍把已实现的 `GET /platform/capabilities` 标为「契约已冻结／待 W2 实施」，第 3.1 节也仍在「三、规划能力」下（该端点已在 `src/controllers/platform/capabilities.rs` 注册、在 OpenAPI 与 `docs/api/README.md` 计数中）。修它要把该能力从第三节移入第二节并重排编号，属于结构改动而非补一句事实，未在本任务内处理。

## 改动文件

```text
README.md                           |  5 ++-
docs/architecture.md                |  8 ++--
docs/platform-capability-roadmap.md | 20 ++++-----
docs/wiki/content.md                | 10 ++---
docs/wiki/precision-speed.md        |  4 +-
docs/wiki/privacy.md                | 85 ++++++++++++++++++++-----------------
docs/wiki/status.md                 |  4 +-
docs/wiki/wechat.md                 |  8 ++--
```

## 验证

### 1. `timeout 300 make openapi-check`

```text
cargo api-docs --check
python3 -B scripts/check-api-design.py
python3 -B scripts/check-api-docs-counts.py
...
  docs/api/README.md:54 路径表与 docs/api/README.md:52 一致（16 路径 / 23 操作）
  docs/api/README.md:83 路径表与 docs/api/README.md:81 一致（2 路径 / 2 操作）
  docs/api/README.md:95 路径表与 docs/api/README.md:93 一致（19 路径 / 24 操作）
  docs/api/README.md:125 路径表与 docs/api/README.md:123 一致（10 路径 / 13 操作）
  docs/api/README.md:151 路径表与 docs/api/README.md:149 一致（2 路径 / 5 操作）
  README 路径表覆盖客户端册全部 49 条路径

API 文档的路径与操作计数与生成物一致。
exit=0
```

### 2. `timeout 120 cargo api-docs --check`

```text
docs/api/openapi.json 已同步。
docs/api/openapi-service.json 已同步。
exit=0
```

### 3. `grep -rn "capabilities" docs/wiki/ docs/architecture.md | grep -v "已退役\|旧键\|迁移\|speed_test_candidates"`

```text
（无输出，exit=1）
```

即 `docs/wiki/` 与 `docs/architecture.md` 中已无「把 `capabilities` 当现行配置」的写法；剩下带 `capabilities` 的三行都是合法叙述，按上述过滤条件被排除：

```text
docs/wiki/precision-speed.md:19   旧 settings.precision_speed_catalog 与 capabilities.speed_test_candidates 会被预检拒绝
docs/wiki/precision-speed.md:194  旧的能力键 capabilities.speed_test_candidates 已退役，写入即被配置预检拒绝
docs/wiki/precision-speed.md:477  旧能力键 capabilities.speed_test_candidates 已退役
```

### 4. 改后配置示例实际过预检（临时 `config/development.local.yaml`，验证后已删除）

分别写入文档中的整段示例，逐个跑 `cargo loco config-check --environment development --target start`：

```text
昵称声明（platform.profile.privacy）                     → 配置预检通过；未验证运行依赖。
头像声明（media.origin + nickname/avatar 用途）          → 配置预检通过；未验证运行依赖。
手机号声明（stable_token + nickname/phone + 密钥引用）   → 配置预检通过；未验证运行依赖。
安全回调（只写 wechat.callback，客服域缺省开）           → 配置预检通过；未验证运行依赖。
三合一样例（media + privacy 三用途 + phone + files）     → 配置预检通过；未验证运行依赖。
```

对照：把同一应用改用旧写法时被拒，证明改动方向正确：

```text
配置预检失败：旧配置键 capabilities 已退役，按以下路径改写后重启：
capabilities.profile_avatar → platform.profile.avatar.enabled；capabilities.profile_privacy → platform.profile.privacy
```

### 5. 回调消费者约束（wechat.md 新增说明的实测依据）

登记 `wechat.callback` 但显式 `platform.customer_service.enabled: false` 且无图片审核：

```text
配置预检失败：已启用的微信回调应用缺少消费者
```

因此文中写「预检直接报…」而不是「启动报…」。

### 6. 链接检查

对 8 个改动文件逐个提取相对链接并检查目标是否存在，全部存在，无 MISSING。
