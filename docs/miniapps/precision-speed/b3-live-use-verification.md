# B3：原事务确认后的送审临用与私有取图终检

**结论：联调模式下，真实受理的 1 图及 9 图候选各选择一个原尝试，确认提交后各交一次受控媒体 POST，并从既有 M1 票据路径取到精确净化图。** 未证明九图整批送审吞吐、生产所需最小余量或可部署的停写栅栏。社区仍默认关闭，没有正式运行态调用者，不开放社区 `202`、图片、回调、调度、生产出站或公开收敛。不勾 4.2。

## 固定输入和复原

开工工作树干净，HEAD 为 Hub `dev` 的 `f024ee442cf089d88711bac5c6085c762e6838b8`。只读活动社区设计、任务与规格，及 B3 领取、受理、公开边界和 M1 平台接缝、时窗、绝对上界报告；绝对上界报告以原私有归档 `b3-m1-absolute-bound.KKlEQgFY/report.md` 为准。先在 `b3-admission-composition.ItK9CdE6` 核 `admission-delivery.sha256`（11/11），再在 `b3-background-claim.zDIIv5Wb` 核 `delivery.sha256`（20/20）。所有目录均相对于 `~/.local/state/miniapp-hub/`。

| 顺序 | 补丁 | SHA-256 | 应用后 Git 树 |
| --- | --- | --- | --- |
| 1 | `frozen-combination.patch` | `905f91809e8c6204aff0542f32628ee2005f27b899a544e5a284b0ec743ee787` | `9c13d6b303dd4850c94a8bcf661d9f748e3fcf06` |
| 2 | `admission-candidate.patch` | `35dd5c57e57c2a9d50b9f9b335f0b56ba15690f44fa19812785c34e21c98c50b` | `985e1eccb0815c68f13ea6e6330e3ea98f45b9aa` |
| 3 | `background-claim.patch` | `6c7a0a84daba8c02c9559346e0b9751b9ec7b68f0c76fe5d55f19c7c0dbc1158` | `fc336cfe52e99397bc028f39252afa7c8ae83f03` |
| 原临时注册复验 | `test-registration.patch`（仅叠 1–3） | `fdbb64764405d4122262d59c99db59ec3c90a6c1b6c9321acb5bb1c14b6749c9` | `cb9c1454c5572b80240e0d8f1fbd2fe23b0b56e9` |
| 4 | `live-use.patch`（相对 3，不含注册） | `5fc70c56692c7cd4b05e2900039f31fed583bdb540bfec3e38717158b2f192cd` | `fd0cb115302ce0544473a343ccd801cf5cf0605b` |
| 临用专测 | 同一 `test-registration.patch`（叠 1–4） | 同原件 | `bbb6c756e8b5c2c991b3f19636569e2f66d863e7` |

交付 `~/.local/state/miniapp-hub/b3-live-use.x5KZ9C13/`。在干净同 SHA 工位逐件 `git apply --check` 再 `git apply`，不能三方合并；只在隔离专测应用临时注册，测试后 `git apply -R test-registration.patch`（已执行，不是迁移向下回滚）。迁移专测的后序仍为 `112725 → 115838 → 123806 → 145717 → 151805 → 161234`。独立索引逐件正查并写树，临用及临时注册反查，撤二者回到已验的第 3 步。真实索引条目逐字相同，无暂存、提交或推送。报告独立于窄补丁。没有叠其他平台候选。

## 三条授权边界

1. **领取与提交。** B3 从已提交候选定位，按应用/主体、原会话、草稿及当版、域槽、全组 M1 `FOR UPDATE NOWAIT`、精确 F1 复验；B2 当版已审核快照照旧严读。平台事务所有者以同一个会话栅栏/工作组写意图及同次新随机票据的摘要，只有驱动确认原 `COMMIT` 后才构造不可复制的临用对象；业务编排只向上返回规范提交分类。未反推已冻结旧领取里的不可兑换摘要。未确认、取消都不交许可或安排重调；确已提交后即使丢弃内存对象，`sending` 也不重新成为 `staged`，并且没有重建、补发或恢复入口。驱动确认未知不证明已经提交或回滚，单次 `staged`/空读也不是恢复依据。若实际回滚，现 schema 在进程重启后不能区分该次失败与从未领过；没有为解决这个差异另烧一次意图。所测断连是终止仍在 `COMMIT` 等锁的连接，不是 PostgreSQL 已提交、驱动未收到 ACK 的故障模型。取消夹具丢弃 future 后还终止该连接，不承诺单靠 future drop 一定回滚。
2. **送审临用。** 现存平台内 A1 凭据准备可发生在媒体授权前。提交领取后不续窗；A1 与媒体适配共享本次局部上界，临用再复验同应用/主体/原会话、当前 B3 候选和开启、全组、精确目标 `sending`、票据摘要、场景、F1 未绑定代次、冻结上界及撤销/冲突/判定。所有行锁拿齐后取 PostgreSQL `clock_timestamp()`，取会话、原业务、域槽、F1、尝试及票据最早界；毫秒截断再扣 1ms，从查询前的单调锚定起算，查询、返回和提交耗时只扣不加。平台内部取即时 OpenID，不把它、URL 或字节返回 B3；提交临用事务后同步校验凭据代次并编码，到 `.send()` 的应用移交前再验单调余量，最后检查与应用移交之间无业务可控 await。不持锁跨 token、媒体网络或文件读。**最后权威资格判定和物理发包不是原子动作**：最后查询之后才提交的权威撤销不保证拦回，连接等待、线程调度、首次 poll、实际发包及已接收请求不能由这项证据覆盖。受控门后暂停只证明单调上界跨界不交，不证明门后撤销可追回。137ms、2s 和夹具短会话均不是生产 SLA。
3. **既有票据双门。** 没装隔离的 B3 复验桥时，旧口不会兑换有界社区意图。首次经既有 M1 票据平台范围、精确原尝试及 `UNBOUND_FULL` 查找，再用同一个 B3 版/原会话及平台栅栏复验；事务外读实际净化代次，校验格式、长度和 SHA。无论读出或 I/O 失败，最终重新查同范围、精确票据及尝试、原会话、候选当版、场景、截止、撤销/冲突/已判定，比较完整图片证据后才准交付；失效返回原平台空 `404`，不是存储失败或新图片 API。GET 最后授权与 body poll、物理首字节之间仍有空隙，不保证逐字节追回。现有 R5 48h 收件、Avatar/Profile 旧口、F1 未绑定定义、M1 35/40 分钟形状及持久保留/删除约束未变；没有用更短窗口替代停写。

