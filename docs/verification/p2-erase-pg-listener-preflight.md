# P2 擦除超时：PostgreSQL 监听归属预检

**本次监听归属已证实；原单 PID 文本断言在本机复现误拒。** 本次 `lsof` 返回一个正确的 PID 和一个正常的 `f` 文件描述符字段，未发现第二个监听进程或第二个监听 socket。旧证据没有保存这条命令的标准输出，不能据此断定旧窗口中的输出逐字相同。

## 范围与旧证据

复用 `ps-p2-erase-workspace`，HEAD `f024ee442cf089d88711bac5c6085c762e6838b8`。启动专库前，一次性筛查宿主进程，未见两线 Cargo、rustc 或已知测试矩阵进程；有后台 rust-analyzer，未因其运行编译或重开窗口。没有运行原启动器、Cargo、测试二进制、HTTP 或 P2 请求。

对旧私有归档 `~/.local/state/miniapp-hub/p2-erase-workspace.zQ5FHC2q/` 只读核验：`SHA256SUMS` 的 12 项全部通过；`observe.py` 第 91 行把 `-Fp` 的全部行与 `[f'p{pid}']` 直接比较。`observation.log` 记录该断言失败和回收成功，`natural-status.txt` 记录没有工作区尝试；候选报告 [p2-erase-workspace-observation.md](p2-erase-workspace-observation.md) 对旧归属保持未知，与原件一致。

## 本次证据

仅启动一次本机 Homebrew PostgreSQL 17.12（`server_version_num=170012`）。先由 AF_INET 在 `127.0.0.1` 绑定系统分配的高端口 `64589`，查无监听，启动前再次绑定核对。由监听专用取证程序直启并持有子进程句柄，校验 PID `89877` 是其直接子进程（父 PID `89863`、UID 一致），由 `postmaster.pid`、启动秒、`pg_ctl status`、私有目录及 socket/锁文件交叉核对。目录与 socket 权限 `0700`，配置、HBA 与 socket 锁文件 `0600`。监听快照之后才通过专属 Unix socket 登录，核对服务端版本、启动时间、目录、配置、HBA、端口、回环地址、socket 路径及管理身份。HBA 仅允许该私有 socket 上的管理员访问 `postgres`，无 TCP 放行；没有测试角色、密钥、`TEST_DATABASE_URL` 或业务数据，未连接其他服务。

| 观测 | 实测 |
| --- | --- |
| 原按 PID 的 `-Fn` | 退出 `0`，无诊断；`p89877`、`f5`、`n127.0.0.1:64589`。原地址过滤断言通过。 |
| 原按端口的 `lsof -nP -iTCP:64589 -sTCP:LISTEN -Fp` | 退出 `0`，无诊断；完整输出 `p89877\nf5\n`。原整行单 PID 断言失败。Darwin `lsof` 4.91 的字段帮助将 `f` 标为始终选中；`f5` 不表示另一 PID。 |
| 按端口查全部进程，及按自有 PID 查全部 TCP 监听 | 两条结构化查询均退出 `0`、无诊断；各只有相同的 `p89877` / `R89863`、`f5`、`IPv4`、`TCP`、`127.0.0.1:64589`、`LISTEN` 与相同的非零 `d` socket 标识。 |
| 自有进程关系 | 快照记录五个直系子进程，均未出现在按端口查询的监听记录中。因此本次未证实继承监听或重复记录，不为它们开放例外。 |

停止的仅是本次直接启动的 postmaster，等待退出码 `0`。另以 `ps` 核对该 PID 和五个已记录子 PID 全无，确认 PID 文件、socket 与锁消失，再删除本次实例目录并核对不存在。原端口 `lsof` 退出 `1`、无输出或诊断，AF_INET 对同一回环端口重新绑定成功。未探测、停止或清理既有实例。

## 建议的最小闭锁修订（未接入）

只替换 launcher 中的监听归属检查，不放宽其余护栏。保留既有 PID/启动归属、私有实例配置和 HBA、角色权限、运行范围、回收等检查；在任何试验负载前完成独立的实例身份核验。分别执行 `lsof -nP -a -iTCP:<端口> -sTCP:LISTEN -F0pRuftdnPT`（不得加 PID 过滤）和 `lsof -nP -a -p <自有PID> -iTCP -sTCP:LISTEN -F0pRuftdnPT`（不得加端口过滤）。要求二者成功且无诊断，均恰有一个完整进程记录及一个监听文件记录；必须匹配独立核定的进程、父进程、UID 和目标 IPv4 回环地址与端口；两路的 FD 和非零 socket 标识也须一致。父 PID 应来自实际 launcher 启动方式下独立取得的进程关系，不硬编码本轮直启或历史 `pg_ctl` 的父系；无法独立建立启动身份则不放行。不是简单过滤 `p` 字段或按 PID 去重。额外记录（包括重复、疑似继承）、不同 socket、错实例、通配或非回环、缺失信息和不支持该格式的系统均闭锁。

新私有归档：`~/.local/state/miniapp-hub/p2-erase-pg-listener-preflight.WfctUEKd/`（`0700`）。`observation.log` 保留实际命令返回码、同端口字段与本次 PID/PPID，不含其他进程 argv/env 或凭据；`listener_gate.py` 是独立判定函数，调用方必须先独立核验进程和实例，不能用 `instance_verified=True` 代替核验。`test_listener_gate.py` 重放实际单监听输出，并验证空结果、诊断、重复或未证实的继承、错 PID/父系/UID、错地址、不同 socket、截断及缺少实例证据等拒绝路径。可离线重放，不启动数据库或工作区：

```sh
cd ~/.local/state/miniapp-hub/p2-erase-pg-listener-preflight.WfctUEKd
shasum -a 256 -c SHA256SUMS
python3 -B -m unittest -v test_listener_gate
```

仅新增本报告与新私有归档。未修改冻结业务、六路探针、B3、旧证据或主树；未暂存、提交或推送。真实 P2 采样仍需另行批准；既有两次自然 `408 ≠ 204` 仍阻断合入。
