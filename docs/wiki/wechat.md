# 微信凭证、回调与客服

[返回使用指南](README.md)

## 微信稳定凭证

后端启用[文本审核](content.md#文本内容安全)或[图片异步审核](content.md#图片异步审核)时使用。没有客户端领票 API，也不需要手工复制微信 access token。修改对应环境（本机 `config/development.local.yaml`）的启用应用，在现有 `wechat` 下加 `stable_token: true`，保留 `app_id` 和 `secret_env`；由服务进程读取该应用的 AppSecret。重启后通过使用该凭证的实际业务（例如已同意用途的昵称写入）验证：通过审核的昵称才会成功保存。仅打开开关并通过健康探针不证明能向微信领票。

失败先核对同应用的 AppID、AppSecret、审核资格、额度和网络；不要改用别的应用凭证。换密钥后重启，停用前先关闭需要稳定凭证的能力。没有真实微信授权时，可走[昵称合成演练](privacy.md#本人资料与隐私)检查使用路径；该演练不验证真实领票。[微信开放接口规格](../../openspec/specs/wechat-openapi-foundation/spec.md)

## 安全回调

供负责微信后台配置和收件的人员使用。默认无绑定。标准服务的回调地址为 `GET/POST /webhooks/wechat/apps/{app}`，与会话的 `/api` 路径分开，不使用 Bearer。先登记应用，在该应用的 `wechat` 下加 `callback`。回调必须有至少一个消费者，只登记 `callback`、又关掉客服收件且没有图片审核时，预检直接报「已启用的微信回调应用缺少消费者」；客服收件域 `platform.customer_service` 缺省开，登记回调后会作为文本消费者自动装配，图片审核消费者另见[图片异步审核](content.md#图片异步审核)。以下用程序客服文本举例（与原有 `wechat` 合并）：

```yaml
wechat:
  app_id: wx-example
  secret_env: EXAMPLE_WECHAT_SECRET
  callback:
    token_env: EXAMPLE_CALLBACK_TOKEN
    encoding_aes_key_env: EXAMPLE_CALLBACK_AES
```

位于 `config/development.local.yaml` 的应用条目内，部署则用对应配置。图片审核也使用此入口，按[图片审核配置](content.md#图片异步审核)启用独立事件消费者；图片回执 `success` 只证明持久收件。注入独立的回调 Token 和微信后台对应的 EncodingAESKey（43 字符的密钥，不含末尾填充），每个应用分别设置；只把变量名写入 YAML。重启后，在获准的微信小程序后台选安全 JSON 模式，将服务器地址设为自己的 HTTPS 域名加完整路径，例如 `https://hub.example.invalid/webhooks/wechat/apps/example`，用同一套 Token / EncodingAESKey。保存时微信发 GET；有效签名应返回 `200` 和挑战原文，不产生收件。随后从获准的小程序发送一条客服文本；微信 POST 获 `200` 正文 `success` 才是协议确认。检查接收范围仍需获准的维护渠道；不要记录原始报文。

没有微信账号时，准备[隔离专库](local.md#postgresql-与隔离验证)并执行 `python3 tests/bruno/run.py callback`。运行器带合成签名，发送[完整 GET](../../tests/bruno/platform/wechat_callback/echo-challenge.bru)（`signature`、`echostr`、`timestamp`、`nonce`）、[完整 POST](../../tests/bruno/platform/wechat_callback/ack-receipt.bru)及重复请求，检查 `200`、挑战回显或 `success`，并验证错误签名被拒。请不要把过期的合成签名复制到自己的服务。此演练验证协议，不是实际微信后台或真机验收。

| 结果 | 怎么处理 |
| --- | --- |
| `404` / `403` | 核该应用是否启用和绑定、签名、时间及应用归属；不要记录原始签名或消息。 |
| `400` / `413` | 查报文格式、冲突、限体，不替换已确认的收件。 |
| `503` | 查该应用是否支持所收事件、数据库及请求 ID；提交未确认不会成功 ACK，不手工伪造新消息补投。 |
| `success` 但没看到收件 | 确认是不是明确忽略的事件而非程序文本；GET 成功不代表收件。 |

停用前先协调微信侧流量及在途投递，再写 `platform.customer_service.enabled: false` 停收、移除回调块、重启。既有记录不删除；恢复使用同一应用绑定并重做握手与文本投递。生产先确认微信资格、TLS、超时与原生转发要求；普通确认不会触发原生客服转发。

## 客服收件与维护

用上面的安全回调开始收取该应用的程序客服文本（`platform.customer_service` 缺省开，写 `enabled: false` 才停收）。同 MsgId 重送不会新增一条；图片、卡片、进入会话不算文本收件，也不授予回复资格。没有客服专用查询或回复 HTTP。

`miniapp_customer_service_inbox` 的 `read` / `clean` 只供预先取得受信单次绑定的维护方；普通 CLI 没有此权限，不提供一条可自行开通的命令。到期内容不再交付。没有获准的维护驱动时不要启用需要长期留存与到期清理的真实收件；遇拒绝应让授权方核对范围和期限，不直接从数据库导出正文。停收按上方停用步骤，清理职责仍要安排。

参考：[客服使用范围](../../openspec/specs/miniapp-customer-service/spec.md) · [回调验收参考](../../openspec/changes/archive/2026-11-30-prepare-wechat-callback-dispatch/verification.md#verification) · [客服回复状态](status.md#客服回复反馈与订阅消息)
