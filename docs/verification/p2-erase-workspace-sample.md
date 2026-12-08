# P2 擦除超时：原工作区单次自然样本

**验收分类：实际执行但未复现。** 自建专库通过监听归属和权限预检，随后在同一实例上实际执行一次 `cargo test --offline --workspace --locked --no-fail-fast`。原 P2 并发用例中，DELETE 返回 **204**，同跑的头像协调作业成功；本轮没有同请求的 408 证据。原 D5＋成绩的 `408 ≠ 204` 仍阻断合流；单次 204 不证明缺陷消失，也不解释历史失败。

## 输入、监听预检与实际执行

- 复用 `ps-p2-erase-workspace`，HEAD `f024ee442cf089d88711bac5c6085c762e6838b8`。按原清单排除两份历次取证报告后，入场和撤回均核对 **49 跟踪／120 未跟踪**；跟踪补丁 SHA-256 `558961f0a6c3ca591e0318c0dbbe796893e4745092a0653441f2e33481a4508a`，组合 SHA-256 `1fe32a7ea4b8a1a5ad857ae8099d239f4eab56844e6c262955a07e1a6d26d6a3`。没有未撤的探针增量，也没有暂存差异。原工作区日志 SHA-256 `79670acfac53e13fb20f3439e4a92fcc1f471c9eec06bfea38d6633b7f370561`，记录原用例实得 408；[第一次取证](p2-erase-workspace-observation.md) 未运行工作区命令。
- 旧启动归档 12/12、[监听预检归档](p2-erase-pg-listener-preflight.md) 6/6 校验通过，未修改原件。离线重放四项判定测试通过（含正例与多项拒绝子例）。已观察到真实 Darwin `lsof -Fp` 返回一个 PID 和正常 `f` 字段，复现旧整段文本误拒；历史启动的实际 `lsof` 输出缺失，不能断言逐字相同。
- 新私有 launcher 从逐字核对的 `observe.py` 派生。用直接子进程句柄替代 `pg_ctl start` 的脱离进程方式，以证明启动权威；仍使用原 PostgreSQL 17.12、选项、环境、HBA、角色、库及 25 秒启停预算。对照子进程 PID、实际父 PID、UID、启动记录、`pg_ctl status`、私有数据／配置／socket 与锁文件；通过私有 Unix socket 核对服务端版本、配置路径和启动时间，并复核原 HBA 规则。两个 `lsof` 视图分别覆盖所选端口的全部监听者、该 PID 的全部 TCP 监听，均无诊断并仅有一条完整、相同 PID／PPID／UID、FD、非零 socket 标识的 IPv4 `127.0.0.1` 监听记录。通过独立实例核验才向原判定函数传入结果，未在此之前建立测试角色。另两个既存 PostgreSQL 实例未单独探测、连接、停止或清理。
- 受限合成角色的 SCRAM 专库核验通过：非库所有者、无其他角色成员关系或提权、专库仅授 `CONNECT, CREATE`、不得建立临时对象、无其他库连接和 schema 创建权限。首次启动前无本轮其他构建或矩阵进程；一次资源快照为 Darwin 27.3.0 arm64、10 核、负载 `2.84 / 3.16 / 3.79`、CPU 空闲 80.77%、swap 已用 23647.88 MiB。原失败日志没有同口径快照。使用本工位 `target/`，两份 Cargo 配置与原工位逐字相等；清空继承的数据库、Redis 和真实凭据环境，只给这次命令注入合成专库 URI。未改变默认测试并行、连接池或 100 ms 预算。
- 仅挂载原补丁六路 `cfg(test)` 取证，白名单与 SHA-256 `4366a8ce8e2f41798ec30c937b19acf514435f455b9fb00bad436dc4f772c608` 相符。保留原 `tokio::join!`、`settled.unwrap()` 及 204 断言。沿用旧无服务自检证据，未单独预热、点测、重跑、制造故障或跑其他组合。
- Cargo 退出 **0**，耗时 **86.850 秒**。与原日志相比，单元、集成、文档测试的 **23 组顺序相同**；本轮 **386 通过、0 失败、8 忽略、0 过滤**，含原 P2 用例及两项探针自检。原日志为 383 通过、1 失败、8 忽略。

## 同样本观测及其边界

同一次 DELETE 的请求 ID 匹配，探针无溢出、无未发布记录。越过鉴权及确认后，DELETE 的 `AcquireOrBegin` 从 5.746 ms 到 89.824 ms（间隔 **84.078 ms**）；作业同名区间为 **83.783 ms**，与之重叠。DELETE `IdentityLock` 接口调用至返回约 **7.645 ms**。两侧 `CommitApi` 都返回 `Ok`；DELETE 超时中间件从入口到返回约 **99.043 ms**，未记录 `Deadline408` 或 `Inner408`。这些是相对于同一单调起点的客户端或应用观测边界；`AcquireOrBegin` 包含池获取、BEGIN 和事务配置，不能分解为池排队或服务器等待。锁 API 的起止不证明实际阻塞，本轮未取服务端等待链；同样不能从最后一条标记或 future 析构判断 COMMIT 是否已发出、事务是否回滚，或解释历史 408。

在 JOIN 前和两臂返回后，独立连接读到了同一合成主体。资料 `0→0`、同意 `2→0`、手机号 `1→0`、有效栅栏 `0→1`（代次变化）、有效会话 `1→1`、候选及活动头像各 `1→0`、绑定引用 `1→0`、释放引用 `2→4`、待回收记录 `7→8`。这是两个读取点之间、两臂共同执行后的可见持久差异；不能据此把每个变化单独归给 DELETE，待回收也不等于物理删除。

## 回收与证据

专库末态 `verify_` schema／测试角色连接为 `0|0`；删本轮合成专库及角色后，管理员独立查询目录确认两者均不存在。仅停止本次自建实例，postmaster 退出 **0**；`pg_ctl status=3`，独立 `ps` 复核启动器、Cargo、自建 postmaster 与已记录子进程均已退出。PID 文件、socket、锁和临时实例／夹具目录均已消失；原选端口 `lsof` 返回 1、无输出或诊断，并可重新绑定到同一 IPv4 回环端口。实际反向撤回六路探针，再核冻结合成指纹、正向可应用性、真实索引无差异及 `git diff --check HEAD`，均通过。除本报告外未改变工位交付内容，未提交、暂存、推送或修改主树。

私有证据：`~/.local/state/miniapp-hub/p2-erase-workspace-sample.H3yMoTjv/`（0700）。`launcher.diff` 保存与冻结启动器的差异；`attempt.lock`、`workspace.redacted.log` 与 `workspace.exit` 保存唯一自然命令、输出和退出码；`observation.log`、`freeze-*.log` 与 `independent-exit.log` 保存预检和回收。`SHA256SUMS` 包含各件散列：

| 文件 | SHA-256 |
| --- | --- |
| `observe.py` | `cb4551f525be10fc5b44c5e83856f19b10dff404cdc321d3f8ef1345dc0ad300` |
| `listener_gate.py` | `50fa733a3cd700d979600b84e2b738aea9e9ea731df2188ca1e14533c1cc890b` |
| `launcher.diff` | `b7e5e4b91f4ea1849830290145c77fdca5f5783dec1551326e4d65cc29fc9e17` |
| `observation.log` | `1f42c74a09f6b71b3223841720c6870565d598df425202daa2b407ff2c049729` |
| `workspace.redacted.log` | `6965865e88ebfb5d34abbcd5397ca0c340b985c0e93d9001cb31aa7a6ec01946` |

本轮单次许可已用完，不追加试验。
