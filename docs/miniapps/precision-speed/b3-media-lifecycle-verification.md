# Precision Speed B3 4.1 私有图片生命周期验证

## 交付边界

本工位只交付域内候选：预留、净化封存、取消、版本与代次精确绑定、同事务释放及过期候选。没有媒体路由、配置开关、生产入口、M1 调用、读图授权或调度接线。文字提交仍按 R7 拒绝未接入的图片字段，不返回 `202`。没有改 R7 的 `state <> 'pending'` 或迁移历史数据。两仓活动 OpenSpec、前端代码、OpenAPI、公共 Bruno 和任务勾选均未修改。

- 应用、作者、同一有效会话、草稿及目标版由域内短事务复验。首版用与 R7 相同的草稿锁；重提还锁当版帖子，且只允许已有文字失败版的下一版。每稿九个未绑定有效槽，同一图使用独立槽 ID。F1 暂存凭证只上传，无封存或读图权限。
- 封存前后分别验证会话、草稿、版、未取消及未到期槽；中间由实际 F1 领取租约、净化和完成不可变代次，不持身份、帖子或草稿事务做对象 I/O。再次封存读回相同净化代次。F1 已封存而域复验失败的代次仍未绑定，可回收，不算业务成功。
- 绑定接受域内封存结果，复验应用、作者、草稿、会话、目标版、槽和代次；稳定引用 ID 是槽 ID。绑定在调用者短事务内，任何绑定失败必须回滚整笔。文字失败不会调用 F1 绑定，不撤销可供修订的私有槽，不降级发布纯文字。释放按所属帖、版和精确引用进入 F1 回收，取消和过期扫描跳过绑定记录；实际文件删除由既有 F1 回收器完成。
- `bind_in` 的首次帖子 ID 来自未来同一事务的帖子写入方；本片不创建待审帖，只用合成目标 ID 证明事务边界。调用方不得以外部帖子 ID 调用，也不可在绑定失败后继续提交。4.2 接入时须由帖子领域提供已锁定的目标版本，并把引用、审核意图及提交回执一起写入；有效案件的保留判定先于任何释放。没有给 R7 文本移除流程挂上未经案件核验的批量释放。

## F1 可用端口与尚缺的合同

使用 `PrivateFiles::issue`、`complete_as`、`full_evidence_in`、`bind_in`、`release_reference_in`、`cancel_unbound_in`；不读写平台私有表。现有 `issue_in` 会把每个槽标记为头像托管，**不能**用作社区的同事务签发。候选使用现有通用签发，再在新的短事务复验并保存，只有后者确认后才交付表单。竞争失败或落库回执未知时不猜测关闭槽；未交付的 F1 槽按原租约到期。未封存的同 `localImageId` 冲突，不保存原始签名，也不补发。已封存的同输入在域/F1 均有效时只返回已就绪代次，不重发表单。净化失败可显式取消后再预留；不承诺在活跃 F1 租约上立即重试。

域就绪期限保守取原五分钟上传截止；`full_evidence_in` 会复核平台资格但不返回实际 `unbound_until`。前端接入前的最小平台方向：社区调用无头像副作用、复用同一会话锁/签发语义的用途受限 `issue_in`，再用仅返回同槽同代次未绑定截止的检查口；若要在同一逻辑预留上恢复未封存回执，需 F1 按同一会话和作用域安全换发授权或明确裁定不可换发。完整批量预留、动作回执、重放恢复、配图帖版本及 HTTP 字段尚未交付，不能用此片标记 F5/F8 通过。

## 合成基底、运行与读回

初始、最终 `HEAD` 和 `dev` 均为 `f024ee442cf089d88711bac5c6085c762e6838b8`。先核 R7 跟踪补丁 `c8cb63a34a12f1bc565fadadf1d42bda448e4abb24a8106e561cfd451f89cf50`，逐一核 12 个新增文件（不含 R7 报告），清单 `117b4f5f8f11a77c2d7c0e96c2c0ddae38d304ac0da432d9de391dc9ce339fdd`。B2 归档 `SHA256SUMS` 全部通过，依次 `git apply --check` 和应用 `b2-only.patch`（`24991f6707d174b35f73849100ca8eb4764d7d354c0f537d5b6df9b340000799`）、核 41 个路径，再检查和应用 `b2-assembly.patch`（`3a852f3b281a8019143cd403b82588fe16cb38634cc76b0717d5d807ac32bdbe`）。B2 仅为本次测试输入，不代表正式接线。

核对迁移候选后选 `m20261130_123806_precision_speed_community_media_reservations.rs`，晚于 R7 `112725`、B2 `115838`、R4 `120425`，也晚于 R4 工位未注册的 `121833` 生成样本。B3 临时接线仅修改 `migration/src/lib.rs` 两处注册。无上层模型、运行时、路由或依赖临时改动。

使用新建 PostgreSQL，仅听 `127.0.0.1`，守卫核对专库 `miniapp_hub_test`、无特权的 `miniapp_hub_test_runner`、连接地址和每轮 `verify_` schema 所有权。应用使用合成会话、微信失败哨兵、独享 Local 目录；竞争测试仅替换对象驱动控制暂停点，仍执行实际 F1 的数据库、写入意图、净化及收尾。复现时先还原已核基底和测试注册，依 `tests/README.md` 准备一次性库并注入 `TEST_DATABASE_URL`，再运行：

