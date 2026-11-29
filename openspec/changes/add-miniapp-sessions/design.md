# Design

## Context

基线 `7f780ae` 已有 Loco 请求 ID、超时与请求体限制、访问日志、`ApiError` 归一化和 OpenAPI 导出；尚无业务迁移或微信客户端。`platform::applications::Application` 目前只为 Precision Speed 埋点提供应用键，不是认证注册表。动机见 [proposal.md](proposal.md)，HTTP 契约见 [规格增量](specs/miniapp-sessions/spec.md)。

## Goals / Non-Goals

**Goals**

- 先冻结应用归属和兑换两条接缝，使持久化和微信适配各自在只包含本规格的基线上编译与验收。
- 以 PostgreSQL 约束兜住应用隔离，以注入的时钟、微信实现和受控 OTLP 接收端复现边界；请求测试使用独立 PostgreSQL。

**Non-Goals**

- 不将当前埋点枚举扩成应用注册表，不引入租户级数据库角色、跨应用账号或分布式网关配额。
- 不实现刷新、全端退出、凭据热更新、应用管理接口、身份删除或其他后续业务。

## Decisions

### 应用键、内部 UUID 和微信 AppID 分离

在 Loco 的 `settings.miniapp_sessions.apps` 配置列表登记 `key`、`id`（非 nil UUID）、`wechat_app_id`（非空字符串）、`secret_env`（环境变量名）和 `enabled`（布尔）。默认不登记应用，运行探针及离线 OpenAPI 导出不依赖微信凭据。配置显式分配的 UUID 为持久化身份：同一登记在重启、空库重建、不同副本中得到同一 UUID，无需新增 UUID 派生依赖，也不受自动增长主键或登记顺序影响。

启动时校验应用键及三者唯一性，对登记的应用（含停用项）在数据库建立或核对不可重绑的 `(id, key, wechat_app_id)`。绑定按事务核对；冲突令启动失败，不通过 upsert 更新键或 AppID。变更凭据只换秘密；换微信 AppID 则登记新的三元组。移出配置或停用不会改写持久化绑定。所有副本须使用同一登记，由部署协调重启；停用阻止新请求认证，不批量撤销已有令牌。重新启用时，原先未过期且未撤销的令牌重新可用。

启用项在启动时由注入的秘密读取器按 `secret_env` 读取环境变量，必须为非空、非纯空白；拒绝明文秘密配置。停用项允许没有该环境变量。凭据不存 PG，不在启动错误或配置 dump 中输出秘密值。在 Loco `Hooks::before_run` 中（数据库迁移之后、HTTP 路由开始服务之前）校验登记、核对持久化绑定并将注册表及依赖放入 `AppContext::shared_store`。不在早于自动迁移、且数据库 CLI 也会调用的 `after_context` 中访问新表或解析秘密。平台只解析路径，从服务端快照取得 `AppId` 和对应微信凭据。应用键是公开路由参数，不是授权证明。沿用现有 Precision Speed 埋点类型，两个测试应用不需要修改它。

### 并行接缝与文件归属

下列签名描述可供后续批次调用的语义，不要求文件内类型名逐字一致。并行批次各自从本规格提交开始，验收时不得依赖另一个批次的文件、类型或依赖变更。

| 批次 | 独占模块 | 与后续整合批次的接口 |
| --- | --- | --- |
| 2：应用归属与持久化 | `src/platform/applications/mod.rs` 及其子模块；`migration/src/`（含 `lib.rs` 注册）；`src/models/`（含模型注册及生成实体）；`tests/models/` | `AppId`（显式配置 UUID）及无秘密的应用绑定校验、`ensure_bindings(db, &[Binding]) -> Result<()>`；`issue(db, app_id, open_id: &str, digest: [u8; 32]) -> Result<IssuedSession>` 返回用户 UUID 与到期时间；`find_active(db, app_id, digest) -> Result<Option<UserId>>`；`revoke_active(db, app_id, digest) -> Result<bool>`；`purge_inactive(db, limit) -> Result<删除数>`。不接受微信类型、明文令牌、HTTP DTO 或上游错误。 |
| 3：微信适配与依赖 | `src/integrations/wechat/mod.rs` 及其子模块（适配单测同目录）；共享 `Cargo.toml`、`Cargo.lock` | `WechatCredentials` 持有配置 AppID 及秘密，`exchange(&credentials, code: &str) -> Result<CodeSession, ExchangeError>` 为可注入的异步接口。成功类型 `CodeSession` 只有经过验证的 OpenID；错误类型为 `InvalidCode`、`Blocked`、`Throttled`、`Busy`、`Timeout`、`Transport`、`Malformed`、`UnexpectedUpstream`，不给调用者原始响应或带查询参数的底层错误。提供可注入的秘密读取器；生产实现读进程环境。不得引用平台应用 ID、模型、路由或 Loco 上下文。 |

