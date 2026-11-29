# 本人资料与隐私回归

先通过 P1 实施专库入口运行 `cargo run --locked --example bruno_profile_privacy`。入口只接受专库，独占一个随机 schema，监听 `127.0.0.1`，并在收到 Ctrl-C 后清理本轮 schema。它使用真实路由和 PostgreSQL，只替换微信登录与文字审核。每次完整运行从合成登录开始，不复用会话或已写入的资料。

从 `tests/bruno/` 运行，使用入口打印的回环地址：

```sh
mkdir -p ../../target/bruno
bru run platform/profile_privacy --env local --env-var baseUrl=http://127.0.0.1:PORT \
  --noproxy --bail --reporter-json ../../target/bruno/profile_privacy.json \
  --reporter-skip-all-headers --reporter-skip-body
```

集合覆盖当前声明、默认关闭、跨应用 Bearer 拒绝、旧版同意、审核及保存、撤回后的清空、显式确认擦除和旧会话继续有效。两请求竞争、审核在途撤回或擦除及登记失败回滚由 `miniapp_profile_privacy_p1` 在独立 PostgreSQL schema 中验证。
