# T9：微信 getDomainInfo 双栏读取与发布事实接入

工作树 `t9-domain-sync`，基线 `dev@d480e4b`。本页记录 2026-12-02 的交付范围、接口契约依据、失败语义和自测证据。全部用例只连接本机回环微信替身与独享 PostgreSQL，**没有访问公网，也没有伪造任何真实 AppID 的域名配置**。

## 一、交付范围

| 项 | 位置 |
| --- | --- |
| 微信只读客户端 | `src/integrations/wechat/domain_info.rs` |
| 双栏同步与写入模块 | `src/miniapps/precision_speed/catalog/domain_sync.rs` |
| 任务入口 | `src/tasks/precision_speed_domain_sync.rs`（任务名 `precision_speed_domain_sync`） |
| 注册 | `src/app.rs` `register_tasks` |
| 调度 | `config/scheduler.yaml`，`run_on_start: false` |
| 发布事实只读辅助 | `publication_facts.rs` `current_catalog`（撤销目录返回 `None`） |
| 单元与环回用例 | `src/miniapps/precision_speed/catalog/domain_sync_tests.rs`、`domain_info.rs` 内置解析用例 |
| 任务注册与调度断言 | `tests/tasks/precision_speed_domain_sync.rs`、`tests/requests/precision_speed_candidates_cli.rs` |

`catalog/mod.rs` 原先对 `DOMAIN_SOURCE` 的 `dead_code` 豁免已移除；写口接入后该常量被生产代码引用。

## 二、接口契约依据

依据微信官方文档《查询域名配置》（`getDomainInfo`，查阅日期 2026-12-02）：

- `POST https://api.weixin.qq.com/wxa/getwxadevinfo?access_token=ACCESS_TOKEN`
- 请求体 `{"action": "getserverdomain"}`；`action` 省略时返回全部域名类型。
- 成功响应字段：`errcode`、`errmsg`、`requestdomain`、`wsrequestdomain`、`uploaddomain`、`downloaddomain`、`udpdomain`、`bizdomain`，均为数组。
- 文档列出的接口错误码为 `40001`（`access_token` 无效或不最新），其余参考通用错误码。
- 适用范围：小程序与小游戏；自有小程序使用自身 `access_token`，第三方代调用使用权限集 18 与 `authorizer_access_token`。本任务只实现自有 AppID 路径。

与调查文档 `wechat-domain-monitoring-research.md` 一致：该接口返回的是公众平台配置，文档未说明其与特定已发布客户端版本的对应关系，因此本任务只把读取结果当作「配置事实」，不推断已发布版本的生效范围。

实现要点：

- 复用 `integrations/wechat/http.rs` 的 https-only、`no_proxy`、`redirect none`、`retry never` 与 `read_bounded`（上限 64 KiB）。
- 严格解析：只接受 JSON 对象；`deny_unknown_fields` 拒绝新增未知字段；成功时两栏都必须存在且为字符串数组，缺栏按畸形处理。
- 错误映射：先只读 `errcode` 归类，`40001/40014/42001` → 凭证被拒（反馈给稳定凭证缓存）；`-1` → 服务繁忙；`45009/45011` → 限流；其余错误码 → 未知上游。错误响应允许带文档未列的字段，避免把凭证被拒误判为畸形。`errcode = 0` 时再做严格结构校验：非对象、未知字段、缺栏、类型不符 → 畸形。HTTP 429/5xx/非 2xx 分别映射为限流/繁忙/未知上游，超时单独归类。
- 请求超时为 4 秒，稳定凭证获取截止为 2 秒；两者都在调用方传入的同一 `Instant` 预算内。

## 三、写入与调度

- 任务对「已启用且显式绑定 `precision-speed`」的应用逐一处理；未登记调度的应用打印 `skipped` 并跳过。
- **没有当前目录发布事实时本轮不写双栏**（`no_catalog`）：组合层 `publish_confirmed_domains` 需要在同一事务里按当前端点事实重建缺失事件，缺少目录就没有对账基准，先写一份孤立双栏只会制造无主证据。
- 有目录时，每次成功读取都推进一代 domains 发布事实：`generation = 当前域名代次 + 1`，`observed_at_ms` 取实际写入时钟，截止为 `now + 30min`（`DOMAIN_TTL_MS`，与采集、桥接同频）。
- 写入路径复用 `publish_confirmed_domains`：同一事务中锁定目录代次、写 domains 批与头、按目录代读取端点事实并重建 `precision_speed_domain_missing`。端点事实为空时不构造缺失事件，双栏本身仍然发布。
- 调度条目 `precision_speed_domain_sync`，cron `0 10,40 * * * *`（每 30 分钟，排在采集 `:00/:30` 及其桥接 `:30` 之后），`run_on_start: false`。不显式启动调度或手动触发时不运行，也不产生外部请求。

## 四、失败语义

| 情形 | 行为 |
| --- | --- |
| 当前无目录发布事实 | `no_catalog`：不外呼、不写双栏 |
| 应用未启用稳定凭证 | `no_token`：不外呼、不写双栏 |
| 稳定凭证获取失败或租约不可用 | `no_token`：不写双栏 |
| 微信返回 `40001` 等拒绝凭证 | `fetch_failed`，同时向稳定凭证缓存反馈该租约；不写双栏 |
| 微信返回限流、繁忙、未知错误码 | `fetch_failed`；不写双栏 |
| 响应畸形（非对象、未知字段、缺栏、类型不符、超限） | `fetch_failed`；不写双栏 |
| 超时或传输失败 | `fetch_failed`；不写双栏 |
| 发布被更新代次或并发写入取代 | `unchanged` / `publication_not_applied`；现有代次不变 |

