# M1 Community/Forum 业务绝对上界：隔离数据候选

授权 `msg_b8de091526b5`／`task_86ade8bcb64f`。**只有数据机制候选，不存在生产出生构造或调用，不签收实际受理、发送、取图或发布。**

## 固定输入和可复原件

开工及导出时独立工位 HEAD、Hub 主树 HEAD 和 dev 均为 `f024ee442cf089d88711bac5c6085c762e6838b8`。核主树工程指引、测试护栏、阶段收尾、社区活动规格、平台 M1/R5 规格。按记录只读 M1 时序、后台原会话/F1 的报告；B3 待审报告 SHA-256 `0bb6415a7fedceab2fe299bae85c2bd00e837cd4db968f487cf2abf9070e46ee`，其冻结 `36cb835cb0d16638311bc6974d1b6523911d1262` 见报告。未访问其他活工位，未叠 B3、F1、auth 或其他补丁。M1 归档 `PLAT.B3-M1.Apply` 外层 9/9，归档、清单与补丁六路径集合相符，解包和应用后分别核逐字 SHA-256 6/6；第一次错误按路径顺序（不是按集合）校验退出 1，保留 `baseline.log`，由 `frozen.log` 补证。

| 次序 | 项目 | Git 树 |
| --- | --- | --- |
| 0 | 干净 HEAD | `24823d0bd0bf22c0b11cf55cb703b70170f971a5` |
| 1 | 原 M1 冻结补丁 SHA-256 `15a3725649ebf6522ec9b2d8f661a6c3aeff746e41a7ffee8fe42d2aa5712b8f` | `389a1adb3e48f156d9146d497b62f42bc6a056db` |
| 2 | `candidate.patch` SHA-256 `e43b9f7c9580751f9375e0958c7cd51b18be10ab3b98160053f04571f11dd48f` | `7f2b56a5a4bf115c0ae45d9819d0f158f755ae61` |
| 3 | 仅本工位专测 `test-registration.patch` SHA-256 `b290e294cfe1c4caf069c7a9635dc59f35282a1087a82557509eb78f0004e504` | `6866ab1208b219fe46451126ba4a8fef89724c6b` |

每件先 `git apply --check`，不要用三方合并或把后件直接套 HEAD。正式候选四路径：M1 模型、唯一新迁移、两个 M1 夹具（详 `paths.txt`、`candidate-files.sha256`、`candidate-files.tar`）。生成实号 `m20261130_151805_miniapp_media_review_business_bound.rs`，不是参考的 150501；核独立工位和主树尾 `m20261129_184009_miniapp_profile_avatars.rs`，以及已记录平行 112725、115838、120425、123806、145717，实际 151805 无冲突。Loco 先生成再编辑；生成器布线只在独立工位临时用于实库验收，已反撤。`replay.log` 独立 index 做冻结/候选/临时注册逐件正反检查、逆到 HEAD 并复装候选，最终工位停在第 2 行状态；真实 index 与 HEAD 的每路径模式/blob/stage 相同，无暂存差异。无提交/推送、主线写入或正式 Migrator 注册。

## 机制和边界

- 在调用者原事务中，合成来源持有事务引用和精确 `ImageBinding`、原会话及绝对 Unix 毫秒。输入的 app、主体、版、attempt、槽、代次、摘要、固定 Community/Forum、原会话与原事务必须相同；无任意 row ID、信任布尔、F1/域外键借权、回执或旧日期来源。`SyntheticBirth`、插入以及数据时间谓词只在模型 `cfg(test)` 的私有子模块，不存在发布构建符号或面向其他模块的授权端口。显式合成值不是来源真实性或真实域会话有效性的证据；这轮不能证明真实权威输入、域组及会话/F1 栅栏。
- 原短事务中单条 INSERT 同生写入尝试和上界；不自启/自提交、不按相对预算计算。迁移新增可空 `business_bound_unix_ms`；非空只能用于 Community/Forum 且为正安全整数。AFTER INSERT 仅对真正插入的有界行用 PG `clock_timestamp()` 比较（在唯一键/FK 插入处理之后），要求新生 staged 未撤销未冲突，过期含等号报错中止原事务。冲突零写入；历史和普通 stage 继续空值。单独时间谓词按全范围 `FOR UPDATE` 后在另一条 SQL 单采 PG 当前毫秒，严格 `>`；空值拒绝。没有资格回执、时间窗续起、对旧 M1 deadline/F1/callback 的替代或物理 COMMIT 时间承诺，不把时间谓词真值当作已有业务许可。
- 有界行绑定身份、元数据和截止不可原地替换，旧行不可填，删除有界行拒绝。保留原主键、原工作版/代次键，并以有界行的 app/主体/版/槽唯一键防同一个工作槽换 attempt 或换代次重开窗口。旧普通 stage 的空值行仍可按旧机制存在，不能提升为新资格。DDL、TRUNCATE、所有者禁用触发器或绕过获准接口的直接写库，以及未来不同工作槽/版是否真正来自同一业务的判断不在承诺；未变更权限模型。仅向前迁移，`down` 拒绝。5 秒 DDL 锁超时、60 秒语句护栏不是生产耗时保证；不改 P2 护栏。
- 现有通用 Community 领取仍闭锁；不改冻结的 claim/取图/发布/ACK 或 S1/R4/S2/P2 路径。已发布历史取图及收件不收紧，35/40 分钟、48 小时定义不变。Hub 客户端无观察变化，前端无契约或接入影响，未改 OpenSpec/OpenAPI/Bruno/Wiki/前端或勾选任务。

