# B3：从已提交待审出处精确领取

**结论：隔离主库的领取及单次意图已验证，默认无运行态调用者。** 本切片只确认 DB 写入，不交传输许可，不签发可兑换票据，不取 OpenID 或图片，不连真实微信或网关。未连接队列、调度、公共 HTTP、S1、B2 公开计数、收敛或生产；不勾选 4.2。

## 固定输入与复验

Hub `dev`/工位 HEAD：`f024ee442cf089d88711bac5c6085c762e6838b8`。在 `~/.local/state/miniapp-hub/b3-admission-composition.ItK9CdE6/` 核 `admission-delivery.sha256` 11/11；基线上只叠下表两件，到达真实受理候选。后台 F1 `62d8b1af836143ff67e124668c851b07f32311241acd80d35a3c5d565eb58415` 只在独立索引对应原 F1 锚点复验（`4a2aa5d22c57a903989c567e0823a9dd3654ccc0` → `f3505ae3837f573e1b1e2b15d51c08ac7b0cbe93`）；取其应用、主体、原会话行栅栏和精确未绑定代次口径，不叠补丁、测试出生或其注册。未另叠旧 M1、B2、S2、成绩或 P2 候选。

| 次序 | 变更件 SHA-256 | 应用后树 |
| --- | --- | --- |
| 原冻结组合 | `905f91809e8c6204aff0542f32628ee2005f27b899a544e5a284b0ec743ee787` | `9c13d6b303dd4850c94a8bcf661d9f748e3fcf06` |
| 原受理候选 | `35dd5c57e57c2a9d50b9f9b335f0b56ba15690f44fa19812785c34e21c98c50b` | `985e1eccb0815c68f13ea6e6330e3ea98f45b9aa` |
| `background-claim.patch`（仅相对原受理候选） | `6c7a0a84daba8c02c9559346e0b9751b9ec7b68f0c76fe5d55f19c7c0dbc1158` | `fc336cfe52e99397bc028f39252afa7c8ae83f03` |
| `test-registration.patch`（原临时注册，专库测试用，已撤） | `fdbb64764405d4122262d59c99db59ec3c90a6c1b6c9321acb5bb1c14b6749c9` | `cb9c1454c5572b80240e0d8f1fbd2fe23b0b56e9` |

新增证据在 `~/.local/state/miniapp-hub/b3-background-claim.zDIIv5Wb/`。`replay.log` 从 HEAD 逐件预检、正向写树并反向回到 HEAD 树 `24823d0bd0bf22c0b11cf55cb703b70170f971a5`；`real-index.entries` 与冻结受理交付的真实索引逐条相同。工作树留组合及领取候选，本文单交；无暂存、提交或推送。复原时在干净同 SHA 工位逐件 `git apply --check` 再 `git apply`（不要直接套后件或三方合并）。仅在专库测试构建前装最后一件；结束 `git apply --reverse test-registration.patch`；这是临时模块布线撤除，不是迁移向下回滚。专测 Migrator 复用受理的顺序 `112725 → 115838 → 123806 → 145717 → 151805 → 161234`，没有增加迁移或正式清单。

## 锁下证据与输出

- 上层只收应用和帖/数字版/工作 UUID/目标尝试作定位。主库已提交候选及当前指针的首读只确定锁键。已启用应用与同应用主体行 → 真实原会话（`FOR SHARE`）→ 同稿 advisory 锁 → 当前帖、出处和完整候选项 → 按槽 UUID 取域槽。重读等值比较作者、稿、当前版、状态、工作 UUID、原会话；逐项核完整位置、槽、代次和归属。B2 只用同版严读（含显式空集），不重审或查当前词库。原会话栅栏本身不提供出生证明；只有领域私有 `LockedVersion` 能从这条读取路径消费整组。平台接缝是隔离装配所用的内部口，依赖调用方在锁下核领域归属，不可单独暴露为任意行号或成员列表授权口。
- M1 锁同一事务的每个精确 `Community/Forum` 尝试，按 attempt UUID 执行 `FOR UPDATE NOWAIT`；核工作范围内总数、冻结上界、原会话与精确尝试映射，不取 trace advisory，不以 `SKIP LOCKED` 漏成员。只选该组的目标 `staged`，同组已记意图的项仍须满足无撤销/冲突及期限等完整证据。再按 F1 槽 UUID 取槽及精确代次锁，保留原会话、`UNBOUND_FULL` 及实存截止检查。M1 摘要、格式、字节数逐项与 F1 净化证据比较；不读对象字节。平台写 M1，域不写平台表。
- 最终 UPDATE 单采锁后的 PG 当前时刻，取冻结上界、全组域槽、M1、F1 与原会话最早界，须严格剩余大于明确的内部领取预算。夹具预算 `137ms` 只为检验存储条件，不是传输成功窗；锁、语句和事务超时（`2s/3s/5s`）只是本切片的等待护栏，与旧 F1/头像 `2s` 条件无关。保留既有 `35/40min` 字段形状及 `48h` 收件语义，不用它们决定业务期限，也不许按样例续期。最后授权点不是物理 COMMIT 时间。
- `sending` 在这个切片表示**已持久记录发送意图**，不代表已发、已受理或结果未知；按旧 CHECK 原子写意图、期限字段和随机 32 字节摘要，不生成摘要原像、URL 或 `SendPermit`。既有取图/身份临用口拒绝有界社区意图；没有迁移列的旧 schema 保持旧行为。成功只返回 `()`；到期和其他资格失败无写，不伪作 `not_sent`；已知 COMMIT 拒绝与确认未知分别返回，均不给外部值、均不自动重领。确认未知不证明已提交也不证明回滚；真正已越过传输边界的 I/O 不可追回，本轮没有此类 I/O。

