# B2 话题候选与复验

本候选在冻结 R7 上实现文字帖话题，不启用生产。本文记录合成验收；正式共享接线尚未落地，不代表标准运行环境已部署 B2，也不替代 B3 或客户端联验。

## 基底与交接

- 工位初始 Git 状态干净，`HEAD`、`dev` 与 R7 工位均为 `f024ee442cf089d88711bac5c6085c762e6838b8`。只读核对 `ps-r7-runtime` 的 42 个跟踪路径（`r7-tracked.paths`），补丁 SHA-256 为 `c8cb63a34a12f1bc565fadadf1d42bda448e4abb24a8106e561cfd451f89cf50`。按 `LC_ALL=C` 排序、逐项校验并恢复 12 个冻结新文件，新文件清单 SHA-256 为 `117b4f5f8f11a77c2d7c0e96c2c0ddae38d304ac0da432d9de391dc9ce339fdd`；未复制 `r7-runtime-verification.md`。恢复后重新比较二进制差异和新文件清单；54 个路径的 `r7-restored.sha256` 整体 SHA-256 为 `bb67d3e3163741995c3c6b676feec7e105b77c5d66fad0712566de5283a9d073`，独立临时 Git 索引的基底树为 `57301dbb89c92777e52f085ffa934442ec3be6b0`，不改变正常索引。
- 在已恢复的 R7 上应用 `target/b2-evidence/b2-only.patch`，不要再应用 R7 补丁；从干净 `f024ee4` 开始时才先恢复 R7 跟踪补丁和按清单校验的 12 个新文件。`b2-only.patch` SHA-256 为 `24991f6707d174b35f73849100ca8eb4764d7d354c0f537d5b6df9b340000799`（41 路径，含 29 个新增，报告本身不入补丁）。`b2-only.paths` 列变更路径；`b2-new.sha256` 和 `b2-paths.sha256` 列新增和全部候选代码各路径散列，清单 SHA-256 分别为 `27184ee00848e85ba87ffc50341cd3f0f1fa5ae79b788ff98a24474ab26b278f`、`11d8df4eb4c1636e8287edfd0ca2246f10826915518aa53263cad2b0c41ce0ce`。
- `target/b2-evidence/b2-assembly.patch` 单列 14 个需组合复核的路径，SHA-256 为 `3a852f3b281a8019143cd403b82588fe16cb38634cc76b0717d5d807ac32bdbe`。候选文件齐备后才应用接线补丁。临时装配前留反向补丁，最终已经 `git apply -R`，逐项与冻结树的对应文件比较相同，并验证正向可应用。迁移/模型/实体注册、`posts` 的游标 scope 和批量昵称可见性接缝、R7 文字夹具和受影响断言、公共 OpenAPI 源和产物、Bruno 公用运行器及 README 留待协调者窗口。旧文字 R7 的「没有话题」断言与倒退一条迁移的做法不能照搬至组合版本，已在单列补丁中改为确认新投影及按名验证原 R7 约束。不要将旧公开产物当成 B2 签收依据。
- R7 的 app/platform/settings/runtime/auth、回调、调度、共用会话、Cargo 及依赖锁未产生 B2 净差异。未写任一仓主树、未提交/推送、未点 OpenSpec 任务、未归档，两仓工作版本不变。现有 R7 29 次 HTTP、Bruno 55/55、工作区 290/0/7，以及 B6/C2 的 79 次固定双仓 HTTP 没有重跑。

## 行为与职责

