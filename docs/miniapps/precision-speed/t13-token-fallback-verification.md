# T13：微信凭证稳定端点不可用时回退普通端点

工作树 `t13-token-fallback`，基线 `dev@7c1c61d`。本页记录 2026-12-02 的根因、回退设计、边界与验证证据。除“真实环境验证”一节对真实微信端点发请求外，其余用例只连接本机回环微信替身与独享 PostgreSQL，不伪造任何真实 AppID 的域名配置。

## 一、根因

本机开发库 + 真实微信 AppID `wx4019422773c0513e` 的实测：

```
GET  https://api.weixin.qq.com/cgi-bin/token?grant_type=client_credential&appid=wx4019422773c0513e&secret=<...>
     → 200 {"access_token":"110_...","expires_in":7200}
POST https://api.weixin.qq.com/cgi-bin/stable_token  (同一 appid+secret)
     → {"errcode":40125,"errmsg":"invalid appsecret"}
```

同一 AppSecret 在普通端点成功，说明不是秘密错误；该 AppID 不支持稳定端点。此前凭证缓存只实现稳定端点，`precision_speed_domain_sync` 因此把应用判成 `no_token`（`if !app.stable_token_enabled() { return NoToken }` 与稳定端点失败即 `NoToken`），双栏读取无法推进。最早的失效约束在凭证刷新路径，不是域名同步任务。

真实 `POST /wxa/getwxadevinfo {"action":"getserverdomain"}` 用普通端点取得的凭证调用成功，返回 `requestdomain` 11 条、`wsrequestdomain` 10 条（`wss://node-*.speedtest.cn:51090`）。

## 二、回退设计

| 稳定端点失败 | 是否换普通端点 | 理由 |
| --- | --- | --- |
| `Configuration`（含 `40125`） | 是 | 端点/主体组合不成立，另一端点可能可用 |
| `UnexpectedUpstream` / `Malformed` | 是 | 稳定端点协议不成立，普通端点形状不同 |
| `Throttled` / `DailyQuota` / `Busy` / `Timeout` / `Transport` | 否 | 同一主机的共同条件，换端点只放大请求量 |

- **同轮一次**：回退在同一轮刷新内进行，两端点各至多一次，共享原有刷新预算与并发上限。
- **按应用记忆**：某应用确认稳定端点不可用后，进程内固定使用普通端点，后续刷新不再打必然失败的请求；进程重启后重新从稳定端点探测一次。
- **共用缓存**：普通端点与稳定端点共用同一 `Slot` 的拒绝指纹、隔离上限、提前刷新、安全余量与 `token_for_request` 校验。
- **安全不变**：`integrations/wechat/http.rs` 的 https-only、`no_proxy`、不重定向、不重试、限文件与有界超时；普通端点的 secret 只进固定端点查询串。
- **普通端点错误码**：`access_token` 非空且无空白/控制字符、`expires_in` 为正整数才接受；`40001/40002/40013/40125/41002/41004` → `Configuration`，`-1` → `Busy`，`45009` → `DailyQuota`，`45011` → `Throttled`，其余 → `UnexpectedUpstream`。

`EnabledApp::stable_token_enabled()` 仍是 `wechat.stable_token` 声明门，文本审核、图片审核、手机号等能力不变；域名读取不再以该声明为前置，`NoToken` 只在没有凭证缓存（应用未声明 `wechat.stable_token`）或两种方式都取不到凭证时返回。

## 三、代码位置

| 项 | 位置 |
| --- | --- |
| 普通端点客户端与共享解码 | `src/integrations/wechat/access_token/transport.rs` |
| 回退判定、端点记忆、刷新 | `src/integrations/wechat/access_token.rs` |
| 域名同步门 | `src/miniapps/precision_speed/catalog/domain_sync.rs` |
| 单元与回环用例 | `src/integrations/wechat/access_token/tests.rs`、`src/miniapps/precision_speed/catalog/domain_sync_tests.rs` |
| 规格变更 | `openspec/changes/add-wechat-token-fallback/` |

## 四、验证

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo api-docs --check
TEST_DATABASE_URL=... cargo test --lib --locked -- --test-threads=1
```

三项静态检查通过；`cargo api-docs --check` 输出「docs/api/openapi.json 已同步」「docs/api/openapi-service.json 已同步」，本任务不改 HTTP 契约。`cargo test --lib` 为 `353 passed; 0 failed; 7 ignored`。

新增受控用例：

- `stable_endpoint_success_never_touches_the_plain_endpoint`：稳定端点成功时不请求普通端点。
- `stable_configuration_rejection_falls_back_to_plain_and_stays_there`：`40125` 后同轮换普通端点；到期刷新直接走普通端点。
- `both_endpoints_failing_surfaces_the_plain_error_and_recovers`：两端点都失败时报普通端点错误，退避后仍从普通端点恢复。
- `transient_stable_failure_does_not_switch_away_from_the_stable_endpoint`：`429` 不换端点，下一轮仍用稳定端点。
- `transient_plain_failure_does_not_pin_the_app_to_the_plain_endpoint`：稳定端点未知上游回退后普通端点瞬时失败，下一轮仍先试稳定端点；只有 `Configuration` 才长期切换。
- `stable_token_never_follows_a_redirect_and_lease_debug_is_redacted`：重定向按未知上游处理并回退普通端点，租约 Debug 不含凭证。
- `stable_rejection_falls_back_to_plain_token_and_publishes_domains`：回环替身下稳定端点被拒、普通端点成功，读取双栏并推进 domains 发布事实。

## 五、真实环境验证

用开发库与真实 AppID 依次运行采集、桥接与双域同步（`config/development.local.yaml` 只存在于主仓且不入 Git；本次在工作树临时放置同一份后移除）：

```sh
cargo loco --environment development task precision_speed_web_job
# classification=complete fault=- generation=5 reported=28 accepted=15 duplicates=13 probed=15 handshake_ok=11
cargo loco --environment development task precision_speed_catalog_bridge
# app=precision-speed bridged=applied generation=5 members=15
cargo loco --environment development task precision_speed_domain_sync
# app=precision-speed domains=applied generation=1
cargo loco --environment development task precision_speed_domain_sync
# app=precision-speed domains=applied generation=2
```

`domains=applied` 而非 `no_token` 证明回退生效；`precision_speed_domain_missing` 中 `requestdomain` / `wsrequestdomain` 各 5 条，与真实双栏对账一致。

**本次对真实端点发请求的说明**：验收期间 `POST /cgi-bin/stable_token` 对真实 AppID 返回 200，与编排者实测的 `40125` 不同；回退由受控替身用例证明，真实环境的端点组合可能随主体或时间变化。生产仍应实测目标 AppID 的两条端点，不把回环结果当作端点可用性证明。

## 六、未完成项与边界

- 真实 AppID 的稳定端点可用性需在生产环境复核；本任务只保证两条路径都可用的代码行为。
- 代管 AppID（权限集 18、`authorizer_access_token`）仍不支持。
- 调度默认 `run_on_start: false`，本次为手动触发，不声称已接入定时。
