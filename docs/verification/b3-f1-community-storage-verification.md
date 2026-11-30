# 社区 F1 事务端口：Hub 内部候选验收

## 基线与交付边界

- 授权 `msg_a3aef7755d87`，上游 `task_40a341c76bb5`。启动和收尾核对独立工位 HEAD、主树 HEAD、`dev` 均为 `f024ee442cf089d88711bac5c6085c762e6838b8`；工位开跑前无改动。上游私有归档 `SHA256SUMS` 8/8，`report.md` SHA-256 `956934efb65e4b032dede74062ffe19c99f026e7a6627e705fd59e8d9f91a099`。未应用任何补丁。对主树仅核基线并按任务读取指定文档及 `openspec instructions apply --change add-precision-speed-community` 给出的四种产物；没有修改规划状态。
- 白名单内改动 5 文件：`src/platform/storage/mod.rs`、`src/platform/storage/sealing/references.rs`、`tests/fixtures/miniapp_private_files_f1/persistence/{tests.rs,community.rs}`、`tests/fixtures/miniapp_private_files_f1/verify-community.sh`；不需要修改 `sealing.rs`。`candidate.sha256` 和 `candidate.line-counts` 按文件记录 SHA-256 与行数，`candidate.patch` 包含新文件并通过 `git apply --reverse --check`，SHA-256 `417708f39f3ac32ffd9f7675fcc667d549fc3e15312a836ea585fa7885c626b8`。未提交、推送、部署、启用或访问外部服务。
- 前端无直接影响：生产端口为 crate 内，未注册入口、未接线；原通用签发、P2、认证、对象链、`full_evidence_in` 与 M1 行为未改，未改任何 HTTP 请求、响应、路由、配置、OpenAPI 或 Bruno。没有签收 B3 4.1、S1、客户端回执、旧表单停写、M1 未绑定顺序、R4、生产/真机或正式共享接线。

## 接线者须遵守的约束

1. 用启用应用的 `Sessions`、受信的 `Authenticated` 和调用者短事务执行 `PrivateFiles::community_in`，前置仍是调用域所需应用/主体锁。内部派生 app、主体和原会话，从同一事务按现有 `FOR SHARE` 路径建立并复验会话写栅栏。`CommunityFiles` 私有字段借用该事务，不另接收事务或裸会话行 ID。之后接线方才能取动作键、草稿、目标版及业务行，再按稳定次序处理 F1 槽/代次；不得从 F1 反取域锁，不新增更强身份锁。若最后一次 F1 判断后还可能等待业务锁，调用方仍须在提交前复验会话。
2. 新动作在域锁内确认首次预留后才调用 `CommunityFiles::issue`；用途固定 Community，复用 `reserve_in` 既有身份 `FOR KEY SHARE`、字节限制、锁后数据库时钟与五分钟上传窗口。新槽/秘密随机，只插 F1 槽，凭据只存 SHA-256 摘要，不写头像托管标记或域记录，无对象/网络 I/O，不另开或提交事务。表单仅在调用者内存，确认整笔提交后才交付；失败、回滚或提交未知不交付。对已提交原键，域不得再调用签发；本口没有旧槽输入，也没有续期或换发操作。
3. `CommunityFiles::unbound_until_ms` 只接域已归因的槽 UUID 和指定代次 UUID；作用域由栅栏固定在 app/主体/原会话/Community。锁槽，再按既有次序锁精确代次，随后使用 PostgreSQL 时钟重新验活会话并执行严格 `g.unbound_until > now_ms`。仅返回实际存储的 UTC 整毫秒，拒绝错误作用域、未封存、错代、已绑定（无同引用特例）、释放、回收中和删除；不返回对象、代次投影或访问权限，并不使用上传截止替代未绑定截止。域仍负责自己的较短期限和最终授权。候选未有生产消费者，`dead_code` 只标在该借用类型及三个 crate 内候选方法，没有模块级放宽。

## 复验条件与结果

本机非 root（UID 501），Homebrew PostgreSQL 17.12，Cargo/rustc 1.100.0，工作树独立 `target/`，离线无外部依赖调用。`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked --offline -- -D warnings`、普通非测试 `cargo check --workspace --locked --offline`、`git diff --check`、脚本 `bash -n` 均通过。未执行全量测试或 `cargo api-docs`。精确编译命令：

```sh
cargo test --offline --locked --lib --test miniapp_private_files_f1 --no-run --message-format=json
```

从 `compiler-artifact` 中用 `profile.test == true` 取 `miniapp_hub`、`miniapp_private_files_f1` 的 `executable`，依次作为 `$lib`、`$wire`。新建权限 0700 的日志目录 `$logs`，执行：

