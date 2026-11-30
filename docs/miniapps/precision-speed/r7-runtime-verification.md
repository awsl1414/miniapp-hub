# R7 标准装配候选验证

本轮签收范围是 Hub 本机标准装配、文字与作者 HTTP、合成库存迁移和发布契约。**默认关闭；不签正式举报／维护、可信清扫或生产启用。**

## 固定输入与候选指纹

- 工位 `ps-r7-runtime` 初始无改动，`HEAD` 和 `dev` 均为 `f024ee442cf089d88711bac5c6085c762e6838b8`，结束时引用不变。核对 `AGENTS.md`、活动变更与阶段派发；主树活动增量 SHA-256 为 `d2c6286417bc12a99f2b7f7673567a5840e7bbfa4221c4419d01e9f92f6600a6`，工作树基线副本 `db0228bdb2baa50fde056dd6e1c9255c9ce862a27803a764f6484d579116c59b` 较早，使用主树的 R7 重放裁定与 Hub-only 边界，不复制规格。冻结客户端夹具 `e00d87ddb7c5d089673e5535491b0b77edd4bc319fcd351d199c356bc1a53a7f` 使用已完成联验的版本，不用其后已更新的活动主树夹具冒充实测输入。
- 只读 `ps-r7-text-owner`，检查无暂存差异，核跟踪补丁 SHA-256 `c16d0baf04589d860f9d6bc7d48d6095afd355d6be10e4718f44f11feea05dd4`；对 11 个新文件逐项核 SHA-256，清单散列 `6e2402e9d57abad3b83c0d64c0d62d1fe5685a39bd454a7ac6fc0f96410ae717`，排除源报告。`git apply --check` 后只在本工位恢复，再核两项散列。源与联验工位最终跟踪补丁均仍为原散列。
- 最终候选：`git diff --no-ext-diff --binary | shasum -a 256` 为 `c8cb63a34a12f1bc565fadadf1d42bda448e4abb24a8106e561cfd451f89cf50`；新文件逐项清单（`git ls-files --others --exclude-standard`、排除本报告、`LC_ALL=C sort`、`xargs shasum -a 256`）散列为 `117b4f5f8f11a77c2d7c0e96c2c0ddae38d304ac0da432d9de391dc9ce339fdd`。发布 JSON SHA-256：`3982f973f212b171251783a8438a490ed70a4d0ca888d8be186129ac55edbb1e`。清单副本及本轮日志在 `target/r7-runtime/`。

## 标准组合与契约

- 没有默认模板变更。由部署配置持有人只在批准的 Precision Speed 登记项 `settings.platform.apps[]` 下显式声明 `enabled: true`、`wechat.stable_token: true`、`capabilities.text_safety: true`、`capabilities.precision_speed_community: {cursor_key_env: <独立大写环境变量名>}`。登记的内部应用 ID 决定能力作用域，不凭路由 slug、AppID 拼写或其他应用的 T1 自动授权。游标秘密为独立生成的 32 字节随机值，以无填充 base64url 注入；不能引用或复用其他用途的值。不将值写入 YAML 或日志。删除 `precision_speed_community` 能力并重新启动即可停用；不删应用、历史文字或动作回执。停用时不向 CloudBase 改道，原动作只在原 Hub 仍可用且有授权时查证，否则保持待查。
- `PlatformRuntime` 在应用持久登记前验证类型、同应用 T1 和秘密并准备社区；同一运行态在确认提交后发布。社区复用平台 `Sessions` 和当次准备的同一 `TextSafety`，不替换认证或微信协议。真实 CLI 正常启动创建平台微信客户端，HTTP 写入验证经正式 Hooks 以既有依赖接缝注入合成兑换和 T1 传输结果；没有真实出网。游标按已登记应用分配，拒绝缺失、非 canonical 长度、全零、跨社区应用重用及平台装配读取的其他秘密同值；实际密钥质量仍由持有人负责。
- 标准装配仅挂载 12 个文字／作者 method + path，实际启用后的路由集与生成契约完全一致；禁止通过夹具回退为第二套标准装配。举报与维护的 4 个操作只保留在原受控夹具，不进入标准 OpenAPI；`canModerate` 对标准运行态为 `false`。话题、图片、附件、可信作业仍未开放。没有新增 resolver、审核 provider、auth／回调／通知文件或第三方依赖。
- 首提严格只接 `draftId/category/title/body`；重提为互斥的 `retryUnchanged` 和 `revise`，两分支拒绝额外字段，要求 `mode` 和正安全整数 `expectedRevision`，`revise` 至少提供一个非空文字编辑字段。文字响应无 `202` 与待审投影，未经交付的富字段不接收也不输出。首提与重提 `409` 提供两个安全示例：`details` 只含 `kind`（`submission_superseded` 或 `action_unattributed`），不带资源或审核信息；实际两类 409 已由文字 Rust 与冻结双仓回环验证。

## 迁移与隔离验证

