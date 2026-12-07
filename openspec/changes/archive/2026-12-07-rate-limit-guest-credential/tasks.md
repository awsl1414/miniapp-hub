# Tasks

## 1. 接线限流

- [x] 1.1 `QuotaWindow` 所在模块由 `public_read` 改名为 `quota`：它现在同时服务签发（写入口），旧名字会误导后续维护者。同步 `candidates`、`public_egress` 两个引用点。
- [x] 1.2 `Results` 持有按应用的配额窗（`Mutex<HashMap<AppId, QuotaWindow>>`），新增 `admit_issue`：键只来自已解析的应用绑定，表长受绑定数约束。
- [x] 1.3 配额取值 60/分钟/应用，写成代码常量 `ISSUE_PER_MINUTE`，不新增配置项。依据见 `design.md`。
- [x] 1.4 签发入口在写库前取配额：校验（动作头 `422`）→ 应用解析（`404`）→ 配额（`429`）→ 落库。命中复用 `limited()`，把它提升为 crate 可见。
- [x] 1.5 `Results::new` 由 `const fn` 改为 `fn`：配额窗需要运行时构造。

## 2. 契约与生成物

- [x] 2.1 确认 `docs/api/openapi.json` 无需改动：签发的 `429` 与 `Retry-After` 早已由 `src/openapi.rs` 的 issuance 分支声明，本次只是让实现兑现它。`cargo api-docs --check` 通过即证明无差异。
- [x] 2.2 核对响应形状与小程序 `src/platform/hub/guest-credential.ts` 一致：`429` → `rate-limited`；`Retry-After` 只接受 `/^[1-9]\d*$/` 的整秒数，HTTP 日期形式会被当成没有提示并退回 `GUEST_RETRY_FALLBACK_MS = 60_000`。`limited()` 输出向上取整的剩余秒数，至少 1。
- [x] 2.3 更新 `docs/wiki/precision-speed.md` 的[成绩与榜单接口](../../../docs/wiki/precision-speed.md#成绩与榜单接口)与 `docs/api/README.md`：写明签发按应用限流、`429` 形状，以及已持有令牌的路径不受影响。

## 3. 测试

- [x] 3.1 `tests/precision_speed_results_http.rs` 新增 `guest_credential_issuance_is_rate_limited_per_app`：前 60 次全部 `201`，第 61 次 `429` + `Retry-After` 为 1–60 的整秒数 + 正文 `too_many_requests`/`details: null`；同时断言已持有令牌仍能保存与读取、动作头仍回 `422`、另一应用仍 `201`。
- [x] 3.2 既有用例不受影响：`QuotaWindow` 是进程内状态，每个用例自建 `AppContext`（各自一份 `Results`），配额互不可见。整套 `--test precision_speed_results_http` 通过。
- [x] 3.3 Bruno 新增夹具套件 `results`（`examples/bruno_precision_speed_results.rs` + `tests/bruno/miniapps/precision-speed/results/`）：夹具先用满 A 应用名额，用例断言 `429` 形状与另一应用仍 `201`。注册进 `tests/bruno/run.py` 并同步 `tests/bruno/README.md` 的计数表。

## 4. 验证

- [x] 4.1 `cargo fmt --all -- --check`。
- [x] 4.2 `cargo clippy --workspace --all-targets --locked -- -D warnings`。
- [x] 4.3 `cargo test --workspace --locked`：除 `tests/precision_speed_publication_snapshot.rs::fail_closed_without_current_qualified_evidence` 外全通过。该用例在基线 `7f59c2c` 上同样失败（暂存本次改动后复现，`mode=old-health` 时投影仍返回 `Some`），与本次改动无关，未在本次修。
- [x] 4.4 `cargo api-docs --check`。
- [x] 4.5 `python3 tests/bruno/run.py results`。

## 5. 未做（有意）

- [ ] 5.1 不把 `GUEST_CREDENTIALS_PATH` 登记进 `ROUTE_POLICIES`：那会给签发响应加上 `no-store` 与强制 `x-request-id`，是另一个客户端可观察变更，与限流无关。
- [ ] 5.2 不引入共享计数（Redis）：配额保持进程内，多副本时天花板按副本数放大，与既有 `candidates`、`public_egress` 一致。
- [ ] 5.3 小程序仓无改动：客户端 `429` 分支已存在，本次只兑现服务端契约。
