# 微信凭证、回调与客服

[返回功能索引](README.md)

## 微信稳定凭证

给后端能力集成者：登录用应用配置的码兑换，普通稳定令牌（A1）供可信服务端操作使用，例如[文本内容安全](content.md#文本内容安全)，没有客户端领票 API。默认不启用；对已登记的启用应用在 `settings.platform.apps[].wechat` 设 `stable_token: true`，并通过该应用的 `secret_env` 从进程环境读秘密。不要把客户端传来的 AppID、OpenID、令牌或另一个应用的租约当可信主体。

先准备 [R0 专库](local.md#postgresql-与隔离验证)，再运行：

```sh
cargo test --locked --lib integrations::wechat::access_token::tests
```

该组用受控依赖验证令牌同应用共享刷新、应用隔离、晚到拒票及未知结果不自动补发。生产须另核微信资格、额度和单进程缓存的部署预算。失败时对照同应用绑定、引用和额度，不切其他应用的凭证；换秘密后重启，先关闭依赖它的能力才可关闭稳定令牌。[底座规格](../../openspec/specs/wechat-openapi-foundation/spec.md) · [令牌测试](../../src/integrations/wechat/access_token/tests.rs)

## 安全回调

供接入负责人校验握手和消费结果。标准入口唯一：`GET/POST /webhooks/wechat/apps/{app}`。默认无绑定。配置对应应用的 `wechat.callback.token_env` 和 `encoding_aes_key_env`，分别注入独立秘密；该应用必须有持久消费者，标准启动目前为程序客服文本。详见[配置样例](../platform-configuration.md)。不能只配握手就当业务接通，不能用 API Bearer；响应为回调协议的纯文本或空错误体。

1. 在 [R0 专库](local.md#postgresql-与隔离验证)运行 `python3 tests/bruno/run.py callback`，用夹具的合成签名复现有效 GET 回显、无效签名拒绝、POST 持久确认与重复确认。
2. 需要验证标准装配与实际 K1 消费时，运行[应用登记页的原生 CLI 用例](applications.md#应用登记)；它把已验文本送到客服收件，不用 Bruno 替身冒充 K1。
3. 生产须另签微信安全 JSON 模式、应用归属、入口 TLS、转发与超时预算，以及原生转发需求。未签保持关闭；不能用普通成功确认冒充原生转发。停用先协调微信侧流量和在途交付，再取消同应用的消费能力和回调块并重启，不删除已存记录。

| 现象 | 检查 |
| --- | --- |
| 404、403 | 先查应用启用与回调绑定，再查签名、时间和同应用归属；不记录原始签名、密钥或消息。 |
| 400、413 | 查格式、收件冲突或大小限制；不替换原已持久的消息。 |
| POST 空 503 | 查应用内精确事件登记与数据库；未登记或提交未确认不会成功 ACK。保持微信侧原投递语义，不自己拼一条新消息。 |
| `success` 但未见文本 | 区分已登记消费者的持久/等价确认和明确忽略。GET 仅回显，不写收件。 |

[R5 回调实跑与证据](../../openspec/changes/archive/2026-11-30-prepare-wechat-callback-dispatch/verification.md#verification) · [回调规格](../../openspec/specs/wechat-openapi-foundation/spec.md)

## 客服收件与维护

服务接入者通过上述唯一回调收同应用的程序客服文本。在同一应用打开 `capabilities.customer_service_inbox` 并配置安全回调；默认关闭。验签后仅支持规定的程序文本，精确 MsgId 重送不会新增收件；图片、卡片、进入会话不算文本收件或回复资格。没有客服专用 HTTP，也没有自助查询/回复台。

```sh
cargo test --locked --test miniapp_customer_service_k1
```

在 R0 专库运行上例，验证收件、冲突与到期，以及合成可信作业的读取和清理。`miniapp_customer_service_inbox` 虽列在任务清单，`read`、`clean` 必须各有受信单次绑定；普通 CLI 拒绝，不能靠环境变量、猜参数或调度赋权。到期文本不交付，维护驱动及停收后持续清理需要另签。遇到拒绝先确认绑定范围和期限，不能从数据库导出正文补流程；停收沿用回调页的停用流程。详见[K1 规格](../../openspec/specs/miniapp-customer-service/spec.md)、[夹具](../../tests/fixtures/miniapp_customer_service_k1/)和[客服回复状态](status.md#客服回复反馈与订阅消息)。
