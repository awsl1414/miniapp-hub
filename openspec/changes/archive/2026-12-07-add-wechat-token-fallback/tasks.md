# Tasks

## 1. 凭证回退

- [x] 1.1 新增普通端点客户端 `GET /cgi-bin/token`，复用 https-only、`no_proxy`、不重定向、不重试、限体与超时。
- [x] 1.2 普通端点解析 `access_token` / `expires_in`，错误码映射到现有 `TokenError`。
- [x] 1.3 稳定端点明确拒绝配置、未知上游或畸形响应时，同一轮回退普通端点；限流、日配额、超时、传输失败不回退。
- [x] 1.4 按应用记住已确认不可用的稳定端点，后续刷新直接走普通端点。
- [x] 1.5 两种凭证共用缓存、拒绝反馈、提前刷新、安全余量与失效处理。

## 2. 域名同步

- [x] 2.1 `precision_speed_domain_sync` 不再把 `stable_token` 声明等同于必须走稳定端点；`NoToken` 只在没有凭证缓存或两种方式都取不到凭证时返回。
- [x] 2.2 保留失败不写、既有证据不覆盖的语义。

## 3. 验证

- [x] 3.1 受控替身覆盖稳定端点成功、稳定端点 `40125` → 普通端点成功、两者都失败、普通凭证过期刷新与瞬时失败不换端点。
- [x] 3.2 回环用例覆盖稳定端点被拒后回退普通端点并推进 domains 发布事实。
- [x] 3.3 `cargo fmt --check`、`cargo clippy -D warnings`、`cargo api-docs --check`、`cargo test --lib`。
- [x] 3.4 真实环境验证：开发库 + 真实 AppID 运行 `precision_speed_domain_sync`，核对 `domains=applied`。
- [ ] 3.5 真实 AppID 的稳定端点可用性在生产环境复核；本任务只证明普通端点回退路径，不保证生产端点组合一致。
