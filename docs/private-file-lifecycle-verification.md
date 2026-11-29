# F1 私有文件生命周期验收与交接

## R2 基线

以 `2c67ad811de95329a8444c4df9ede90704e01b41` 在独立回环 PostgreSQL 上运行：F1 持久层 10 通过、F1 HTTP 3 通过。原始证据分别为 `stage_claim_waits_for_session_without_locking_slot_and_rechecks_expiry`、`revoked_session_fences_outstanding_stage_and_seal`、`upload_waits_for_session_before_locking_slot`；前两者从模型入口验证，最后一个走真实上传路由。R2 的会话查询用 materialized `FOR SHARE` 在取会话锁后检查 PostgreSQL `clock_timestamp()`；F1 暂存/封存领取与提交均先锁会话、再锁槽位，槽位时钟已在槽位锁后采样。R2 原测试用注入时钟推进槽位到期等号，不证明应用与 PG 时钟一致；也不覆盖拿到会话锁后等待槽位或代次时会话过期、派生提交等代次锁以及回收确认等租约等号。原 R2 顺序/撤销测试保留。

R3 生产环境不采样应用时钟。签发先按现有会话规则取锁，再锁 FK 所需主体；暂存或封存提交先会话、再槽位、再精确代次（两行时按代次排序），锁后取 PG 时并重验会话有效期。回收不锁会话；候选跳过被锁代次，取得锁后重新取时，确认同样先锁再判租约。不存在跨存储、净化或网络 I/O 的数据库事务。M1/P2/B3 的业务写入仍须遵循 R2 的域锁序，不能先调用 F1 再取域锁。

## 验证及复现

在自建 PostgreSQL 17 回环专库通过 `cargo fmt --all -- --check`、工作区 Clippy（`-D warnings`）、OpenAPI 导出与一致性检查、OpenSpec strict、工作区 Rust（169 通过、2 项原有忽略）及 F1 Bruno（7 请求、20 断言全部通过）。使用 `tests/README.md` 的 R0 专库约定。`tests/fixtures/miniapp_private_files_f1/persistence/lifecycle.rs` 使用真正的 PostgreSQL、重新连接和独立临时根目录，以下原始 SQL 都只作用于该轮合成 schema：

1. `old_sealed_pair_is_quarantined_not_deleted` 停在上一个迁移，将真实净化派生字节按旧提交 SQL 填入代次，`reap_at=NULL`；升级后查询 `legacy_unknown AND reap_at IS NULL`，实际任务只能删除该槽位另一个到期暂存，封存实物保留、拒绝绑定。
2. `unbound_expiry_rollback_and_retry` 使用 SQL 建立合成业务表并写同一事务；绑定后回滚，`to_regclass` 与 `reference_state` 都返回空。随后用 `UPDATE ... SET unbound_until=$2,reap_at=$2 WHERE id=$1` 以数据库时刻模拟到期；拒绝读证据、拒绝绑定，回收真实文件和空代次目录。同内容暂存重试无 Time-of-check 修复写：重新校验已确认字节、不另分配代次；缺/坏字节失败关闭。
3. `postgres_clock_rechecks_session_after_slot_wait` 用 `SELECT ... FOR UPDATE` 持有槽位，用 PostgreSQL 阻塞探针确认写方已先拿会话锁，`pg_sleep` 等到 PG 会话期限后才释放；真实生产时钟拒绝写入且无代次。独立测试的等号时间推进不使用机器时间，也不模拟改变宿主时钟。
4. `binding_readback_and_release_survive_disconnect_and_ignore_wrong_scope` 在新连接读回绑定和释放，精确绑定保留、错应用/主体/用途/代次/引用拒绝，验证释放回滚、幂等、终态及回执清理。已有测试验代次竞争、丢回收 ACK 后同代次重领、晚到写和复查、坏字节和真实 CLI 隔离根/未知邻居；端到端验证证据截止时间和 Range 的授权顺序。断开重连用例丢弃提交结果句柄，不声称已注入真实网络丢包。
5. `bind_waiting_for_generation_loses_at_expiry_and_reap_claims_exact_pair` 用双连接实际锁等待，取得代次锁前恰好推进到未绑定截止等号，拒绝绑定并回收该代次的实物。

## 领域接口

| 领域 | 调用边界 |
| --- | --- |
| M1 | `complete` 返回净化代次，不是审核通过。短期票据、尝试、精确代次和用途由 M1 每次复验；用 `authorized_evidence`，取自身期限与 F1 60 分钟上限的较小者。审核结束、过期或失败均不能扩大证据授权；F1 的 60 分钟不延长 M1 自身的票据期限。 |
| P2 | 认证、同意和审核通过后，在资料替换事务用 `bind_in` 绑定新代次及 `release_in` 释放旧代次；普通读取仅从当前资料引用构造 `FileReference`，按当前访问者权限进入 `authorized_image`。 |
| B3 | 附件同反馈记录一并绑定，删除/撤销附件同事务释放。稳定 UUID 由域生成和保存，一个物理代次只能生效绑定一次；不要把上传 grant、槽位 UUID 或对象路径当作读取凭据。 |
| W2 | 只用 `storage::images::sanitize` 的输入上限及净化结果，不依赖 F1 的回收表、会话或磁盘。 |

业务事务提交不明时先用原业务键重查，再以原范围、精确代次及稳定引用 UUID 查 `reference_state`，不要新建附件或据错误响应删除对象。释放回执保留七天；到期之后只依赖域的持久结果对账。`complete` 仍须同一有效上传会话，重试在可用窗口返还现有胜者；已撤销时不得用新会话接管。读取的线性判断点是权限复验及精确元数据查询，不撤回已开始的下载。查询合格但物理文件不存在、长度或摘要不匹配返回 503，不用其它代次补救。读回的是数据库结果，不等于已验证跨系统落盘。

## 升级与签收

- 向前迁移 `m20261129_154444_private_file_references`。上线须停止旧服务和旧回收任务，再协调共享迁移注册窗口；不要让旧版本在新 schema 上读写或清理。未触及应用装配、共享配置、Cargo、部署或新 HTTP 路由。
- 对已在用但不能证明归属的数据，先在隔离恢复副本同时盘点旧数据库和私有卷。输出代次级别的脱敏分类计数：旧无期限封存、无 DB 意图的路径、已登记但缺文件、文件存在但摘要不符、以及可用的精确域引用；旧无期限记 `legacy_unknown`、拒绝读与绑定，不自动回收。不得从目录反向授予读权。由域负责人与存储运维双签精确版本、来源、业主和保留条件后，另立向前变更决定显式接管或清理。本次不迁真实对象。
- 已确定释放、到期未绑定和到期写意图才进入回收。授权摘要在到期后清除，确认删除的记录和空槽位有界清理。写未确认时保留精确台账每日复查；不能仅因一次未找到就宣告擦除，也不能按目录递归删除。遇持续未知对象增长，应监测容量和复查积压，待证明写方停止再另行签收台账清理。
- R8 仍需验证真实 Linux UID/GID、持久卷/权限、磁盘目录容量、备份恢复、断电和多进程运维边界；Loco Local 没有跨 PG/卷的事务或 fsync 承诺。没有真实微信拉图、生产网关、真实部署或实际用户盘验收。