失败时不写任何域名事实，既有有效 domains 证据保持到自身截止时间后自然过期，读侧随之回到 `503`；不写入空栏、不补默认值、不延长旧证据有效期。凭证被拒反馈只来自端点明确返回的 `40001/40014/42001`，超时与畸形响应不能证明凭证失效。

## 五、自测命令与输出

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo api-docs --check
```

三项均通过；`cargo api-docs --check` 输出「docs/api/openapi.json 已同步」「docs/api/openapi-service.json 已同步」。本任务不修改任何 HTTP 契约，OpenAPI 无字段变化。

```sh
TEST_DATABASE_URL=... cargo test --lib --locked -- --test-threads=1
```

`test result: ok. 343 passed; 0 failed; 7 ignored`。其中双栏同步新增 7 项（另加 `domain_info` 解析归类 1 项）：

- `successful_read_publishes_both_columns`：本机替身依次返回稳定凭证与双栏，写入后读回 `requestdomain` / `wsrequestdomain` 原文（含显式 `:8443`），并断言请求路径、`access_token` 查询参数和 `{"action":"getserverdomain"}` 请求体。
- `consecutive_successes_advance_generation`：连续两轮成功读取推进到第 2 代。
- `rejected_token_is_reported_without_writing_domains`：`40001` 归为凭证拒绝，不写双栏。
- `malformed_response_keeps_previous_domains`：先写一份有效双栏，再返回缺 `wsrequestdomain` 的响应，旧证据保持不变。
- `app_without_stable_token_never_calls_out`：无稳定凭证时不外呼、不写双栏。
- `missing_catalog_skips_without_token_or_network`：无目录时不外呼、不写双栏。
- `loopback_endpoint_rejects_non_loopback_addresses`：回环构造拒绝非回环地址。

`domain_info.rs` 内置解析用例额外覆盖：成功解析、缺任一栏、未知字段、栏类型错误、数组根、`40001/45011/-1` 错误码归类，以及错误响应带未知字段时仍按错误码归类。

```sh
TEST_DATABASE_URL=... cargo test --test mod --locked -- --test-threads=1
```

`test result: ok. 42 passed; 0 failed`。新增 `tasks::precision_speed_domain_sync` 2 项（任务注册、拒绝参数、无绑定应用时空跑不外呼），并更新 `requests::precision_speed_candidates::cli`：任务表与调度列表都包含 `precision_speed_domain_sync`，调度行含 `false`。

```sh
TEST_DATABASE_URL=... cargo test --test precision_speed_domain_missing --locked -- --test-threads=1
TEST_DATABASE_URL=... cargo test --test precision_speed_publication_facts --locked -- --test-threads=1
TEST_DATABASE_URL=... cargo test --test precision_speed_candidate_chain --locked -- --test-threads=1
TEST_DATABASE_URL=... cargo test --test precision_speed_fact_migrations --locked -- --test-threads=1
TEST_DATABASE_URL=... cargo test --test precision_speed_results_http --locked -- --test-threads=1
TEST_DATABASE_URL=... cargo test --test precision_speed_score_b2_migrations --locked -- --test-threads=1
```

分别 `18/16/16/18/5/3` 项通过。`precision_speed_publication_snapshot` 为 `15 passed; 2 failed`，两项失败（`fail_closed_without_current_qualified_evidence`、`old_view_never_joins_new_publication_or_revocation`）在干净基线与 T8 记录中同样复现，与本任务无关。

## 六、真实启用条件

代码路径已就绪，但真实读取仍需同时满足：

1. **目标 AppID 与凭证。** 在部署配置 `settings.platform.apps[]` 中登记该应用，`enabled: true`、`product: precision-speed`，并设 `wechat.stable_token: true`；`secret_env` 指向服务进程环境中该应用的 AppSecret。`getDomainInfo` 只接受该 AppID 自身的 `access_token`，第三方代管 AppID 需要权限集 18 与 `authorizer_access_token`，本任务未实现代调用分支。
2. **目录已就绪。** 先运行 `precision_speed_web_job` 与 `precision_speed_catalog_bridge`，使该应用具备当前代目录与端点事实；否则同步任务会直接 `no_catalog`。
3. **读取权限与配置核对。** 按调查文档由有权限的责任人在公众平台核对目标 AppID 的服务器域名配置，并确认接口实际返回；官方文档未给出该接口的固定读取频率上限，首次启用建议保持每 30 分钟一次并观察错误码（尤其 `45011`）。
4. **手动验证。** 执行 `cargo loco task precision_speed_domain_sync`，核对 stdout 中应用的 `domains=applied generation=N` 与 `precision_speed_fact_heads` 的 `domains` 流；再用 `precision_speed_domain_missing` 的事件与候选接口确认缺失/恢复行为。异常时按第四节失败语义排查。
5. **调度启用。** 调度条目保持 `run_on_start: false`；确认单实例调度与观测后再按需接入定时触发，不在此步骤前开放生产。

未完成项：真实 AppID 的实配读取、代管 AppID 支持、调度实际触发与生产观测；本任务不声称这些已验。
