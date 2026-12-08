# R5 验证与交接

基线为已签收的 `dev@422f8e1d12a7506b186255c3f51919dbdc8f607a`，含 R2 会话写入栅栏、Redis 和节点目录同步。仅移植 `2c67ad8..9c8a39f` 的准备增量，在现有控制器直接匹配 `DispatchOutcome`，删除旧的 `Option` 投影；未修改运行态、设置、迁移、公开 API 或 CLI 测试。`ProgramApps::prepare` 仍先于 `Callbacks::prepare`，运行态仍只在登记事务确认后发布。

## Verification

| 实跑项目 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check`、`git diff --check` | 通过 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 通过 |
| `cargo api-docs --check` | 同步，OpenAPI 无差异 |
| `cargo test --workspace --locked` | 181 通过、0 失败、7 默认忽略；其中 Redis 5 项另跑并全过，其余为父测试驱动的 A1 子进程入口及需固定上游构件的 XDB 用例 |
| `cargo test --locked --test wechat_foundation_a2 --test miniapp_customer_service_k1` | A2 6/6、K1 7/7 |
| `cargo test --locked --test platform_runtime_cli real_start_validates_settings_and_commits_bindings_and_notices_together -- --exact` | 1/1；走普通 Loco `start`，不替换 K1 消费者 |
| `python3 tests/bruno/run.py callback`（Bruno CLI 4.4.0） | 原集合 5/5，请求和测试各 5 通过，无失败、跳过或遗漏；使用合成消费者，不是 K1 持久层验收 |
| `openspec validate --all --strict` | 归档前 15/15，归档后 14/14 |

- 普通 CLI 启动拒绝缺失回调秘密或无消费者的配置，拒绝时登记计数不变。启用 K1 后从唯一回调入口合成 GET 回显，POST 首次和等价重送均返回 `success`，每次 ACK 后新连接只见一条收件。
- A2 受控启动给两应用登记同一事件，只给其中一个应用登记第二类消费者及明确忽略。确认应用和事件键均须匹配；只忽略不写库，未知拒绝；孤立登记、仅忽略和消费者／忽略重叠拒绝启动。应用绑定、格式、限体、超时和日志脱敏用原安全路径验证。
- A2 数据库加锁时无提前 ACK 或可见回执；提交后并发等价重送只推进一次，冲突拒绝且不替换。A2 和 K1 均以延迟约束制造确定的提交失败，返回空 503 且无新增收件，解除后才能确认。A2 断言精确状态、`Cache-Control: no-store`、成功媒体类型及正文原字节；K1 另实跑非文本、跨应用和冲突拒绝。
- Redis 8.6.3 使用临时回环实例：库内 4/4（认证、ACL、恢复及独立 CA 的 TLS 验证），原生 CLI 1/1（鉴权失败先于登记、默认用户鉴权、关闭状态）。回调测试不以 Redis 为依赖；未连接共享 Redis、共享 PostgreSQL 或真实微信，不验证生产网关、部署或真实推送归属。

证据保存在本工位 `target/r5-evidence/`（各检查退出码、日志和 `cleanup.log`）、`target/bruno/callback-summary.json`（脱敏计数）。两轮均使用新建且仅监听回环的 PostgreSQL 17 R0 专库，分别确认 `verify_` schema 残留为 0 后停止实例、删除一次性目录；第二轮的 Redis TLS 临时材料一并移除，无试验 Redis 进程残留。未复用其他工位数据库。

## Integration

M1 在现有启动候选登记 `("event", Some("wxa_media_check"))`；S2 分别登记 `("event", Some("subscribe_msg_popup_event"))`、`("event", Some("subscribe_msg_change_event"))`、`("event", Some("subscribe_msg_sent_event"))`。传入已启用绑定的 `AppId` 和各自 `CallbackConsumer`；适配器从 `VerifiedCallback<AppId>` 解码领域值，只有确认已提交或持久等价才返回相应 `CallbackOutcome`。这些键仅为后续交接，当前生产都没有登记；新增装配点须与运行态所有者协调。重复键不能注册第二消费者；需多个领域协作时由唯一接收方定义持久交接。不启用、不合并、不推送。
