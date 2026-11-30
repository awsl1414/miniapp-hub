# B3：后台原会话与精确 F1 未绑定截止的内部复用

**结论：独立 Hub 切片通过；生产不可达。** 本轮只证明合成同权威原会话与精确 F1 未绑定代次的复验。没有读取或写入真实社区候选、没有新业务权限、没有环境启用或客户端行为变化。主线继续持有 B3 真实首次受理及出处、工作版与完整组、冻结候选及收敛组合。4.1、4.2 整体及持久迁移、真实 stage/claim、传输、取图、全局停写和生产均未签；不据此改期限或独立持久 M1 上界。Hub OpenSpec、OpenAPI、Bruno、Wiki 与前端无观察面变化，不改、不勾选、不归档。

## 固定输入与交付

- 工位 HEAD、主树 HEAD、`dev` 开工及导出时均为 `f024ee442cf089d88711bac5c6085c762e6838b8`。先核本 Run F1 归档外层 9/9，补丁 `417708f39f3ac32ffd9f7675fcc667d549fc3e15312a836ea585fa7885c626b8`、报告 `9898d6fc01928e732dd8001d14858514d4e8ca1e126c8cd0b0c3474477b82f06`；正向检查后只应用该件，路径散列和归档逐字比较各 5/5。固定组合树 `4a2aa5d22c57a903989c567e0823a9dd3654ccc0`。
- M1 时间窗报告 `e714a2d728444ffd39f8c68ebc812f47e100c565058841639786a181a1a2884a`；只读预留原子验收、B3 4.1 生命周期验收、4.2 裁定、M1 时间窗及其相关静态引用、活动 Hub 规格和阶段收尾。未叠加 M1/B3 候选，未访问主线活工位。按主线现窗尽力、取最早绝对期限、未知待查保留边界。
- `candidate.patch` **只相对组合树**，SHA-256 `62d8b1af836143ff67e124668c851b07f32311241acd80d35a3c5d565eb58415`，目标树 `f3505ae3837f573e1b1e2b15d51c08ac7b0cbe93`。实际路径见 `paths.txt`，仅 auth、storage、sealing 的测试时钟入口、专属夹具及脚本。旧 F1 补丁不夹带，`references.rs` 和 `UNBOUND_FULL` 相对组合不变。独立索引正向应用写树一致，逐字恢复 5/5，tar 再比 5/5，反向回组合树，工位候选反向预检通过，原索引未暂存。无提交、推送或部署。

## 出处、栅栏及严格时钟

1. `auth/mod.rs` 的私有模块区分三个概念：`OriginalSession` 是定位键；`OriginalSessionFence` 借用取得行锁的事务，不是出处；`FrozenCommunityBirth` 私有且借用经锁后核归因的同一事务。三元组、事务引用、固定 `Community`、槽与代次全部相等才在私有模块构造 `AttributedGeneration`。平台兄弟模块只能消费该类型来取截止，没有构造器；私有出生类型没有非测试构造器，普通 build/check 不包含夹具。没有 `Authenticated` 伪造、无 `from_file_binding` 作为后台授权、不导出行号权威构造或直接开放给 B3。
2. 合成测试从正常 `Session::issue`、`EnabledApp::authenticate` 和 `Authenticated::session_reference` 派生原会话，用真实前台 F1 签发、暂存、封存准备已存在的代次。专属出生表只在测试 schema 创建，认证派生、原会话栅栏、真实 F1 精确复验、按原 app/主体/会话/用途/槽/代次 `INSERT … SELECT` 和外键校验在同一短事务中提交。后台夹具先读定位字段，只用于锁键，随后在相同事务重读并以 `FOR SHARE` 锁合成出处行，才构造测试出生值。它没有业务工作版或 M1，不是假扮 B3；外键和 F1 状态也不单独证明首次真实受理。
3. 后台取锁：已启用应用的数据库行 `FOR SHARE` → 应用内身份行 `FOR NO KEY UPDATE`（复用既有主体写入顺序和级别）→ `SessionReference::lock_for_write` 的精确原会话 `FOR SHARE` → 测试同源出处锁（无生产域或 M1 锁）→ 既有 F1 槽锁 → 精确代次锁；没有从 F1 以后取域/M1。会话锁后初验并不挡自然过期。F1 在后序锁后走原 `time` / `clock`，物化一次 `clock_timestamp()`，用原精度验证原会话未撤销且严格大于该时点，并从同一时点向下取整毫秒与库中的 `unbound_until` 严格比较。只得实际存储 `i64` 毫秒、`Missing` 或依赖不可判定 `Unavailable`；不签发/续期、不绑定、不读对象字节、不出站。这个期限是该门时点观察值，不是跨事务许可或更晚提交时钟。五分钟表单、普通 F1、头像保护、M1 及现有 `UNBOUND_FULL` 均未改。