- 发帖或修订接收按序最多 5 个 `{topicId}` 或 `{name}`，两者互斥。保留原选择序号做位置化审核问题，公开关联按规范键保留首次出现顺序，ID 和同键名称可去重；正文中的 `#` 不产生话题。校验输入字节和标量上限，再验证 Unicode 字素，避免把单一长字素当作无界输入。未知、错应用的 ID 返回位置化 `422`。`mode:retryUnchanged` 只重用保存的私有话题快照，驳回修订不能靠重排或同规范键替换问题项。无话题首发和未修改话题的修订仍沿用 R7 摘要形状；受理失败回执与已被替代版本的语义不变。
- `topics` 拥有应用内话题 ID、规范键、私有选择、公开关联与计数，不写帖子。审核仍经平台 T1、同应用可信主体、`PostOrTopic` 和一次总体 deadline；首次发布前不持锁送审，不改提供者。workflow 在 R7 的最终会话/动作/草稿栅栏内，把公开状态、话题名/关联/计数、回执一起提交；按规范键次序写入/锁定。失败只保存当前私有版本快照与位置化问题，推进或移除即清除旧快照。删除和受控下架在原事务中解绑并重算最近一帖时间，零帖话题保留可直达 ID。计数不靠异步补偿，不扫全表重算。
- 迁移 `m20261130_115838_precision_speed_community_topics.rs` 在已合入的文字和冻结 R7 `112725` 之后登记；编号与检查时 Hub 主树、并列工位及本机 Git 历史不重复。通过 Loco 工位内临时生成和 SeaORM CLI 2.0.4 的指定表生成专属实体，未重生成其他实体。`(app_id, normalized_name)` 保证同键，复合外键隔离帖子和话题，唯一位置约束与 `0..4` 范围约束限定顺序，计数/版本使用安全整数范围。`ps_topic_active_keys`、`ps_topic_active_recent` 和 `ps_topic_public_feed` 分别支持名称键、近期与话题帖键集扫描；关联游标按 `(published_at_ms, post_id)` 降序，绑定应用、读者和话题。块内只读一致快照让页头、帖子与标签一致，每次翻页重新检查帖子当前公开、版本、发布时间，陈旧候选不返回。
- `GET /topics` 精确、前缀、包含依序；空查询按最近仍公开帖排序。前缀走 C 排序的字面范围，包含只读有限的 400 个活跃名称（另探测 1 项），不能确认请求结果时返回脱敏 `503`。`GET /topics/{topicId}/posts` 可混排两个现有分类，已知零帖返回空页，未知和跨应用均 `404`。概要最多 2 项及实际未展示的 `remainingTopicCount`；详情保留全量顺序、无未展示项。未链话题旧帖的 `topics: []`、`remainingTopicCount: 0` 来自真实空关联；不发 `moreTopics`，不产生图片、附件、待审、正式维护入口。

### Unicode 数据可复现

Unicode 18.0.0 NFC 复用锁定的 `unicode-normalization 0.1.26`，源码编译断言版本；R7 原有字素口径不替换。`unicode-segmentation 1.13.3` 标为 17.0.0，在 `q` 加 U+1ADE 处分段与上游不同（`unicode-probe.log`）。新话题按冻结上游允许字符的窄域分段；只抽取四张 UCD 派生表和完整 Unicode License V3，不移植客户端或旧后端实现。复现：对前端冻结提交 `fc3b7d77071c1aceab2bb24dc380f8c2d28c29c0` 的 `shared/community/topic-name.ts` 执行 `git show`，取同名 `const` 变量反引号之间的逐字内容、各加一个 LF；许可取最后一个块注释之间的全文。源文件 SHA-256 为 `a32695e85b4ff3d24e2f5bfe4dbf1ad4bd14546ce150eec0ccdf29f0fe8f696e`，四表和许可校验值见 `b2-new.sha256`。上游记录的生成入口是 `tests/community-hashtags/generate-unicode-data.py`，本轮离线按源提交提取，未从外网重取 UCD.zip。回归覆盖固定空白、单 `#`、NFC、Latin full fold（ß、带标记拉丁、非拉丁不折叠）、补充平面、变体选择符、Indic 和 Balinese 连写，以及 1/2/20/21 字素与 U+1ADE。第一次 Rust 用例捕获 Balinese 冻结夹具与通用 Indic 分段的差异，日志保留；已对齐冻结向量。

## 合成复验

