# B3 4.1：原子预留、原键查证与旧表单停写隔离验收

**结论：隔离域候选，未公开；4.1 不勾选。** 候选通过定向 PostgreSQL 验证；已知槽位的精确取消能阻断旧表单的新领取和权威追加，未证明跨旧实例的全局停写。未签收实际 HTTP API、双端 F5/F8、4.2/4.3、S1/M1 或生产启用。

## 固定输入与可逆装配

- Hub 工位及主树 `dev` 基线为 `f024ee442cf089d88711bac5c6085c762e6838b8`。前端参照主树 `6dd885543e36f97260f1fe4a9fab7a167dca6440` 及其现行 `adapt-community-to-miniapp-hub` 和 `add-community-post-images` 规划；对照 Hub `add-precision-speed-community` 的图片预留恢复和前端 `contract-fixtures.md` 的 F5/F8，不修改两仓规划、用例合同或启用状态。
- A 外层 `SHA256SUMS` 36/36，B 外层 9/9。A 的说明将新增路径归入基线，但 `baseline.patch` 本身只有 47 个修改路径；另有 41 个新增路径可由同一归档的 `baseline-tree` 对象与 `baseline-new.sha256` 恢复。工位未从活源取文件：从已校验树 `222e9bd8bd795266bccf27a2dcc16b40090b29d8` 导出仅新增路径的补丁，核对路径集合、逐文件 41/41 及写树相等，再顺序应用 `b3-code.patch` 和可逆 `b3-test-registration.patch`。未应用 `b3-standalone.patch`。
- 随后应用 B 的 `candidate.patch`，`base.txt` 与 HEAD 相同，逐文件校验 5/5；消费 `docs/verification/b3-f1-community-storage-verification.md`，不重跑其原有矩阵。每步先用隔离 Git index 执行 `git apply --check --index`；`fixed-per-path` 保存逐路径原 Git blob 和模式。组合固定树 `a920eb463c8e0dfbcf21084409bd4d71f1a08244`（含专测注册）。既有 `112725`、`115838`、`123806` 和并列 `120425` 没有修改或重编号；复用现有槽和社区回执表，无新迁移。
- 交付为相对上述固定树的 `candidate.patch`（7 个专属代码／夹具路径，SHA-256 `112234eb9b777d36f18ceb7565d70c2c76a29066ce6ca26d86c183beec90d309`）以及 `test-registration.patch`（原 B3 专测迁移注册，可独立反向卸载，SHA-256 `c0c3b7d131461d20102c86c825bbe6a1a46d5519a8e4088db9bf56b788ac44c3`）。候选不增加正式注册，不修改平台、R7 帖提交/待审约束、OpenAPI、Bruno 或 Wiki。`teardown.log` 包含全套逐步反向校验及 HEAD 树等值，随后仅在临时 index 正向复现候选树 `485d2e93e97b326a0248abb6e6d52236906a144a`；实际工位恢复初始 HEAD，除本报告外无工作树改动。

## 域合同与边界

- 以受信会话建立 F1 `community_in` 栅栏；先原动作键，再同稿、目标帖子／版、域槽，最后精确 F1 槽／代次。读取和关闭时按稳定顺序处理，原动作投影恢复请求顺序。新动作先核批次、唯一局部 ID、大小、格式、同版本归属和九槽额度；F1 新槽、域槽、原动作回执及必要的替换归因共用同一事务。确认提交才返回整批表单，不把失败或结果未知转成授权。回执含原负载摘要和精确域槽归因，不含明文授权、可重放表单、对象位置、bearer。
- `Verify` 不签发、不取消；无原回执时只返回当前权威范围下的 `Absent`，不在本次请求里补做；`Confirm` 是隔离调用方显式再次确认或首次确认的入口，不是生产 HTTP 权限判定。已提交原键只能查。原 app/主体/会话、动作开始时间、同稿同版、有序负载均参加关联；错域、错摘要、过版或不可判定不返回槽状态。全就绪只返回原槽 `uploaded:true` 与有效截止，无表单；混合使用受控 `NotReplayable`（拟映射 `409 conflict`），仅 `kind:image_reservation_not_replayable` 与原序 `slots`，只有 `ready` 带截止。尚未在域确认精确代次时是 `unsealed`（不解释为未上传）；缺行或精确 F1 复验失败时保持待查，不用缺失判关闭。
- `closed` 依据精确域关闭或服务器域截止，不依据客户端时钟。完成／重入以 F1 实际 `unbound_until` 与原批准域截止取较早值，不续上传窗；动作和会话在最后等待之后再验。确知关闭后，用新确认只补原关闭项，须提供精确前槽；同一前槽只能产生一个后继，不挪动其他仍有效项。前槽归因靠现有社区回执表的专用操作名，不加列；媒体操作键和替换标记的保留不等同 R7 普通回执清扫，后续若落实保留治理，须保留已用键不可首次执行的不变量，不可直接删除后允许重开。正式 API／持久清扫策略仍待组合审查。

## 本轮独享验证

本机 PostgreSQL 17.12，专属新实例，IPv4 回环，可验证 PID、监听地址、私有 socket、HBA 与数据目录；仅独享库受限合成角色。每例用真实迁移表、需要时用独立连接核权威状态；对象使用私有 Local 根或注入受控存储。真实通用 F1 控制器以原路由挂在进程内 Axum，既无新社区路由也无监听 HTTP 端口。微信兑换为禁止调用的哨兵；无 Redis、外网、DevTools 或真机。

