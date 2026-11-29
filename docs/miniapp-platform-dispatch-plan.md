# 第二批通用能力派发方案

原派发基线为 F1 合入后的 `dev@1c712abfa2b02945cea7a4f6c2bc86704e018f25`；本轮复核以 R1 已签收的 `dev@8dfcb5233a1d9de69aba6cfaed062910da3768b3` 为基线。A1/A2/T1/P1/K1/F1 已入库，社区 B1a/B1b 仍仅受控。见 [F1 后质量审查](miniapp-platform-quality-review.md)、[R1 验证归档](../openspec/changes/archive/2026-11-29-unify-platform-runtime/verification.md)和[精准测速全局矩阵](miniapps/precision-speed/feature-inventory.md)。本文不派工、不宣称生产签收；每张卡一个可验收提交，依赖以已合入 SHA 及通过证据为准。

取证输入是已签收的 `wechat-core-report.md`、`profile-files-report.md`、`messaging-report.md`（派发材料 `/tmp/miniapp-hub-capabilities.B0f0D8pC/`）。各设计保留采用的官方来源、现场不确定项和取舍；独立实施无需本机临时报告才能执行。

## F1 后重写与接线顺序

R0–R11 的白名单、目标、验收和准备代码回写见 [质量审查重写卡](miniapp-platform-quality-review.md#重写卡并行和合入顺序)。下列门在已合入 A1/A2/T1/P1/K1/F1 的业务依赖之上累加：

| 后续卡 | 正式接线前置 |
| --- | --- |
| M1 | R1 配置/票据、R2 授权、R3 文件引用和回收、R5 唯一回调、R6 审核读取边界；R8 的持久盘/恢复是实际启用门。 |
| P3 | R1、R2、R6；与 R9 资料切割同批合入，不等 M1 或 F1 持久盘。 |
| K2 / W1 / S1 | R1 + R4 各自的可信驱动；S1 的公开面另等 R6，实际已提交事实与出站要联测。普通 CLI 任务或默认调度器不是可信入口。W1 列表不等 A2/M1/F1，S1 不等 S2。 |
| S2 | S1 的持久受理来源 + R5 的 A2 注册边界，复用 R4 的维护接缝。无可靠 ID 不猜配。 |
| P2 | P3 已交资料组合锁；R2/R3/R6/R9 + M1；R8 是实际启用门。 |
| W2 | W1 + R1/R4 及 R3 的净化端口；只做按需净化输出，不等持久盘、M1 或 P2。 |
| B2 → B3 → B4 | R7 先以单一 T1 端口和直接切换的文字合同交社区；B3 再等 R3/M1/R5，B4 另验权威附件。实际切换另等 R10，不以受控通过批准外部迁移。 |

R0、R9a、R1 已签收，不重派。R2（`task_aa817a988242`）与 Redis 基础设施（`task_d42a52c96601`）在 R1 后均已放行、尚未签收：R2 独占授权与直接受影响领域及夹具；Redis 独占启动/配置、运行态、注册与 Cargo 接线。两者不共用写测试资源，越界先交锁。Redis 单验默认关闭、认证、短超时、断连恢复、隔离和脱敏，不接会话/队列/排行；仅当排行有可靠 Pg 权威和真实性能需要时另议可重建索引。

R3/R4/R5/R6 可独立准备；建议共享窗口 R2 → R5 → R3 → R4 → R6，R4 缺获准驱动可让窗但不解锁其下游。R8 默认 Linux、R10 的外部只读证据及 R11 清点可并行，实际启用和共享接线仍分开。R6/H3 一并处理 Scalar 分组：移除没有操作的 `precision-speed` 声明、对齐接口清单，断言展示分组均挂真实操作；H3 交付时才加其实际分组，社区现有 16 操作仍仅受控，不另立修分组卡。H3 只需 R6 的必要 HTTP 边界和已签投影，不必等待 R7 或 R8；合成 H3/C1/V0 不等真实 H2c/V1。现有 M1/P3/K2/W1/S1/S2/W2 准备件按签收接缝回写，不整支合入旧基线；P3 与 R9b 合卡、P2 后取资料组合锁。K2/W1/S1 的原串边是共享调度，不应当成手机号/反馈等产品依赖；R4 和 S1 的事实生产者仍是硬门。建议由协调者验收矩阵后再更改队列。

### 社区交接门

由社区 owner 在 R7 一次更新现有 `proposal.md`、`design.md`、`specs/precision-speed-community/spec.md`、`tasks.md`、`dispatch-plan.md`，不勾未交付任务、不改测速计划。A2 使用唯一 `GET/POST /webhooks/wechat/apps/{app}`；旧规划中的 `/wechat-callback` 未实现，不加重定向或兼容入口。社区只保留自己的字段约束、额度、版本绑定、案件证据及发布事务；复用平台身份、T1 及 F1/M1。实际装配和受控回归分别签收；C0/C1 联同 I0/I1 校对新合同，既有 V0/V1/V2 继续验收。B4 共用精准测速域的成绩登记/首写声明，不等排行上线；榜单另接 Pg、发布/撤回样本及本机删除联动，测速当次读数不入榜、不附帖。目标包不留 CloudBase 回退或旧 RPC 代理。旧包、授权映射、库存和未知应答只能在切换前按原权威结清；V2 及榜单共用单写切换与退云门，不能从昵称、同 AppID 或旧 token 推归属。具体阶段、关闭证据和各 owner 见[矩阵的切换方案](miniapps/precision-speed/feature-inventory.md#直接切换数据权威与关闭条件)。

## 每张卡继承的边界、工具与验收

**白名单解释。** 表中域路径及 `L(前缀)`/`H(名称)`/`S(子集)` 为上限，派发时展开并由协调者批准实际现存路径、迁移序号和生成输出。`L(x)` 仅 `src/models/{x*.rs,_entities/x*.rs}`、`migration/src/*_x*.rs`、`src/tasks/x*.rs`；`H(x)` 仅 `src/controllers/platform/x*.rs`、`src/dtos/x*.rs`、`tests/bruno/platform/x/**`、`examples/bruno_x.rs`。每卡另可写其 `tests/<套件>.rs`、`tests/fixtures/<套件>/**`；同一领域后继批只改卡内文件。未列路径只读，特别是其他领域、客户端、活动社区/测速工作树、他人 Git 状态、Rulesync、真实配置和已归档规格。申请越界或缺角色/库用 Orca ask，报路径/命令、冲突、影响和可继续部分；不私自扩大白名单。

**共享锁。** `S(core)`：对应 `src/{app.rs,platform/mod.rs,integrations/mod.rs,integrations/wechat/mod.rs}` 和 `config/{development,test,production}.yaml`；`S(db)`：`migration/src/lib.rs`、`src/models/{mod.rs,_entities/{mod.rs,prelude.rs}}`；`S(http)`：相关 `src/controllers/{mod.rs,platform/mod.rs,webhooks/mod.rs}`、`src/dtos/mod.rs`、`src/openapi.rs`、`docs/api/openapi.json`；`S(jobs)`：`src/{tasks,workers}/mod.rs`、`config/scheduler.yaml`；`S(tests)`：`tests/{requests,models,tasks,workers}/mod.rs` 及 `tests/requests/openapi.rs`，必要时 `tests/bruno/README.md`；`S(deps)`：`Cargo.toml`、`Cargo.lock`，只加必需依赖。全部 S 是**同一串行接线窗口**，先查正在推进的测速 H 批和社区 B 批占用；窗口内确认最新基线、生成/迁移序列、更新并测试、路径限定提交；合入验收后书面交给下一卡。未取锁可做专属代码和测试但不提交无法构建的半接线。模板生成不许绕过锁；生产配置只加默认关闭项，不写实际密钥或目标。

**工具。** 本地 Git、OpenSpec、Cargo/Loco（框架组件先生成；先查 Loco doctrine，数据库先读 PostgreSQL 技能）、官方文档、隔离 PostgreSQL、受控时钟/宿主/微信替身、回环 HTTP、Bruno CLI；不得调用真实微信业务、请求公网回调或存储、部署/push、接触真实用户数据或改其他环境。与开发在同实例时只用独立测试数据库和专用角色/独占 schema（显式设置 `TEST_DATABASE_URL`，不打印连接串）；复合约束、竞态、传输故障及迁移用多连接真实 PostgreSQL 验收。两应用 A/B、A 两用户，A/B 各一人拥有相同合成 OpenID 文本；断言跨域、日志脱敏和外部调用次数。无专用库则报告阻塞，不把全跳过算通过。

**每卡命令。** 运行 `cargo test --locked --test <套件>`（表列名字，非零例），再运行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`、`cargo test --workspace --locked`、`openspec validate --all --strict --no-interactive` 和 `git diff --check`。对任何公开 HTTP，随代码运行 `cargo api-docs` 并提交生成结果和对应 Bruno 集合；A2 非 `/api` 也要验证回调 OpenAPI 和真实 wire 匹配，若导出器当前排除该路径，在独占窗口扩展输出而不改变 API 中间件。M1 审核专用 GET 不属于客户端资源，仍用签名回环测试其 wire，不公开授权 URL。公开 HTTP 卡用本地 `cargo run --locked --example bruno_<名称>` 或上批已验收入口，只监听回环；从 `tests/bruno` 执行（先创建 `target/bruno`、代入实际端口与名称）：

```sh
npx --yes --package=@usebruno/cli@latest bru run platform/<名称> --env local --env-var baseUrl=http://127.0.0.1:PORT --noproxy --bail --reporter-json ../../target/bruno/<名称>.json --reporter-skip-all-headers --reporter-skip-body
```

会话接缝改动另跑 `cargo test --locked miniapp_sessions` 及 `tests/bruno/README.md` 既有会话集合。报告基础 SHA、单提交 SHA、路径、每条命令非零证据与缺项；所有真实启用逐应用另签，不是本地验收前置。OpenSpec 同步与归档在实施验证完成后办理。

## 任务卡

表中套件套用上方命令；各行继承禁止事项、允许工具和求助规则。内部 Task 无公开 HTTP 时不造 Bruno 用例；消费者验证共用回调的持久 ACK 不增加路由。

| 卡、前置或阻塞 | 独占可写 + 确需时申请共享 | 套件及必须观察到的结果 | 真实启用门 |
| --- | --- | --- | --- |
| A1（已合入；R1 更新共享接缝） | `src/integrations/wechat/{access_token.rs,access_token/**,http.rs,tests.rs}`；接线后 `src/platform/{applications,auth}/**`、`src/controllers/platform/miniapp_sessions.rs`；若确需仅窄只读 `src/models/{miniapp_sessions,miniapp_identities}.rs`；S(core/tests/deps) | `wechat_foundation_a1`：冷启、两应用并发、TTL、轮换、旧拒绝和三种失败语义；原会话完全回归 | 应用登记、AppSecret、权限/出口、轮换与副本预算 |
| A2：A1 | `src/integrations/wechat/callback/**`、`src/controllers/webhooks/wechat_callback.rs`、`tests/bruno/platform/wechat_callback/**`、`examples/bruno_wechat_callback.rs`；S(core/http/tests/deps) | `wechat_foundation_a2` + `wechat_callback` Bruno：官方向量、未启用和篡改、PostgreSQL 合成判重及失败不 ACK | HTTPS 域、独立秘密、后台安全 JSON、现行客服路由及启停验收；精准测速不以 CloudBase 作目标回退 |
| F1：A1 可信接缝 | `src/platform/storage/**`、`src/integrations/storage/**`、L(miniapp_private_file)、H(private_files)；S(core/db/http/jobs/tests/deps) | `miniapp_private_files_f1` + `private_files` Bruno：格式/体积、封存竞争、租约、按次读及物理回收 | 存储持久性/最小权限、容量、网关限体、对象回收与备份 |
| T1：A1 | `src/platform/content_safety/{mod.rs,text.rs,text/**}`、`src/integrations/wechat/{text_safety.rs,text_safety/**}`；S(core/tests) | `miniapp_text_safety_t1`：V2 场景/身份、终值判定、错误隔离及脱敏 | 真实审核权限、未上架额度、访问时效 |
| M1：A1、A2、F1；与 T1 共用 mod 交锁 | `src/platform/content_safety/{mod.rs,media.rs,media/**}`、`src/integrations/wechat/{media_safety.rs,media_safety/**}`、`src/controllers/webhooks/wechat_media_read.rs`、L(miniapp_media_review)；S(core/db/http/jobs/tests) | `miniapp_media_safety_m1`：回环微信拉净化图，尝试/trace/冲突、截止、独立事务及不重发 | 审核 URL 确实可达且不泄露、额度/格式、同应用回执 |
| P1：A1、T1 | `src/platform/users/{mod.rs,profile.rs,privacy.rs}`、L(miniapp_profile)、L(miniapp_privacy)、H(profile_privacy)；S(core/db/http/jobs/tests) | `miniapp_profile_privacy_p1` + `profile_privacy` Bruno：同意/撤回、空资料、数据副本及擦除，跨主体拒绝 | 处理目的、声明、期限、行权与备份策略 |
| P2：P1、F1、M1 | P1 的 profile/privacy 及 H(profile_privacy) 仅头像/组合；`src/platform/users/{avatar.rs,avatar/**}`、L(miniapp_profile_avatar)；S(core/db/http/jobs/tests) | `miniapp_profile_avatar_p2` + `profile_privacy` Bruno：有效读、待审及旧回调/撤回/清除竞态 | 头像用途、审核、文件权限和原件及派生物回收 |
| P3：P1、A1，和 P2 串行写组合 | H(profile_privacy) 及 P1 隐私组合仅手机号，`src/platform/users/{mod.rs,phone.rs,phone/**}`、`src/integrations/wechat/phone.rs`、L(miniapp_phone)；S(core/db/http/jobs/tests/deps) | `miniapp_phone_p3` + `profile_privacy` Bruno：同应用可信 OpenID/水印、专用码、重放、未知、解绑及副本 | 主体、资格/费用/配额、用途及授权、必要持久化/留存/密钥 |
| S1：A1，不等 A2 | `src/platform/notifications/{mod.rs,subscriptions/**}`、`src/integrations/wechat/subscription_send.rs`、L(miniapp_subscription)、H(subscriptions)；S(core/db/http/jobs/tests) | `miniapp_subscriptions_s1` + `subscriptions` Bruno：单模板宿主、合成提交事实、并发幂等、未知不发送第二次 | 真实生产者、一次性模板/落地、额度、责任人及授权 |
| S2：S1、A2 | `src/platform/notifications/subscriptions/**`、`src/integrations/wechat/subscription_events.rs`、L(miniapp_subscription_receipt)；S(core/db/jobs/tests) | `miniapp_subscriptions_s2`：精确 ID、早到、无 ID 不猜、取消、冲突与提交后 ACK | 真实回执与可靠 ID；需要逐条确认却不可关联则不开启 |
| W1：A1，列表不等 A2/F1 | `src/platform/feedback/**`、`src/integrations/wechat/feedback_list.rs`、L(miniapp_feedback)；S(core/db/jobs/tests) | `miniapp_feedback_w1`：页失败、挪页、重扫、过期、撤权和查询受控输出 | 原生权限和处理/保留依据、可信作业与安全输出 |
| W2：W1、F1 净化端口 | `src/platform/feedback/**`、`src/integrations/wechat/feedback_media.rs`、L(miniapp_feedback_attachment)；S(core/db/jobs/tests) | `miniapp_feedback_w2`：父记录绑定、按需净化、错误字节及到期清理 | 独立附件权限、期限、输出责任和额度 |
| K1：A2 | `src/platform/customer_service/**`、`src/integrations/wechat/customer_service_events.rs`、L(miniapp_customer_service_inbox)；S(core/db/jobs/tests) | `miniapp_customer_service_k1`：原生模式不变、已验文本去重/冲突、非文本无收件/资格 | 客服模式、后台路由与转发、轮值、保留处置 |
| K2：K1、A1 | `src/platform/customer_service/**`、`src/integrations/wechat/customer_service_send.rs`、L(miniapp_customer_service_reply)；S(core/db/jobs/tests) | `miniapp_customer_service_k2`：受控操作者、48 小时、有界额度、去权与未知不补发 | 微信资格、权限角色及片段签收、停发演练、排除人工并行冲突 |
