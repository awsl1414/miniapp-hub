# 第二批通用能力派发方案

微信稳定凭证和安全消息回调已验收并合入，后续批次沿用本方案的依赖和验收条件。[微信底座主规格](../openspec/specs/wechat-openapi-foundation/spec.md)

规划基线为含测速目录持久化 `fd7cfd0` 的 `dev`；三份已签收报告基于 `7a83489`，会话和微信接缝仍适用，迁移与模型注册只按派发时的最新合入树。本文不派工、不宣称已经生产签收。每张卡一个可验收提交，依赖以**已合入 SHA 及通过证据**为准；代码不能从规划提交前的树接线。

取证输入是已签收的 `wechat-core-report.md`、`profile-files-report.md`、`messaging-report.md`（派发材料 `/tmp/miniapp-hub-capabilities.B0f0D8pC/`）。各设计保留采用的官方来源、现场不确定项和取舍；独立实施无需本机临时报告才能执行。

## DAG 与首批

```text
B1a 现任作者 → 实际合入、交共享锁 ─┐
规划合入 → A1 独占准备（可先派） ──┴→ A1 接线、回归并合入
A1 → A2 / F1 / T1 / W1 / S1
A1 + A2 + F1 → M1
A1 + T1 → P1；P1 + F1 + M1 → P2；P1 + A1 → P3
S1 + A2 → S2
W1 + F1 → W2
A2 → K1；K1 + A1 → K2
社区：A1 + T1 → 后续 B1a 适配验收 / B2 文本接线；B2 + F1 + M1 + A2 → B3 → B4
```

首批只有 **A1** 可准备专属协议/cache/夹具；不得同时修改 B1a 正在工作的 `platform::auth` 或任何共享接线。已确认社区 B1a 工位存在有主人的未提交实现，暂不覆盖、不暂停、不重置；其 `bearer`、`EnabledApp::id/authenticate`、`Authenticated::{app_id,user_id,revalidate}` 是候选。以 B1a 实际合入 SHA 复核签名再补所缺 OpenID/登记接缝，不重复 actor；交锁前 A1 不交半接线提交。若 B1a 合入受阻，协调者裁定如何先交接接缝，不让 A1 等待尚未交付的 T1、也不批准以旧分支完整含重复实现的版本直接发布。B1a 如已先交付文字域，后续平台适配必须纳入 B2 前签收并由社区作者/协调者指派；B1b 仍沿原依赖，B2 准备可并行但共享接线按原计划串行。P2 与 P3 可并行准备，各自改资料副本/擦除组合层前独占并以先合入者为基线。图中 `/` 表示可并行准备，不代表共享文件可并写。

### 社区交接门（未解除）

现有社区五类规划文件按协调者指示保留，不能视为已经与平台合同对齐。正式交接时由有权作者一次更新 `proposal.md`、`design.md`、`specs/precision-speed-community/spec.md`、`tasks.md`、`dispatch-plan.md`，不勾未完成、不改测速规划：

- HTTP 表、回调增量、B3 任务与白名单把未实现 `/wechat-callback` 替换为唯一 `GET/POST /webhooks/wechat/apps/{app}`，删除社区供应商、回调注册、通用存储、认证抽取的重复所有权；不改 CloudBase 旧路径或客户端 20 操作。保持作者/公众/案件授权、短期领域读图凭证和逐次复验、错误映射及废弃/保留时点。
- B1a/B2 消费 A1 与 T1，B3 消费 F1/M1，域保留草稿额度、当前版本绑定、案件证据及末图发布/计数事务。提交后重新严格验证社区变更和 B1a 现有回归，再派依赖任务；C0/C1 校对传输合同，不发第二套推送。原 V1/V2 真机、旧 HMAC、库存、附件权威登记及迁移审批仍阻塞真实切换。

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
| A1：规划 SHA；接线另等 B1a 合入交锁 | `src/integrations/wechat/{access_token.rs,access_token/**,http.rs,tests.rs}`；接线后 `src/platform/{applications,auth}/**`、`src/controllers/platform/miniapp_sessions.rs`；若确需仅窄只读 `src/models/{miniapp_sessions,miniapp_identities}.rs`；S(core/tests/deps) | `wechat_foundation_a1`：冷启、两应用并发、TTL、轮换、旧拒绝和三种失败语义；原会话完全回归 | 应用登记、AppSecret、权限/出口、轮换与副本预算 |
| A2：A1 | `src/integrations/wechat/callback/**`、`src/controllers/webhooks/wechat_callback.rs`、`tests/bruno/platform/wechat_callback/**`、`examples/bruno_wechat_callback.rs`；S(core/http/tests/deps) | `wechat_foundation_a2` + `wechat_callback` Bruno：官方向量、未启用和篡改、PostgreSQL 合成判重及失败不 ACK | HTTPS 域、独立秘密、后台安全 JSON、CloudBase/网页客服路由切换与回退 |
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