## 只运行获准定向目标

离线且锁定构建后，从 Cargo JSON 精确解析本工作树三个可执行文件；每目标 `--exact --list` 恰好 1 个才连接。PG 17.12 Homebrew 非 root，新建两轮专库，只监听随机 IPv4 `127.0.0.1`，私有管理 socket/data，连接测试前校验 PID、监听、目录、HBA、版本及非 owner 角色权限；测试使用原 `Scope`、完整迁移和各自新 schema，不接收环境 `PG*`/库 URI。一次性 URI 仅赋给精确测试进程，脚本在写日志前过滤合成密码；日志复查 URI/密码语句/脱敏替换均无匹配，SQL 失败日志保留位置但不打印参数。没有 HTTP 服务监听、共享数据库、真实微信、外网或远端对象。

| `verified-run` 精确目标 | 结果与证据 |
| --- | --- |
| `only_original_and_exact_attribution_yield_the_stored_deadline` | 独立连接读取实际截止并逐毫秒等值；错 app、主体、用途、槽、代次、跨事务出处、错原行和同用户真实第二活会话均拒绝。故意改 F1 槽会话为替换行后，可信出生仍不能通过，也不修写。沿用 F1 测试时钟，以库中值 −1 / 等号 / +1 验同一 SQL 比较，锁和 PG 原会话检查始终真实；不是用注入钟做竞争证据。独立读回会话、F1 槽/代次、合成出处逐值不变，头像、M1 尝试/收件及社区帖子/回执仍为零。 |
| `withdrawal_wins_before_slot_lock` | 独立 PG 连接分别挡应用及主体锁，观测 `pg_blocking_pids`，原会话仍可 `NOWAIT` 独占；真实撤销更新先持原行锁又观测等待者，F1 槽仍可 `NOWAIT` 独占；撤销提交后拒绝，重新给同用户签另一活会话仍拒绝，F1 实际截止未变。 |
| `waits_cross_original_session_and_generation_deadlines` | 两个分支均用真实 PG 当前钟。会话先活、在 F1 槽锁前等过会话截止；代次先活、在精确代次锁前等过代次截止。观察连接确认 `pg_blocking_pids`、会话原行已持锁、目标先活后到期且还是同一等待者，之后放锁，两条都拒绝。休眠只作观测轮询节流；不是用睡眠推断截止或锁。逐值独立读回权威状态不变。 |
| `unavailable_lifecycle_and_avatar_guard` | 真绑定、引用释放、槽取消，以及合成回收中/已删除状态均拒绝；未声称运行回收器。头像邻接仅用合成托管槽真实 `issue_in`、表单装入和暂存，随后撤应用能力、推 epoch，真实表单入场和完成均拒绝，读回未封存。未触 P2 原用例。 |
| `authorized_upload_seal_private_reads_and_revoke` | 唯一未修改既有普通 F1 邻接回归，1 通过；未运行其他旧 F1 矩阵。 |
| `parallel_scopes_isolate_writes_and_every_exit_keeps_protected_rows` | 原 Scope 定向回归 1 通过；预期合成 panic 保留 `tests/verification_isolation.rs:115:21`，被测试捕获；同时验证迁移故障和普通错误清理。 |

最终 **6 通过 / 0 失败 / 0 ignored**。前一独享 `run1` 为开发中的同一切片，5 通过 / 0 失败 / 0 ignored；最终只计最终轮，不累计。`final-run/driver.log` 为空，仅为脚本参数切换期间未完成的发起记录，无枚举或 PG 实例日志，计 0 执行，不作为证据。未调用冻结旧脚本，未运行全量矩阵、P2 原失败、HTTP 文档生成、真实 B3 或 M1 用例。编译各次退出 0；macOS 链接器中 turbojpeg 重复 debug map 对象警告保留，未影响退出。

`fmt`（另验 include 夹具）、全工作区全目标 `clippy --offline --locked -- -D warnings`、普通 `check` 和 `build`、最终离线锁定编译、LSP 四文件错误检查、补丁 `diff --check`、脚本 `bash -n` 与正反恢复均通过。两轮服务停止前独立管理连接核 `verify_` schema 数为 0；测试对象条目为 0；停止后脚本和 `independent-cleanup.log` 交叉确认 PID、监听、socket 与实例目录皆不存在。命令、退出码、原始脱敏日志、冻结输入回执及散列保留在本 0700 目录。没有生产时钟承诺，未来 B3 必须另证真实出生、工作版/组完整、域/M1/F1 锁组合、各临用与最终收敛及跨事务不传许可。
