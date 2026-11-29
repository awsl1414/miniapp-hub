# 本人资料与隐私回归

从仓库根目录运行 `python3 tests/bruno/run.py privacy`，数据库与报告说明见 [Bruno 接口测试](../../README.md)。套件使用真实路由和 PostgreSQL，微信登录与文字审核由合成夹具替代。每次从合成登录开始，不复用会话或已写入的资料。

集合覆盖当前声明、默认关闭、跨应用 Bearer 拒绝、旧版同意、审核及保存、撤回后的清空、显式确认擦除和旧会话继续有效。两请求竞争、审核在途撤回或擦除及登记失败回滚由 `miniapp_profile_privacy_p1` 在独立 PostgreSQL schema 中验证。