批次 2 直接使用已有 SeaORM PostgreSQL 和迁移栈，UUID 和时间可用 SeaORM prelude，数据库默认 UUID 可用现有 PostgreSQL 的 `gen_random_uuid()`，并发集成测试用现有 Tokio，不改任何 Cargo 清单或锁。批次 3 独占清单和锁的变更（包括后续需要的依赖预置）：兼容的当前稳定 HTTPS 客户端（例如 Reqwest + Rustls）；将锁中已有的 `getrandom`、`sha2`、`base64` 按需列为直接依赖，供批次 4 生成并摘要令牌；在同一批次锁定兼容的 OpenTelemetry SDK、OTLP 导出、`tracing-opentelemetry` 与运行时需要的 `tracing-subscriber`，供批次 5 接入。若某组合需要额外特性或调整已锁版本，由同一批次一次更新并记录兼容原因。批次 4、5 不并行修改共享清单或锁。

### 数据库强制应用归属，服务持有凭据原文

持久化应用表保存三元组（不保存秘密或运行态启用标记）。身份表的应用 ID 外键和 `(app_id, open_id)` 唯一约束均不可空，OpenID 按原始文本精确区分；用户使用服务端生成的 UUID。会话表保存 `app_id`、`user_id`、32 字节 SHA-256 摘要、签发/到期时间和可空撤销时间，以 `(app_id, user_id)` 复合外键约束身份归属。身份表提供相应的复合唯一键；会话按应用和摘要唯一查找，建立清理到期与撤销行所需索引。

平台在兑换成功后，用 OS CSPRNG 生成 32 字节，编码为无填充 base64url 的 43 字符 token；按返回给客户端的 ASCII 字节求 SHA-256，再交给持久化接口。令牌冲突或随机源失败不返回令牌。与 JWT 相比，不透明令牌不暴露主体声明，数据库查询自然覆盖过期、注销和跨应用拒绝。

数据库用同一事务按 `(app_id, open_id)` 冲突安全地取得或创建身份，再写入会话；不用无锁的先查后插，也不在事务内等待微信。用数据库时间统一签发及验证，使用 `timestamptz` 保存时间点，以 168 小时而非日历 7 天计算到期。读取和条件撤销必须同时验证应用、摘要、`expires_at > now` 和未撤销。撤销以一次条件更新完成，查询不会延长会话；撤销提交后开始的认证必须失败。应用层对查不到的会话返回统一 401，对数据库错误返回通用 500，不把存储故障当鉴权失败。注入已知失败验证事务回滚；若总超时或网络中断发生在提交边界，不承诺能确定数据库提交结果，也不再次兑换原始码。

清理模型每批按撤销状态或到期条件删除有限记录；路由整合批次提供 Loco 运维清理任务，默认单次最多 1000 条，并可重复执行，首期不要求独立调度服务或自动清理。无需等待清理即可拒绝失效令牌；清理不删除身份及应用、不撤销有效会话。时效和批次测试直接布置到期/撤销记录，无需真实等待七天。

### 微信兑换只读已验证的身份，预算和配额由各自边界承担

生产适配固定 HTTPS `GET https://api.weixin.qq.com/sns/jscode2session`，由 HTTP 客户端编码 `appid`、`secret`、`js_code`、`grant_type=authorization_code`。禁用重定向及 HTTP 客户端的自动重试（包括协议层默认重试），避免把秘密发往其他地址或再次提交一次性码。复用客户端连接；兑换预算覆盖连接、读完受限响应体及解析。默认兑换 2000 ms；`settings.miniapp_sessions.wechat_timeout_ms` 可调整，必须为正且小于启用的 Loco `timeout_request`，配置非法则启动失败。慢速读取请求体等前置操作可能先耗尽总预算，此时以外层 408 为准，不自动重放。

