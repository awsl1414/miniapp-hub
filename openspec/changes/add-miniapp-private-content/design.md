# Design

## Context

已签收资料与文件报告（`profile-files-report.md`，7a83489）和底座报告分别确认 Loco Storage 行为及微信 V2，迁移从含 fd7cfd0 的最新合入树向前追加。消费者为资料、社区；对社区保持公开、本人、案件策略及业务事务。

## Goals / Non-Goals

一套平台持久存储与审核状态；域保留业务附件关联、凭证语义和可见性。不引入通用供应商框架。

## Decisions

- 本地使用 Loco `ctx.storage` Local 私有根与专库，不在静态目录，不接受用户 key 或 URL；无外部对象配置仍可重复验收。预留/封存/读取/回收通过最窄端口，检查应用、主体、用途、对象代次和显式域授权。短时写授权仅用于上传，社区既有图像凭证是社区授权，不是通用下载令牌。净化物读取经过域路由每次复核后代理；没有公开对象读取、路径或重定向。不把签名有效视作权限有效。
- 共用上传 `POST /api/v1/apps/{app}/private-file-uploads/{upload}`。域给出 `uploadUrl/formFields`；6 KiB 内的单个 `uploadGrant` 文本字段先于唯一 `file` 字段，签发绑定已认证的应用/主体/会话、用途、槽位、字节上限和 5 分钟 TTL；上传无需额外 Bearer，提交时复验会话/当版。只对该路由开流式体限（文件上限外加最多 64 KiB 封装，预算 60 秒），不改全站默认。并行暂存各写独占随机键，CAS 唯一胜出并封存不可变版本；超时旧工作不能重写。上传回复只表示暂存成功；完成入口验证净化和封存而非审核通过。像素上限 20 MP、每边 8192，拒绝动画、错误格式或超解码预算；方向校正、重编码清元数据，大图不超过 5 MiB，仅静态 JPEG/PNG，用受控缩略图。社区允许 20,000,000 字节及 WebP 输入，不等于微信送审格式或大小。
- 文本端口用可信调用方选场景（资料 1、回复 2、帖子/话题 3），按字段原样提交最终规范输入。应用启动先初始化 `Sessions`，再读取 `settings.wechat_text_safety` 的应用公开键列表，例如 `["example"]`。省略或空列表关闭，不构造审核客户端；重复、未知、未启用的应用或未开稳定凭证的应用使启动失败。资料和社区统一经 `platform::content_safety::text::TextReviewers::get(ctx)` 取得共享 `Arc<dyn TextSafety>`；缺席不得通过。审核临用经 A1 校验同应用主体并取 OpenID 和稳定凭证，不在启动时取票。微信判定用户是否在近两小时访问过小程序，Hub 会话有效期不能代替。微信 V2 仅明确 `pass` 通过，`risky`/`review` 拒绝，其余不可用；明确凭证拒绝才回报 A1，不重发。域仍负责写入时的权限、同意与版本复验；T1 不新增 HTTP，消费在 P1/B2 独立验收。
- 媒体 `stage_in(tx)` 记录不可变摘要、场景、主体和版本，`result_in(tx)` 只交规范结果；用 `version=2,media_type=2`，JPEG/PNG ≤10,000,000 字节。只传系统从已净化图构造的固定 HTTPS 审核专用 `GET /internal/wechat-media-review/{ticket}`。`ticket` 至少 128 位随机熵、只存摘要，短期、可撤销、绑定 app/attempt/版本；允许上游重复拉取，过期/撤销/不存在统一 404，依赖暂不可用 503。无重定向或缓存，不在客户端 DTO、代理日志或指标记录该 URL，不能作为用户下载端点。回环假微信拉图，不用公网隧道。
- PostgreSQL 持久工作 + Loco Task 有界领取；可用事务租约/CAS，外部 IO 和解码不持 DB 锁。尝试期限 35 分钟，审核 URL 最长 40 分钟且提前终止可 revoke；未知/孤立和冲突收件有界，默认 48 小时。平台回调从唯一入口按应用与 trace 记规范结果；提前事件先持久后关联，重复同义结果幂等，冲突挂起。未知受理/trace 写失败不自动再送；审结仅当版、同摘要且当次结果仍有效。公开前冲突阻止推进；已公开后告警/审计，不私自改域状态。发布事务由业务域重验，ACK 只证明收件。
- 使用复合作用域 FK 与查询/回收索引；回收只接受显式释放/保留，过期即时拒读、批处理物理删除，失败保留回收意图并退避。对账 staging 残余、不可变代次、引用和证据；不得因库行删掉就报告对象擦除。固定 Loco 版本由 Cargo.lock 校验。来源：[Loco 存储](https://loco.rs/docs/how-to/configure-storage/)、[1.3.1 Storage](https://docs.rs/loco-rs/1.3.1/loco_rs/storage/struct.Storage.html)、[文本 V2](https://developers.weixin.qq.com/miniprogram/dev/server/API/sec-center/sec-check/api_msgseccheck.html)、[媒体 V2](https://developers.weixin.qq.com/miniprogram/dev/server/API/sec-center/sec-check/api_mediacheckasync.html)。

### F1 运行与交接

- `settings.private_files.enabled` 省略或为 false 时关闭新上传与回收；无通用签发、完成、下载或列表路由。开启时要求现有 Loco Local 的绝对私有根，不与静态目录或 fallback 共享；根按单进程的服务用户独占持久挂载，禁止公开映射、外部写入及不可信符号链接。网关独立检查 body/连接限制及日志脱敏；按容量配额、备份、行权和审计策略上线，不使用真实路径作为默认。
- 单进程上传最多 8 个进行中、每应用 4 个，先于读表单；验证 grant 后每应用/主体 1 个，超出立即 503，无等待队列。grant 随机 256 位，库内只存哈希，不存原串或 Bearer。只复用精确 MatchedPath + POST 的 60 秒预算；其它路由仍使用原 Loco 限体和超时。表单 204 表示暂存，魔数仅作入场验证；完整解码、静态图、净化与隔离由完成操作执行。
- M1 在域校验应用、审核尝试和精确候选版本后调用 `authorized_image`；P2 在认证、同意和业务权限通过后签发槽位，完成后用域事务引用同一净化代次，读时重验当前引用；W2 的服务器拉取未来复用净化能力和按父记录授权，不拿上传凭据代替读权。调用方区分封存与审核、使用当前引用对账，且不得把存储键、摘要、原 Bearer、上传授权和原图记录到日志。
- 通过 Loco Task `miniapp_private_file_reap` 运行单批最多 8 个领取，汇报 confirmed/needs_recheck/failed；失败退避两分钟，遗留租约到期可重领。未确认写入成功的键最多每日复查一次并保留台账，迟到写不可发布；不能以删行代替擦除。没有自动调度，启用环境必须安排受控定时运行和容量、回收积压、失败监测。
- 本机需 CMake 和系统 C 工具链，使用 `TURBOJPEG_SOURCE=vendor TURBOJPEG_STATIC=1`，依赖 C 源码来自锁定的 Cargo crate；无 NASM 可降级到 C 路径。CI/Linux 构建和两阶段镜像检验无动态 TurboJPEG 并跑 CLI smoke，运行层无需新增 JPEG/CMake。

## Risks / Trade-offs

- 私有盘非多实例共享 → 本地单进程；真实启用先确认私有持久化、权限/容量/对账、HTTPS 审核可达、近期访问、配额与每应用回调。审核故障不降低为无图或公开未审内容。
- 传输占用较长 → 每应用及主体有界并发/积压，限体、超时与短期写凭据；读仅限派生物，拒绝 Range（416）避免首版代理分段复杂度。

## Migration Plan

F1、T1 分别验收，M1 依赖文件与唯一回调；追加迁移测试空库、已有库和异常恢复。默认关，关闭能力停止新处理但保留待查数据库与对象，不能误清域证据。社区接线由其作者持有，[交接门](../../../docs/miniapp-platform-dispatch-plan.md) 未解除前不合重复存储或微信审核。
