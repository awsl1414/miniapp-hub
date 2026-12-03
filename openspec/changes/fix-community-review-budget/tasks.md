# Tasks

## 1. 取证与修复

- [x] 1.1 在可复现环境取证：回环实例把每次失败记成 `wechat.msg_sec_check.post_or_topic outcome=timeout`，无 errcode；同内容在凭证已缓存时正常发布。
- [x] 1.2 实测链路耗时：稳定凭证 254–285 毫秒、判定 326–479 毫秒（15 次采样）、冷路径合计 721–791 毫秒。
- [x] 1.3 把审核预算表达为社区模块的具名常量 `REVIEW_BUDGET = 2000ms`，启动装配引用该常量。

## 2. 回归

- [x] 2.1 新增「慢但成功」的审核样本，等于冷链路耗时；断言提交发布。
- [x] 2.2 确认该用例在 700 毫秒预算下失败（返回 `review_unavailable`）、在 2000 毫秒下通过。
- [x] 2.3 冷启动实例（凭证缓存为空）用真实微信接口验证首个提交发布。

## 3. 文档与门禁

- [x] 3.1 在 `docs/wiki/content.md` 的文本内容安全一节写明预算覆盖的范围、失败判断与恢复方式。
- [x] 3.2 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo api-docs --check`、`cargo test --workspace --locked`。