```sh
bash tests/fixtures/miniapp_private_files_f1/verify-community.sh \
  /opt/homebrew/opt/postgresql@17/bin "$lib" "$wire" "$logs"
```

脚本剥离继承 PG* 与库 URI 变量，禁用代理，独享新实例，仅 IPv4 回环随机端口；私有管理 socket/data，核实 PID、监听、目录、PG 版本和 HBA 后才创建最小合成登录（非 owner、无高权限、仅 `CONNECT/CREATE` 供每个用例建 schema、无 public schema 创建权限）。URI 只进入测试子进程。对象使用同一轮私有临时目录；微信端用合成失败哨兵或原夹具的回环替身，无真实密钥、账号或对象。

正式实跑 `run2/`：每目标先枚举 **1**，再用 `--exact` 执行 **1**；共 **6 通过、0 失败、0 ignored**，未枚举的全量用例不在此片验收范围。新夹具 45 处静态断言点（含参数化分支，非运行次数）。

| 精确目标（社区目标统一前缀 `platform::storage::sealing::tests::community::`） | 实跑 | 证据 |
|---|---:|---|
| `reservation_commits_only_with_caller_transaction` | 1 | 独立主库读提交前 0、确认提交后 1；绑定原 app/主体/会话、固定用途、字节限制、PG 五分钟原截止及摘要，非托管且头像表无记录。两新槽明确回滚及两新槽延迟约束提交失败均不增加主库计数。 |
| `exact_deadline_and_scope_and_lifecycle` | 1 | 真实暂存/净化封存后，独立连接读持久截止并精确对等；另将上传截止设过期，仍返回未绑定截止。同一真实端口与 PG 谓词用既有测试时钟 seam 确定性输入 `存储值−1`、`存储值`、`存储值+1` 毫秒；等号值直接来自库所存值，不靠碰运气取同一毫秒，也不是泛过期替代。仅该三点选择比较时钟；PG 真实的会话校验、锁与取数始终执行。验证同主体另会话、不同主体、应用及应用键、错槽/用途/代次、已绑定、引用释放、槽释放、回收中、已删除。回收与删除状态由合成持久夹具建立，不替代既有真实回收回归。 |
| `revocation_wins_before_the_community_fence` | 1 | PostgreSQL `pg_blocking_pids` 观测写栅栏确实等撤销行；`NOWAIT` 确认尚未锁 F1 槽；撤销先提交后拒绝，独立读无新增。 |
| `real_lock_wait_crosses_session_and_generation_deadlines` | 1 | 两个分支均关闭测试时钟：会话有效时实际等待槽锁并跨会话截止；代次有效时实际等待代次锁并跨未绑定截止。独立 PG 连接观察 `pg_blocking_pids` 及仍有效/已到期的真实时间状态；解除等待后均拒绝。 |
| `authorized_upload_seal_private_reads_and_revoke`（`miniapp_private_files_f1`） | 1 | 未修改的真实 HTTP F1 上传、封存、私读、撤销回归。 |
| `platform::content_safety::media::wire::avatar_cases::p2_real_upload_review_projection_and_release` | 1 | 未修改的真实 P2 HTTP/持久审核/头像托管保护；覆盖旧同意版本表单上传拒绝等。预算未改、未重跑 P2、无 408。 |

## 失败保全与清理

- `compile-initial.*` 保留最初夹具类型名误用的编译失败（未启动数据库）；修正后锁定编译与质量门通过。`compile.stderr` 有本机工具链重复 debug-map 对象警告，非 Clippy 诊断，编译退出 0。
- 第一个专库只做 preflight：`db.log` 保留 `pg_hba_file` 参数名错误，在创建合成角色和运行任何测试之前停止；PID、监听、socket、实例目录均清理。修正为 `hba_file`，使用全新专库，未覆盖原日志或重跑任何已执行断言。正式实跑 `run2/db.log`：PID 87587、127.0.0.1:64017，核验两条 HBA 后才授予登录；`remaining_verify_schemas=0`、`remaining_object_entries=0`、PID/socket/监听/目录 absent；`recheck-cleanup.log` 独立复核。原 PostgreSQL 日志里的两次 COMMIT 异常分别是新增失败注入与原 P2 失败注入，均为断言预期。
- 原始精确枚举 `.list`、实际执行 `.log`、PostgreSQL 原始日志、构建诊断、脚本退出码、基线/差异及候选摘要都保存在本报告所在的私有目录。没有触碰现有开发、共享或生产库。