## 联调实证

只运行新切片及两条邻接。应用通过真实本机 Hub `AppContext`/平台装配、真实合成身份和域受理；GET 用既有控制器与本机 IPv4 TCP，未自造字节接口。净化及对象读走隔离本机真实存储；仅微信身份、凭据、媒体上游受控。不出外网，没有真实账号、对象或微信；未用 IDE、真机、P2，也未重跑受理或领取矩阵。正例的平台 GET 用实际路由，不以新 HTTP 公开合同或网关资格为验收。

| 独立目标 | 观察到的结果 |
| --- | --- |
| `committed_forum_permit_posts_once_and_existing_route_rechecks_bytes` | 9 图与 1 图分别走同一域执行链，各独立查到原组仅一个意图、同尝试不可再领，受控媒体 POST 各 1；既有平台 GET 各 1，实际解出的净化 SHA 与主库精确尝试一致，无提前收件。首门前撤销已提交则 `404`、无读后事件；另一图读后暂停，独立库钟已到原会话界，终检及随后新请求 `404` 空体。 |
| `commit_failure_and_cancellation_drop_the_unconfirmed_ticket` | 四次实际 `COMMIT` 等锁均从独立连接看到无已存票据/意图、未返回许可、A1 0 / 媒体 POST 0。四个分支依次为延迟 FK 拒绝、真实断连未确认、取消后终止连接、确认成功后丢弃对象；独立意图数为 `0/0/0/1`，最后一次不能重领。 |
| `a1_preparation_cannot_authorize_after_original_session_revocation` | 真实 A1 请求 1；回复前另一连接撤销原会话，最后门拒绝，媒体 POST 0，原尝试 `not_sent`，不可重领。 |
| `final_query_wait_uses_post_lock_clock` | A1 后在最终查询实际等待 F1 代次锁，`pg_blocking_pids` 从独立连接证实同一等待者跨原会话界；放锁后媒体 POST 0，确知未交。 |
| `elapsed_original_budget_closes_between_final_query_and_handoff` | 完成最终数据库门，在应用移交前暂停跨原会话界，独立 PG 确认已到界，恢复后 POST 0。 |
| `transport_disconnect_is_unknown_and_does_not_rearm` | 受控端已收到真实媒体 POST 1 后断连，存 `unknown`、无 trace，未猜作未发，不重领或补发。 |
| `community_early_callback_ack_is_durable_without_publication`、`synthetic_wechat_fetches_real_f1_and_callback_is_durable` | 原 R5 收件确认与旧头像 M1/F1 真实环回邻接通过；未跑 P2 或改变旧头像接口。 |

最终 8 通过／0 失败／0 ignored，仅计 `run-delivery`。复用只接受 17.12 的 `pg-admission.sh`，故障和观察使用新实例的独立连接，runner 非数据库 owner。`db.log` 记录本机 IPv4/HBA/socket 验证，结束前 `verify_` schema 与对象条目都为 0，结束后 PID、监听、socket、实例目录均消失。离线锁定构建与 `cargo clippy --offline --locked --lib --tests -- -D warnings`、格式、专测可逆注册和撤注册后 lib Clippy 的退出码在同目录；Cargo JSON 精确选择本工作树 lib 测试二进制，`test-executable.sha256`、`test-names` 和 `--exact --list` 各单例留证。早期夹具编译/运行失败留本机私有记录；曾因未清读屏障导致客户端错误携带合成票据路径，已脱敏该段日志，最终轮不保留票据值、OpenID、凭据或原始图片字节。

## 未放行

平台时间和现有业务窗口只证明本机本次截止闭锁，不保证线上可在最短余量内完成交付、取图或等待回调。正式停写、跨进程未决事务对账及旧写者隔离没有验收，不部署。不可变 M1 行及领域候选的保留/外键风险沿用原受理、领取报告，未以新删除机制或续期绕开。没有确认实际 4.2 全部、正式注册、4.3、P2、收敛公开、S1 或生产合同。