## 定向实证

离线锁定编译，从 Cargo JSON 取本工作树 lib 测试二进制，核摘要和 `--exact --list` 单例。使用冻结受理护栏 `pg-admission.sh`，新 PostgreSQL 17.12 非 root、随机 IPv4 `127.0.0.1`、私有管理 socket/data、非 owner runner、每例独立 schema。只用合成身份正常签发认证、受控 T1 和真实 B3 受理写 1/9 图；F1 真净化封存及 M1 原暂存口，无真实账号、外网、IDE、真机、P2 或旧大矩阵。

| `run-delivery/` 精确目标 | 独立实证 |
| --- | --- |
| `committed_one_and_nine_claim_exactly_once` | 从真实受理后的 1/9 图领取。独立读领取事务提交前 0，显式回滚后 0，确认后只见指定 app/工作版/原会话/原尝试 1，重复拒绝且摘要逐值不变；未出现 trace 或收件。取图查找及 OpenID 临用闭锁。错 app、版、工作或尝试及另一真实作者拒绝。受控最终 PG 采样在预算边界 `−1/等号/+1` 为 `通过/拒绝/拒绝`，逐笔回滚；该采样只有测试构建可注入，不替代真实锁等待。 |
| `no_partial_intent_on_busy_missing_revoke_or_commit_failure` | 另一工作版尝试、定位后过版、B2 旧 NULL、M1 后序行忙、后序 F1 封存指针丢失/摘要不符、后序撤销及原会话撤销均闭锁。延迟 FK 实际拒绝 COMMIT，独立连接零意图。另用延迟约束和真实行锁卡住 COMMIT，经 `pg_blocking_pids` 观测并终止该连接；驱动未确认、独立读 0，不自动重领。这不是「数据库已提交但驱动 ACK 丢失」的实证；该精确传输故障未注入。 |
| `waits_recheck_original_session_and_current_domain` | 独立观察连接核同一个等待者在域帖/F1 代次行锁前未到期、放锁前已跨域槽/F1/原会话截止；各自零意图。同主体另签真实有效会话，不能替代原会话。F1 限期提前是受控专库造边界，不宣称真实上传窗内 F1 通常先到期。 |
| `general_claim_cannot_write_community_intent`、`ticket_is_repeatable_but_scope_revocation_and_deadline_are_enforced` | 原通用社区领取闭锁及原头像票据范围、撤销和期限窄邻接，无 P2 参数及旧夹具行为更改。 |

最终 **5 通过／0 失败／0 ignored**（3 新增、2 邻接），仅计最终轮。`run1`、`run2` 原失败日志保留：夹具先误用代次列名，再只改 `unbound_until` 未同时满足 `reap_at` 约束；未把失败当授权证据。`run3`、`run4` 是中间定向轮。`fmt-final.log`、`clippy-delivery.*`（`cargo clippy --offline --locked --lib --tests -- -D warnings`）、`build-delivery.*`、`test-executable.sha256`、`run-delivery.exit` 及 `run-delivery/db.log` 记录格式、构建、逐例退出和清理；撤注册后的 lib Clippy 单独记录。最终库关停前 `verify_` schema 和对象条目都是 0；关停后 PID、监听、socket、实例目录都不存在。早期编译错误及 macOS 链接器重复 debug map 警告保留。

## 红门与后续

本口新增依赖 M1 原有界归因不可改和原工作槽不可重开；`sending` 意图没有本轮擦除或清扫机制。既有 M1 有界行删除触发器和主体外键仍可能阻塞物理擦除，旧收件清理不移除此记录；领域候选及项目也强引用旧帖/域槽。平台、领域和隐私须另定防重开所需最小记录与可回收的有限保留时点，不能以删行重登记、续期、永久留整行或跳过触发器规避，不签整体清扫。

生产最小内部运输预算尚无证据；下一步分别过送审临用、取图、收件后独立公开收敛、停写与生产门。不从本次成功领取推断能传输、能收件、能立即撤销在途 I/O 或能公开。
