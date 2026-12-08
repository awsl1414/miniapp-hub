# R7 + B2 标准装配候选验证

`PS.COMMUNITY.R7-B2-RUNTIME.Apply` · Orca `task_82e338a33d79`。本候选只交接 Hub 文字、作者与话题的标准装配。定向验收通过；工作区回归在 P2 头像用例失败，不能签收全工作区或批准合入。未提交、推送、上线或修改两仓主树及活动工件。

## 冻结输入与写窗

- 独立工位初始干净，初始及最终 `HEAD`、`dev` 均为 `f024ee442cf089d88711bac5c6085c762e6838b8`。只读对照 `ps-r7-runtime`：42 个跟踪路径的 `git diff --no-ext-diff --binary` SHA-256 为 `c8cb63a34a12f1bc565fadadf1d42bda448e4abb24a8106e561cfd451f89cf50`；排除原报告的 12 个新文件以 `LC_ALL=C sort` 排路径，再逐项 `shasum -a 256`，清单 SHA-256 为 `117b4f5f8f11a77c2d7c0e96c2c0ddae38d304ac0da432d9de391dc9ce339fdd`。恢复后两项完全相同。
- 只读对照 `b2-topics.HzwiIyVf`：`SHA256SUMS` 17/17，R7 恢复清单 54/54；独立 Git 索引写树 `57301dbb89c92777e52f085ffa934442ec3be6b0`。先检查再应用 `b2-only.patch`（`24991f6707d174b35f73849100ca8eb4764d7d354c0f537d5b6df9b340000799`），验 `b2-paths.sha256` 41/41；再检查并应用 `b2-assembly.patch`（`3a852f3b281a8019143cd403b82588fe16cb38634cc76b0717d5d807ac32bdbe`）。不从清掉的旧文字工位或旧前端夹具复原。
- 审查 14 路接线：迁移注册 1 路，三个话题模型和实体的模块注册 2 路，帖子游标/批量昵称可见性 2 路，OpenAPI 源与产物 2 路，Bruno 说明/运行器/文字断言 4 路，Rust 文字夹具/旧迁移断言/OpenAPI 断言 3 路。话题游标新增单独 scope；昵称仍按应用用帖子批量投影。保留冻结 R7 的 `src/app.rs` 与 `src/platform/{settings,runtime}.rs`，本次相对 R7 不改这些文件。B2 扩展同一社区控制器，不新增第二个能力开关或提供者。不改平台 F1/M1、认证、回调、订阅、K1、调度、Cargo；不占 R4、B3、D5/成绩或 S2 的注册。
- 相对临时接线，调整实际 CLI/标准 Hooks 定向验证、OpenAPI 概要和详情的数组上限（分别 2、5）、查询错误说明，以及 Bruno 入口：`text` 和 `topics` 使用真正的标准 Hooks，仅替换合成会话/T1 依赖；`moderation` 才注入受控社区与维护角色。未将夹具接入标准进程。未改 B2 Unicode 或事务实现。

## 标准组合与合成启停

- 缺配置时标准 Hooks **不注册**社区。显式启用后差集为 14 个 `(方法, 路径)`，与生成 OpenAPI 一致（原 R7 12 项和匿名可读 `GET /topics`、`GET /topics/{topicId}/posts`）。Loco 注册共同的 `{app}` 路径模板，控制器依已登记应用 ID 限定作用域；未注册或未批准的应用返回 `404`。写入口必须用当前同应用会话和既有动作头；跨应用凭证不能写。启用应用的 `canModerate` 仍为 `false`，不存在正式举报、维护、图片、附件或 `202`，也不回退到 CloudBase。对照 `HEAD` 的 OpenAPI，移除旧受控举报维护 4 路、加入话题 2 路，非社区路径定义不变。
- 首提可带最多 5 项 `topics`；每项仅含 `{topicId}` 或 `{name}`。`revise` 可带话题，`retryUnchanged` 不收额外字段，只重用已保存快照。概要按序最多显示 2 项并给出真实 `remainingTopicCount`；详情按序全量并为 `0`。旧无话题帖读取 `[]` 和 `0`，`moreTopics` 既不是入参别名，也不会出现在响应。最后一帖删除后公开搜索不返回该话题，已知话题 ID 仍能直达零帖页。R7 原版同键重放、`submission_superseded`、`action_unattributed`、作者删除与案件保全语义不变。