迁移 `migration/src/m20261130_112725_precision_speed_community_text_no_pending.rs` 是清单唯一新增项。用 Loco 生成空迁移后按预留编号登记，不改历史或顺序。`ADD CONSTRAINT … CHECK (state <> 'pending')` 同步验证现存文字行；失败不猜测归属、不改写库存。举报表不变。全量迁移从新 schema 跑；`legacy_pending_is_not_a_text_confirmation_or_silently_migrated` 单步回退后模拟旧 pending，升级被约束拒绝、整行完全不变；另将**合成**旧行改为非 pending 验证单步升级保留整行，回退仅移除新增业务约束，原有约束及行保留。受控维护用例在全迁后的库里仍创建并查询真实 pending 举报。未访问任何权威旧库；存在旧 pending 时保持停用，由有权方另作库存决策。未来合并按新基线核对迁移排序及升级路径，不直接复用本轮单步回退结论。

| 验证 | 实际结果 |
| --- | --- |
| `cargo test --locked --test platform_runtime_cli r7_real_start` | 1 通过：真实 CLI 两次成功启动（空配置、单批准应用），另四次拒绝启动（另一应用有 T1 不能替代同应用 T1、无效秘密、缺秘密、错误复用引用的值无效），拒绝前登记／声明／会话均零；7 次业务 HTTP（不含就绪探针）。 |
| `cargo test --locked --test precision_speed_community_text --test precision_speed_community_moderation` | 文字 10/10、受控维护 4/4。其中标准 Hooks 的独立回环用例有 22 次 HTTP：两个合成码兑换、文字写、仅本人 `mine:true`、T1 暂不可用与私有读回、7 个重提入参反例、本人删除及删后不可见、跨应用和未交付入口关闭。同应用审核替身收到 4 次调用。 |
| `cargo api-docs && cargo api-docs --check`；`cargo test --locked --test mod openapi` | 生成与检查通过；OpenAPI 请求目标 7/7（初次定向与最终工作区均通过，最终增加两种 409 事例断言）。默认路由差集无社区，正式启用的差集单独验。 |
| `python3 tests/bruno/run.py text` | 32/32 请求、62 个测试、32 个状态断言，失败／跳过／缺项均 0。 |
| `python3 tests/bruno/run.py moderation` | 23/23 请求、46 个测试、23 个状态断言，失败／跳过／缺项均 0。只签受控夹具。 |
| `cargo fmt --all -- --check`；`git diff --check`；`cargo clippy --workspace --all-targets --locked -- -D warnings`；`openspec validate add-precision-speed-community --type change --strict --no-interactive` | 均通过。 |
| `cargo test --workspace --locked` | 最终候选一轮，290 通过、0 失败，7 项原有忽略（Redis 专用外部前置、隔离子进程、固定 IP 数据构件）；未改超时。未移入其他分支候选或重跑 D5／P2／R11 独立验证。 |

Rust 1.100.0，PostgreSQL 17.12，Bruno 4.4.0。按 `tests/README.md` 建仅监听回环的新实例，以 SCRAM 登录、非所有者受限角色和每次随机 schema 验证。构建仅用本机锁定依赖缓存；提供给子进程的环境隔离，不读 `.env`，无真实微信或共享外部依赖。初次生成器 `-e test` 受不可连接配置拒绝，随后只对隔离实例用生成器；初次 CLI 测试编译因 reqwest 未启用 `json()` 失败，保留 `cli-initial-build.log`，改用现有 JSON 解析后通过。链接器有 turbojpeg 重复调试映射告警，不改依赖。退出前 `verify_` schema 及测试角色连接均 0，专用 PG PID 85484 已退、56031 无监听，未见本工位 CLI 或 Bruno 夹具子进程；删除专用实例目录及合成凭据。没有真实请求正文、令牌或连接串进入报告。

## 交接与未验

- 沿用 `task_4b2d2cd8be72` 固定候选 C2/R7 **79 次真实双仓 HTTP**（冻结报告 `ps-c2-text-owner-loopback/docs/miniapps/precision-speed/c2-text-owner-loopback-verification.md`）；不重跑同一差异、不将 79 次计入本工位新增 HTTP。它验证客户端实际消费两模式、归因 409、作者删除、换号与停写只在原 Hub 查证；本轮补标准装配、迁移、实际 OpenAPI 与 Bruno，并未改变已核文字／作者 wire。前端契约与使用页可链接本报告，明确 F4 的案件预置/核对只属受控夹具，目标包不得由此开放举报或维护；C2 页面与完整 C2/C3/C4 仍待验。Hub 使用页 `docs/wiki/precision-speed.md` 和状态页 `docs/wiki/status.md` 的「仅受控」须由协调者随合入同步为标准文字可显式启用、维护仍受控，将上方配置、拒绝和停用步骤移入使用页。本工位无这些路径写窗，不改两仓活动规格或任务勾选。
- D5／成绩组合已与本轮重合 `src/app.rs`、`src/platform/{runtime,settings}.rs`、迁移清单、OpenAPI 与 Bruno 公共清单／说明和部分 CLI／请求夹具，需在合并基线重新导出契约并核合成启用差集。预留编号与并列工作树无重号；R4/S2 当前未见相同迁移，未来持久登记可能共用迁移清单和平台装配／任务注册；正式社区维护／清扫须等 R4 划定可信驱动与能力所有权。未合并任何并列候选。
- 未验真实微信资格与生产、权威旧库存、宿主页面／DevTools／真机、富字段、正式维护或可信清扫；没有提交、推送、部署、改动源／联验工位或两仓主树。此报告只为隔离候选提供证据，不是上线许可。