```sh
CARGO_NET_OFFLINE=true cargo test --locked --lib community::media::tests -- --nocapture
CARGO_NET_OFFLINE=true cargo test --locked --test precision_speed_community_text review_failures_revision_and_strict_input -- --exact
CARGO_NET_OFFLINE=true cargo test --locked --test miniapp_private_files_f1 authorized_upload_seal_private_reads_and_revoke -- --exact
```

| 检查 | 结果 |
| --- | --- |
| B3 Rust 定向 | 3 通过、0 忽略。20,000,000 字节上限声明、实际暂存超限；成功净化 JPEG/PNG/WebP，拒伪报 PNG 的 JPEG；跨应用/作者/草稿/版拒绝；第九槽竞争、封存竞争及安全重入；文字失败、精确代次、提交前不可见、回滚、取消、滞留和仅释放所属引用。 |
| 受控对象读暂停 | 独立 PostgreSQL 连接在 F1 对象读期间成功提交帖子换版、会话撤销；恢复后换版不登记域封存结果，撤销使 F1 最终写拒绝。独立连接读回未绑定、版推进且仍是私有文字失败态。 |
| R7 / F1 受影响回归 | 各 1 通过：文字失败/修订/严格输入；原 F1 上传封存、授权读取及撤销。未重跑 R7/B2 全套或既定双仓 79 次 HTTP。 |
| 工程检查 | 合成装配 `cargo fmt --all -- --check`、`cargo clippy --locked --lib --tests -- -D warnings` 通过；恢复后 `cargo check --locked` 通过。未经正式装配时专用迁移不注册，不能把裸工位的数据库运行当验收。 |
| 清理 | 独立管理连接读回 `remaining_verify_schemas=0`、`runner_db_owner=false`、监听只在回环；停止 PostgreSQL 后确认端口不监听，删除实例目录及一次性凭据。对象目录随夹具销毁，F1 回收测试确认有删除、无失败及其他引用仍绑定。 |

首次生成器未注入专库 URI，按开发默认回环地址连接池超时；未确认任何连接或数据库写入，随后只用新专库显式 URI 成功生成。首次 `cargo check` 的 `AppId` 返回类型及 `FileError` 转换错误已修复。链接器重复调试映射警告不影响链接。未测试全部极限字节/解码向量、CPU 时间耗尽、跨进程部署回收、客户端未封存回执恢复或真实对象权限。

## 可逆产物

私有证据目录：`~/.local/state/miniapp-hub/orca-closeout/b3-media.KdM7hmaa/`。里面有 `baseline.patch`、`baseline-new.sha256`、`baseline-tree`、R7/B2 逐项日志、`b3-rerun.log`、`text-focused.log`、`f1-focused.log`、`clippy-final.log`、`teardown.log`、`restore.log` 与 `SHA256SUMS`。

| 文件 | SHA-256 |
| --- | --- |
| `baseline.patch` | `8a61eb3830cfb751a4b2c06e4d5b992213af9fa36411c309ab1c0e949435dda9` |
| `b3-code.patch`（合成基底上的纯 B3 代码） | `0974bc11098005a0429ea13f66432801dc86d6975cea71fa93d61e8b8791764b` |
| `b3-test-registration.patch`（可逆迁移注册） | `c0c3b7d131461d20102c86c825bbe6a1a46d5519a8e4088db9bf56b788ac44c3` |
| `b3-standalone.patch`（对初始 HEAD 的纯 B3 代码） | `37ba27d19c2fcd2ab0b534fc910fbf92327da31443bd720603099a2e4ce12908` |

先撤 B3 注册和 B3 代码，验证合成基底跟踪补丁及新增路径逐项一致。再逆序撤 B2 装配、B2 补丁和 R7，确认工作树回到初始无改动状态，再只应用 B3。合成清单中的两份共有文件不能当初始 HEAD 裸工位的文件哈希，使用独立 `b3-standalone-paths.sha256`；其他五份内容相同。未提交或推送。

## 后续门槛

- **4.2**：只用向前迁移允许新配图帖版本待审，证明旧 pending 不会复活。帖子域负责当版、顺序、文字拒绝和私有失败投影；现有 M1/A2 只处理特定尝试、精确 F1 未绑定代次及持久回执，由社区最终事务复验。末图通过只允许同版公开一次；B3→S1 的事实由该转公开事务写入，S1 只消费已经提交的事实。本片无公开事实、通知或伪公开。
- **4.3**：以当前帖版、变体和精确引用从帖子/作者/案件三个范围分别授权。每次新读复核可见性、会话和角色及案件保留期，再交 F1；不回落至原件、旧云、公有 URL 或客户端自报引用。实际 HTTP 接线后补 OpenAPI、定向 Bruno 及双仓 F5/F8，验证签发表单和成功状态、能力关闭、丢响应查证和不自动降级。
- **生产**：R4 可信清扫、R8 环境、真实微信资格和安全回调分别验收；本轮未访问生产、真实微信、IDE/真机或外网，不批准启用。