响应优先按 HTTP 状态分类：429 对应 `Throttled`，其他 5xx 对应 `Busy`，其他非 2xx 对应 `UnexpectedUpstream`。对于 2xx，解析有界 JSON（上限 64 KiB），按 [微信 code2Session 文档](https://developers.weixin.qq.com/miniprogram/dev/server/API/user-login/api_code2session.html) 将非零 `errcode` 的 `40029` 归为无效码（包括微信以该错误表示的一次性码重放），`40226`、`45011`、`-1` 分别归为 `Blocked`、`Throttled`、`Busy`；未识别的非零值归为 `UnexpectedUpstream`。缺失或整数 0 的 `errcode` 才能进入成功分支，要求 `openid` 和 `session_key` 都是非空字符串且不含空白或控制字符。成功构造时仅返回 OpenID；不读取 UnionID 来决定用户。JSON 无效、响应超限或已用字段类型错误归 `Malformed`。测试可从测试进程内为实现构造本地 HTTP 替身端点，并验证真实请求编码；路由测试可在构造上下文时注入同一交换接口的实现。生产不读可配置上游 URL，HTTP 请求不能切换实现或密钥源。

平台先解析启用应用、校验媒体类型和请求体，再以内部应用 ID 做进程内自然分钟计数、以进程共享非等待许可限制在途调用；只有两项均通过才计数和调用微信，同时触顶时返回分钟配额的 `Retry-After`。许可在完成、失败或取消时释放，不覆盖 PostgreSQL 写入。额度状态只按当前登记的应用分配，分钟滚动不累积历史状态。外层既有超时与限体中间件照常工作；不读取 `X-Forwarded-For` 等头来区分额度。没有缓存登录码或跨副本配额；重放由微信验证，所有被放行的尝试都消耗本地额度。总请求超时后的会话签发结果可能不确定，客户端获取新码再登录。

### 路由、协议头和链路追踪

批次 4 在 `src/controllers/platform/` 注册三个 Loco 入口；`src/platform/auth/` 负责组合应用快照、配额、令牌和持久化，`src/dtos/` 定义线协议。批次 4 还拥有 `src/app.rs` 和相关模块注册点、`config/`、清理管理任务、`src/middleware/` 的 HTTP 行为、请求测试及 `src/openapi.rs`、`docs/api/openapi.json`。复用 `ApiError`；公开 4xx 使用现有显式响应，归一化补足 502 → `bad_gateway`、504 → `gateway_timeout`（503 已有），继续剔除所有 5xx 的内部正文。对三个匹配操作在外层响应边界施加 `no-store`，覆盖提前由中间件返回的 408/413；保留请求 ID、挑战头和重试头。OpenAPI 只在查询和撤销声明 HTTP Bearer，不声称为 JWT，且记录框架实际执行的请求 schema 和公开错误。OpenAPI 为登录对象声明必填 `code` 与 `additionalProperties: false`，在描述中说明 UTF-8 字节限制（JSON Schema `maxLength` 不是字节数）。

批次 5 串行接入 `src/telemetry/`、`src/app.rs` 日志初始化、`src/middleware/access_log.rs`、数据库与微信适配的观测点、环境配置、架构文档及追踪测试。不替换已有结构化请求日志格式，只扩充关联字段；公开请求创建新 trace，向微信不发送追踪上下文。微信子 span 使用固定操作名和类别，PG 子 span 记录逻辑操作（例如登录事务）及结果，不记录 SQL 绑定值和用户标识。抑制底层 HTTP / SQL 日志中可能包含敏感字段的记录，包括底层错误链、请求 URL 和数据库调试日志。使用有界异步 OTLP 批量导出，Collector 故障时允许丢弃 span；本地日志不依赖导出。在受控接收端完成追踪和降级验收，不配置任何生产 Collector 或网关服务。

## Risks / Trade-offs

- 进程内额度在重启时清空，多副本容量按副本放大，不能代表微信账户剩余配额；微信限流单独分类，首期不承诺全局、按用户或按 IP 公平性。
- 明文令牌只返回一次；数据库提交后响应丢失会留下至多存活到过期的不可恢复会话。客户端用新码再次登录，重复登录不会创建重复身份。
- 未统一更新所有副本配置时，停用和密钥轮换并非瞬时生效。协调发布配置；不静默迁移旧 UUID、应用键或 AppID。
- 本地替身验证契约和应用隔离，不证明微信真实额度、通信域名或业务配置。真机联调单独安排测试 AppID、秘密和 HTTPS 域名。

## Migration Plan

1. 在隔离 PostgreSQL 空库运行增量迁移；脚手架当前无业务表，已有诊断探针不变。确认 OpenAPI 导出无需运行应用。
2. 随版本部署有一致应用绑定的配置，启用项通过秘密渠道注入环境变量，使用现有迁移流程核对绑定后才接流量。需要撤下入口时统一停用或回退应用版本；保留新增表，不在有数据的环境执行破坏性的迁移回退。
3. 以两个合成应用和受控依赖记录通过的本地候选提交，再按授权条件单独执行真机联调。