独享 PostgreSQL 17.12，由本轮新 `initdb` 创建临时实例，仅监听 `127.0.0.1`；专库非 owner、非特权角色，只可创建隔离 schema，测试使用合成应用、会话及 T1 替身。未使用共享 DB、Redis、微信凭据、外网、IDE 调试或真机。命令在临时接线同时存在时执行。

| 检查 | 结果 / 证据（均在 `target/b2-evidence/`，另注明者除外） |
| --- | --- |
| `cargo test --locked --offline --lib unicode_18_reference_vectors` | 1/1，`recheck-unicode.log`。 |
| `cargo test --locked --offline --test precision_speed_community_topics` | 最终 5/5，无忽略，`recheck-integration-final.log`。覆盖空库迁移、R7 已有帖子向前迁移、合成标准启用及默认关闭、两分类、错应用与权限、首发交叠及首次名、并发归零、故障注入的发布/解绑回滚、陈旧候选、预算耗尽、审核问题索引与重提。下架在冻结受控维护夹具内验证；不证明正式维护授权。 |
| PostgreSQL 约束及计划 | `postgres-constraints.log`、`postgres-plans.log`；合成 5,000 话题/关联事务演示部分索引与复合键，实际索引扫描受 20/401/101 限制。负计数触发 CHECK，发布/解绑故障日志见 `postgres.log`。非生产容量测试。 |
| 定向格式与静态检查 | `cargo fmt --all -- --check`（`fmt-assembled.log`），`cargo clippy --locked --offline --lib --test precision_speed_community_topics -- -D warnings`（`recheck-clippy.log`）通过。初始编译及环境失败日志保留。 |
| 临时 OpenAPI | `cargo api-docs && cargo api-docs --check` 通过（`recheck-docs.log`）；定向社区 schema/status/安全响应检查 1/1（`final-openapi.log`），R7 待审迁移针对性复验 1/1（`final-old-focused.log`）。最终工作树已恢复 R7 OpenAPI；正式接线后必须重新生成，并验合并基底的路由差集、文档及 Bruno，不能用此文件的临时验收证明已经装配。 |
| Bruno 4.4.0 | 直接在回环例程跑 `topics` 10/10 请求、10/10 测试、10/10 状态断言；`bruno-topics-01.log` 及跳过全部头和正文的 `bruno-topics-01.json`。最终用临时 runner `python3 tests/bruno/run.py topics` 同为 10/10，无失败/跳过/漏跑（`recheck-bruno.log`、`target/bruno/topics-summary.json`）。旧整套未重跑。 |
| 清理 | `teardown.log`：剩余验证 schema 为 0，Bruno 无监听，PostgreSQL 已退出、端口无响应，本轮 `postmaster.pid` 不存在。原始日志仅含合成值，不含真实身份、会话凭据或审核文本。 |

## 后置工作

- 由协调者在共享窗口审阅 `assembly.paths` 与接线补丁。合并顺序要求冻结 R7 先于 B2；登记模型与迁移、游标窄接缝、合并生成 OpenAPI 和 Bruno runner，随后整体核对；本候选不占 R4、B3、B4、D5、S2 的接线窗口。不宣称已交付图片、附件、开放维护权限或生产。
- 客户端仓仅只读。冻结 `dev@fc3b7d7` 的旧 F7 文字包含历史 `moreTopics`，目标以主工作树 `6dd885543e36f97260f1fe4a9fab7a167dca6440` 当时的 C2 活动工件为准（`design.md` SHA-256 `3b1cd5d402c824e45cc25b2a6e50fec2316b551eb308d97a0ddc47cdc4631acb`，`contract-fixtures.md` SHA-256 `157875549abb892a026f1428154fc7aef98059dda3b6462d6938770ddc3d19a2`）。新 Hub decoder 只读取 `remainingTopicCount`，后续 C2 联验须实际跑 F7；未变更旧 CloudBase 分支、SDK 或小程序。完整 OpenSpec、wiki 使用及状态页由协调者在组合交付后同步，未以候选证据替代外部权限、真机或生产签收。