以下仅复现本文记录的历史固定版本，不适用于[新版标准文字社区候选](../../wiki/precision-speed.md#标准文字社区候选)。操作只限获准的本机隔离配置；不要使用共享实例或生产库。先按[验证环境](../../../tests/README.md)新建独享回环 PostgreSQL。历史版本的 `config/test.yaml` 是可复制的回环模板（数据库地址故意不可用，必须改成专库引用）；不要将真实秘密放到文件。只在批准的**同一** `settings.platform.apps[]` 项设置：

```yaml
enabled: true
wechat:
  # 保留该应用既有 app_id 与 secret_env
  stable_token: true
capabilities:
  text_safety: true
  precision_speed_community:
    cursor_key_env: PS_COMMUNITY_CURSOR_KEY
```

将配置保存为 `config/community-loopback.yaml`，服务绑定 `127.0.0.1`；替换下列合成应用键并保持端口与配置一致。首次在空隔离库迁移时，运行 `target/debug/miniapp_hub-cli db -e community-loopback migrate`。以下读请求不调用微信；合成登录和 T1 写入请用本报告的标准 Hooks 测试，勿把合成码发到真实微信端点。

```sh
export PS_COMMUNITY_CURSOR_KEY="$(openssl rand -base64 32 | tr '+/' '-_' | tr -d '=\n')"
CARGO_NET_OFFLINE=true cargo build --locked --bin miniapp_hub-cli
target/debug/miniapp_hub-cli start -e community-loopback --no-banner --port 5150
# 另一个终端；将 precision-speed 换为获准配置里的应用键
base=http://127.0.0.1:5150/api/v1/apps/precision-speed/community
curl --noproxy '*' -i "$base/posts"
curl --noproxy '*' -i "$base/topics?query=%E5%AE%BD%E5%B8%A6"
```

预期两项 `200`、`Cache-Control: no-store`、空专库均 `items: []`；另一个未批准的应用读社区 `404`。缺同应用 T1、缺密钥或密钥不合规会拒绝启动；不能用别的应用的 T1 兜底。停用时先停止进程，只删除原应用的 `precision_speed_community` 项，再以同一专库启动；两项应为 `404`，不删应用登记、帖子、话题或回执，不回退迁移。恢复前核对原应用、同应用 T1 和原独立密钥，恢复该项并重启。替身登录/写入后的数据保持性由下列同库停用复验确认。

## 迁移与验证结果

- 标准 CLI 从 `before_tables=0` 一次全迁，账本 25 项；保留 `HEAD` 原 23 项顺序，新增冻版 `112725`（R7 `ps_community_text_posts_no_pending`）再 `115838`（B2 三张话题表）。未登记 R4 `120425`、B3 `123806` 或 D5/成绩；后者在并行候选包含更早的 `001438`、`003539`、`011342`，交叉合流时需重新核对历史/注册，不把本次顺序当合流迁移方案。两件冻版迁移文件内容未改。
- 升级用例明确截到 R7 `112725`，先写合成文字帖，再单步上 B2，按完整行比较旧帖未改、三张新表为空、读回空话题。合成空话题表回退一项后原帖逐行相同，写 `pending` 仍由 R7 同名约束拒绝；再上 B2 后逐行相同。另以定向 R7 用例确认模拟旧 `pending` 库被拒绝且原行完全不动；只有受控样本改为非 pending 才可迁移。回退仅证明合成无话题库存的边界：B2 `down` 会删除话题表，停用用配置，不能据此回退真实库存。

| 验证 | 实际结果 |
| --- | --- |
| `cargo test --locked --test platform_runtime_cli r7_b2_real_start` | 1/1。标准 CLI 三次成功启停：无配置、同应用显式启用、移除能力后重启；另四次拒绝启动（同应用缺 T1、无效密钥、缺密钥、复用秘密），拒绝前应用/声明/会话为 0。15 次业务回环请求，不含就绪探针。未批准和未登记作用域不开放，正式维护/举报和图片路径不开放。 |
| `cargo test --locked --test precision_speed_community_topics` | 5/5。标准 Hooks TCP 用例 28 次请求：合成作者及错应用登录、早期文字空投影、有序三话题、匿名精确搜索和话题页、本人详情、错误作用域、禁用端点、错误 JSON、关停与恢复、删除归零。T1 合成替身在两次合法发布共 7 次文本检查；错误请求后仍为 2 帖/2 回执/3 关联。停用、恢复原帖逐行一致，停用期间回执与关联不变。删后无公开帖和可搜项、旧话题可直达、0 关联/3 话题名/3 回执。其余定向用例覆盖升级、前缀/包含/排序、审核问题、预算、并发、故障回滚及仅在夹具中的维护下架。 |
| `cargo api-docs`、`cargo api-docs --check`、`cargo test --locked --test mod openapi` | 生成、同步检查和 Rust 7/7 通过。对照默认与标准启用路由、严格 `oneOf`、重提 DTO、稳定错误、原回执例、概要/详情范围和字段。 |
| `python3 tests/bruno/run.py topics`、`text`、`moderation` | 依次 10/10、32/32、23/23；测试断言分别为 10+10、62+32、46+23，均无遗漏/跳过；前两套标准 Hooks 加合成依赖，最后一套仅为受控维护。三套单独建 schema 并成功退出。 |
| `cargo test --locked --test precision_speed_community_text --test precision_speed_community_moderation` | 工作区提前终止后补跑受影响的两个定向目标：文字 10/10、受控维护 4/4。已有 22 次 R7 文字 Hooks 请求随这个目标执行，不计入新增差集；未重跑 R7 双套旧矩阵、C2 79 HTTP 或独立 Unicode 向量目标。 |
| `cargo fmt --all -- --check`、`git diff --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings` | 通过；无检验阈值变动。 |
| `cargo test --workspace --locked` | **失败（101）**。候选仅跑一轮；`miniapp_hub --lib` 210 通过、1 失败、6 忽略，Cargo 未继续执行所有集成目标。P2 `p2_real_upload_review_projection_and_release` 于 `tests/fixtures/miniapp_media_safety_m1/avatar.rs:286` 实得 `408`、预期 `204`（头像流程内），与已有资料擦除超时记录不能直接等同。保留 `workspace.log`；不调整超时、不改平台、不重跑工作区，尚无本轮失败根因或基线因果结论。 |

标准差集共 **108 次**实际业务 TCP 请求（15 CLI + 28 标准 Hooks 主用例 + 65 Bruno，其中 23 仅维护夹具）。除此以外的定向内部/原回归不相加。接线输入原 CLI 日志 `cli-input.log` 保留：旧 R7 断言要求 `/topics` 为 404，候选实际为 200；仅按 B2 活动合同更新该过时断言。构建链接器有 turbojpeg 重复调试映射告警。Rust 1.100.0、PostgreSQL 17.12、Bruno 4.4.0；锁定依赖本机离线。未使用共享库、Redis、外网、微信、DevTools、真机或生产。结束时专库 `verify_` schema 及测试角色连接均 0，PG PID 70840 已退、62824 无监听，无本工位 CLI/Bruno 子进程，实例目录和合成凭据已清理。

## 保全与移交

本机证据目录：`~/.local/state/miniapp-hub/orca-closeout/r7-b2-runtime.Wwf0muyl`。有原 R7 跟踪补丁、12 个新文件原件归档及逐项清单、B2 全量原交接、恢复日志、CLI 空库迁移脚本/输出、定向与工作区原日志、退出码、三套 Bruno 脱敏计数及清理证据。归档无数据库数据或合成密钥。候选本体（不含本报告）89 路，差异树 `3ac5402294e8cc9fa71875d41ca9edbafadbe097`；`candidate.patch` SHA-256 `31ce9c5f015ca16b74b19f96e98537dfa1f08e0838ccaa75592e34c60faddd50`，`candidate.sha256` 清单 SHA-256 `7440b67c36f2f7c2cf436772194771647661efe437f682261f029337599cd7ab`，`docs/api/openapi.json` SHA-256 `ce477724cc9d10fc1a6f246c15cc11baa9f55daf8fbe83af841d768cd76a0b64`。已在干净 `git archive HEAD` 上实证补丁可用及 89 路内容逐项匹配。

从干净 `f024ee442cf089d88711bac5c6085c762e6838b8` 恢复时只选一条路径：最终候选直接用 `candidate.patch`，不要再叠加任何输入；历史复核可按本报告顺序用 `inputs/` 重新重建 R7、B2 两个输入层。

```sh
e="$HOME/.local/state/miniapp-hub/orca-closeout/r7-b2-runtime.Wwf0muyl"
(cd "$e" && shasum -a 256 -c SHA256SUMS)
git apply --check "$e/candidate.patch" && git apply "$e/candidate.patch"
shasum -a 256 -c "$e/candidate.sha256"
cp "$e/r7-b2-runtime-verification.md" docs/miniapps/precision-speed/
```

两主树只读核对：Hub `f024ee4` 的 `add-precision-speed-community`，前端 `HEAD=6dd885543e36f97260f1fe4a9fab7a167dca6440`、`dev=fc3b7d77071c1aceab2bb24dc380f8c2d28c29c0` 的 `adapt-community-to-miniapp-hub`（F7 与夹具第 8 节）。两仓 `openspec validate --all --strict --no-interactive` 分别 17/17、7/7。活动前端合同使用 `remainingTopicCount`，没有实际 F7 消费或页面联验；当前 Hub wiki 仍是 R7 单候选、主树 OpenAPI 仍旧。建议协调者先核接线指纹、独占窗无写者及 P2 原失败，再决定后续文档对账：Hub wiki/状态页把 R7-only 与此 R7+B2 候选分开、前端 F7 记录新候选但保留未消费，主树发布 OpenAPI 须随实物合流。此工位不再写共享注册，不勾 3.x/6.x/7.x；正式可信维护、B3/B4、真实库存、微信、目标环境和生产均待独立验收。证据核对后可交还写窗，不能以写窗释放替代签收或批准合入。