```sh
cargo fmt --all -- --check
cargo clippy --locked --offline --lib --tests -- -D warnings
cargo test --locked --offline --lib --no-run --message-format=json
```

上述均通过。用构建 JSON 的 `compiler-artifact` 取 `target.name == "miniapp_hub"` 且 `profile.test == true` 的可执行文件；隔离证据目录的 `verify-isolated.sh` 枚举单个精确目标后才运行，每个恰好一例。最终 `run3`：**8 通过、0 失败、0 ignored**。其中 5 个是本轮新增目标；另 3 个是因预留／封存入口变化而受影响的回归，不将其旧验证矩阵计入覆盖。

| 用例（`miniapps::precision_speed::community::media::tests::` 下） | 本轮证据 |
| --- | --- |
| `atomic::original_action_order_and_authoritative_replacement` | 原序混合 `ready/unsealed/closed`、全 ready 只有非秘密投影、错 app／会话／版／有序摘要、不串同稿其他槽；封存重入用实际 F1 截止与域上限取较早值；取消用原取消键查证，旧预留键不换槽，受影响项另行确认，消费过的前槽不能再次当替换凭据。 |
| `atomic::rollback_commit_failure_and_lost_ack_readback` | 第二槽约束拒绝，独立连接核 F1／域／回执均零；延迟约束在真实 `COMMIT` 等行锁，`pg_blocking_pids` 可见且独立读仍为零，释放后由 PostgreSQL 拒绝提交并原键查得 `Absent`。再次确认同键并发只签出一批；舍弃获胜回包模拟已提交丢确认，独立库和原键读回精确两槽、无第二笔签发。不是 DB 驱动提交 ACK 断链注入。 |
| `atomic::original_absence_and_deadlines_remain_distinct` | 持久域截止的 `until−1` 和 `until` 严格比较，数据库时钟到期后原键报告关闭、另行确认才释放旧槽并补发；删除原域行的故障夹具保持 `Unavailable`，过原动作窗拒绝后补。等号单独验证比较谓词，不称 F1 等号实测重跑。 |
| `atomic::session_expires_behind_draft_lock_without_issuing` | 独立连接持同稿锁，真实 PG 观察阻塞和会话先有效后到期；放锁后不交付表单，独立读 F1／域／回执仍零。不靠 sleep 猜锁持有。 |
| `atomic::exact_cancellation_fences_old_generic_http_and_inflight_write` | 初验已通过但尚未领取的旧表单，精确取消提交后 `stage_form` 拒绝且独立库无代次；同一旧表单经真实通用路由重新初验也拒绝。已领取处暂停对象 `upload`，独立库看到持久意图，取消后恢复并确认物理写调用已完成，最终权威 `staged/sealed` 均未追加，只留不可见待回收意图；推进受控回收点后真实 `reap` 删除并保留不确定写复查，不将首次删除当永久终结。 |
| `concurrent_capacity_and_revoked_actor` / `race::final_fence_rechecks_revision_and_revocation_after_object_io` / `exact_generation_scope_binding_release_and_expiry` | 第九槽竞争仅一个成功，独立读 F1／域／回执各 9；已撤销会话拒绝后续入口；对象 I/O 跨版或撤销后不落域代次；封存、绑定与释放路径回归。 |

原始构建与枚举日志、退出码和 PG 日志保全于私有交付证据目录。初编译失败是临时切片生命周期错误，已修；`run2` 的 1 个回归失败是新增首段 F1 栅栏令错应用提前返回平台 `Missing`，修正断言后新实例的 `run3` 全过。最后核对三轮独享实例均无 PID、监听、socket、数据目录；各轮剩余测试 schema 和对象目录条目均为 0。未运行全量工作区测试和真实 API 文档生成。

## 停用硬门与恢复条件

只撤社区路由无效：`src/app.rs` 单独装配通用私有文件上传；`private_files` 按启用应用及表单签发匹配，不查询社区路由开关。`authorize_form` 仅是初验；已初验请求保留 F1 `Upload`，不带可供后步比较的原摘要。单独清摘要只能挡后续初验；已获准请求仍可能在 `claim_stage` 领取。`finish_stage` 在对象 I/O 后才复验会话、槽、代次和 `pending`。本轮证明的是 **已知精确未绑定槽** 由社区取消事务把平台槽标 `released` 并清指针后，能挡后续领取、最终权威追加；不证明所有实例已经停发、历史槽完整盘点、旧部署会读取同一栅栏，也不承诺追回物理 I/O。

保持候选不可达。若需要跨实例停写，由平台与运维另行批准：先冻结所有实例的社区签发／完成路径（网关与旧实例退场须能举证），保持其他 F1 用途隔离；在同权威库对受影响的精确槽做可审计释放，并证明盘点与停发之间没有新增。不能完整确认盘点、或必须在任一旧实例上即时挡住漏项时，需要平台持久用途栅栏覆盖签发、初验／领取和最终写，结合旧版本退场或网关策略，不能仅依赖新版进程配置或网关拒绝新 HTTP。恢复前对真实部署组合验证独立权威读回、受控在途 I/O、回收和无旧凭据重开；停用期间只走批准的同源查证或保持待查。全局硬门、生产和双端工作未办理。
