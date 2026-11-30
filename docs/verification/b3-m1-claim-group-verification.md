# M1 领取闭锁与全组存储机制候选

授权 `msg_62aa4f734b94`，派发 `task_b2ab09ce8172`。工位 HEAD、主树 HEAD、dev 开工和出件均为 `f024ee442cf089d88711bac5c6085c762e6838b8`。只读检查 `task_b36087feccdb` 指定归档，清单 7/7，报告 SHA-256 `185361cb0b9953b3098d615759278ed760914c9e5ea609e7393f7cba36b24cbb`；核主树 AGENTS、测试护栏、阶段收尾及现行活动 B3 4.2 派发、裁定。未应用任何其他候选。没有更改主树、前端、公开 HTTP、回调协议或注册、OpenSpec、S1 或共享配置。无提交、推送、真实微信/对象或启用。

## 机制与限制

- 在 `src/models/miniapp_media_reviews.rs` 的领取锁及 UPDATE 两处核持久 `Avatar/Profile` 与原完整 SCOPE，同步过滤 `pending`。Community 的合成 staged 具备可用证据也不会变成 `not_sent`，不会写 phase、意图、票据或期限；持久头像词义和旧时间窗不动。原单图标记写点同样限真正 `Avatar/Profile`，不会被用于逐图标记 Community。未改原 open_id、取图、回写或 R5 处理；不能推断旧副本或历史在途票据已失效。
- 成组入口及其借用原事务的 `LockedGroup` 都在模型的私有模块，生产构建能编译但无 caller、无新增公开类型或许可，只有测试能演练机制。它绑定 Community/Forum、app、作者、工作版、原会话 ID 及原序位置对应的精确 attempt/slot/generation/digest。检查空、超长、重复、输入范围，按 PostgreSQL UUID 字节序逐条按主键 `FOR UPDATE NOWAIT`，锁齐后按输入顺序分类并返回既有 M1 最早非空期限。`55P03` 区别于缺行、范围不符或存储异常；失败后必须结束原事务。可见的同 app/作者/版行数另作严格有界核对，不把不同会话或场景的同版多行吞掉。该范围行数不证明不存在尚未登记的成员或并发域写，未来调用方仍须用受信域栅栏证明抓到完整冻结组与当版。
- 标记消费同一借用对象、没有替换事务或成员的接口；同一 SQL 单采 PG 当前时刻、复验精确全组、范围和 `accepted/pass` 有效谓词，零或全组一次写。实际影响数意外不符时语句失败，原事务不能提交部分结果（用跳行触发器实证，错组、非 pass、等号则零写）。不是已提交或最终发布凭证。没有活会话栅栏、领域授权、持久业务绝对期限、F1 证据或字节交付；以后仍须先锁 attempt 再按 F1 顺序拿未绑定证据，绑定前保持 `UNBOUND_FULL`，不能用此处 M1 deadline 代替其他时限；本片不验 F1/B2 与域的组合锁序。

## 验证与清理

- 先离线锁定构建并枚举 `--lib` / `--test wechat_foundation_a2` 的精确测试名；日志、二进制 SHA-256 和退出码同目录。首次无效目标名 `miniapp_media_safety_m1`（该夹具实为 lib 内联）退出 101；原 `baseline-build.log` 保全，纠正目标名后构建成功。早期手动列举命令被 2 秒工具时限打断，后续验证清单为 `verified-*`、`final-*`。
- 首个 PG 实例未执行测试：本机 PG 因 macOS locale 自动探测导致 `postmaster` 多线程启动失败（原 `postgres.log`、`pg-run.log`，退出 1），实例退出及数据/socket 目录已清理。显式有效 `LC_ALL=C` 和 UTF8、全新独享实例，`run-fixed-locale.Jd1EEbgl/` 13 个精确目标各运行 1 个、全通过；真实 P2 上传/审核/公开投影/擦除并发未改断言/预算，未见 408，无重跑；真实 R5 并发重投/提交 ACK 与应用隔离邻接通过。
- 测试补强后仅复验实质改变的 4 个，`final-changed-only.clXmA8sU/` 全通过。1/2/9 项检查原序、锁内写、独立连接提交/回滚后可见性、已标记/非 pass/借用事务中再改会话、旧单图 Community 不写及触发器部分跳行导致事务中止；另测空/超长/漏一/重复/错范围/假摘要/错会话/错场景/存储异常。观测独立连接持有后序 owner 所致 NOWAIT 忙退，先序成员回滚后可重新锁；同 app 的实际 `accept` 已持发起 attempt 并在第二 owner 等待，`pg_blocking_pids` 边和另连 NOWAIT 双证，`receive` 复投仍符合持久首判。真实 A2 路由合成 Community 早到、新收件/同义重复/规范冲突 `200 success`，独立连接验收件/判定、帖子零；Community sending 状态仅由测试专库准备。等号使用单笔 schema 合成时钟，另有独立实际行等待跨最早的旧 M1 deadline（非 F1/B2 接线），此前读取不能用于标记。
- 新独享非 root PostgreSQL 17.12，测试进程独享 URI，TLS 合成网关子进程明确移除 URI。实录有管理员私有 socket、数据目录、HBA、PID、仅随机 IPv4 回环监听、非 owner 非特权 runner、每例完整基线迁移及最终 `remaining schemas: 0`、服务器停止、PID/socket/监听/目录不存在；两次成功实例均已清理。故障注入 SQL 原始错误保全，非测试失败。
- `cargo fmt --all -- --check`、独立 include 夹具 rustfmt 检查、`cargo clippy --offline --workspace --all-targets --locked -- -D warnings`、`cargo build --offline --workspace --locked`、`cargo check --offline --workspace --locked`、`git diff --check` 实际通过；后两项之后仅夹具更动。LSP 有沉默，不作为 Rust clean 的证据。未开全量矩阵，不跑 api-docs/Bruno（无 `/api` 合同改变）。未单独跑旧 M1 迁移往返、票据范围、迟到撤销、审后冲突、并发领取、发布冲突、过期扫描及纯传输库例；旧 M1 夹具只为维持真实原断言，由 Community/Forum 改为 Avatar/Profile，不变 P2 的独立夹具。基线其余树未找到直接调用 `claim_once` 的旧测试；外部使用旧 Community 单图公开确认或依赖泛用扫送不在候选兼容保证内。

## 回收与恢复

`candidate.patch` 含两个获准源文件与四个获准 M1 夹具路径，SHA-256 `15a3725649ebf6522ec9b2d8f661a6c3aeff746e41a7ffee8fe42d2aa5712b8f`；`candidate-files.sha256` 为逐文件散列，`candidate-files.tar` 是相同白名单文件，`evidence.sha256` 核原始日志等。当前工作树未提交。只在独立干净且相同完整 SHA 的新工作树，经授权用 `git apply --check <证据目录>/candidate.patch` 后恢复，当前树已核 `git apply --reverse --check`。不要为复验直接把候选接到现有实例。双仓对账限本切片静态影响，没有对外行为、前端改动或可启用能力；不签 B3 4.2。持久业务上界、九图预算、后台原会话、最终移交和取图、F1 未绑定协作、老副本隔离/停写与生产仍分别待批待验，S1 的现行时义不在本片。