## 验收

`build6` 离线锁定编出 lib 和 A2 并从 Cargo JSON 精确取二进制，散列和 `--exact --list` 展示每名恰一例；`run-with-registration` 最终 **7 通过／0 失败／0 ignored**。专库 PG 17.12，非 root，随机 IPv4 `127.0.0.1`，0700 data 和管理 socket，先核 PID、监听、HBA、路径及版本；合成 runner 非库 owner、非超级角色，专库权限及每例隔离复用 `Scope`，URI 只传测试进程，不继承 `PG*`/普通库 URI，合成 HTTPS/回调不出环回。脚本清理和独立复核均验 `verify_` schema 为零、PID/监听/socket/目录消失。

| 精确目标 | 证据 |
| --- | --- |
| `clean_and_upgrade_preserve_legacy` | 新空 schema 全迁移；另一 schema 从第一条到旧尾预置合法头像、历史 Forum 尝试和实际 M1 接收持久收件，保留每列和旧 35/40/48。用重复函数制造晚段 DDL 失败，独立连接核列、索引、账本及库存无半套；再迁移、`down` 拒绝，账本及历史无改。历史空值不合格、原键零写。 |
| `birth_is_atomic_and_exact` | 跨事务及错 app/主体/会话/场景/用途/版/attempt/槽/代次/摘要拒绝，独立连接提交前零、提交同见、正常回滚和真实过期 INSERT 报错均零半套；实际延迟约束在 COMMIT 拒绝，两表仍同时不可见。提交读回毫秒等值，调用普通 claim 仍零意图/期限/发票。 |
| `immutable_keys_and_exact_clock` | 使用持久真实绝对值和同一 SQL 比较的 `D−1/D/D+1` 为 `true/false/false`；另一分支的 `pg_blocking_pids` 同一真实锁边在 PG 钟到界前后都成立，放锁后拒绝。普通重投、新口同键、原工作版代次键以及同工作槽换代次均零写；修改缩短/延长/清值、改归属、删除及填旧拒绝，独立读上界不变。 |
| `early_equivalence_exact_app_and_scope` | 旧 M1 收件重投、精确 app/范围。 |
| `community_early_callback_ack_is_durable_without_publication` | 原 M1/R5 真合成路由和持久 ACK，未公开。 |
| `synthetic_wechat_fetches_real_f1_and_callback_is_durable` | 旧 Avatar/Profile 真 F1 环回取图、回执和提交失败 ACK 邻接。 |
| `concurrent_retry_waits_for_commit_and_preserves_app_scoped_conflicts` | 原 A2/R5 提交前无 ACK、重投和作用域冲突语义。 |

有临时注册和撤注册后的 `cargo clippy --offline --workspace --all-targets --locked -- -D warnings`、撤注册后的普通 `cargo build --offline --workspace --locked` 均退出 0；fmt（工作区、新迁移和 include 夹具）、`bash -n`、`diff --check`、tar 复核与独立退出证据见 `final-checks.log`，均退出 0。未用 LSP 无诊断代替构建证据。

`run1` 的 6 通过及 1 失败全部保留、不累计。失败是填旧夹具复用了已占的工作槽，提前由部分唯一索引拒绝；改为未占的旧槽才独立命中不可回填触发器。最终轮包含迁移正式候选实际编译、DDL 回滚新断言，并让未改邻接目标实际运行在新迁移上，而非盲重跑基线路径。早期生成器参数退出 2、普通环境回环默认连接 `PoolTimedOut`（退出 1，无数据库成功连接），随后仅用独享临时库生成且回收；早期编译错误及 macOS 链接警告未删；`*.exit` 保留实值。旧全量、P2 原并发失败、S1/R4/S2、Bruno 和生产均未运行。后续须另批真实来源、整体时序、合入/装配和停写证明；本件不签 4.2 整体。
