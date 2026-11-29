# Design

## Context

已签收的微信底座报告（`wechat-core-report.md`，7a83489）验证了微信公开向量与协议；派发基线包含 fd7cfd0 测速目录注册，未改变登录边界。以现有 `Sessions::initialize/resolve`、应用登记和秘密注入为基准。现行社区 B1a 工位未合入；其 `platform::auth` 的 `bearer`、`EnabledApp::id/authenticate`、`Authenticated::{app_id,user_id,revalidate}` 是候选复用，不擅改工作树或再造 actor。

## Goals / Non-Goals

冻结凭据与信任边界，让下游只拿所需数据。无通用总线、强刷、集群单飞或会话 API 变化。

## Decisions

1. 从既有登记及 `miniapp_sessions` 解析提取同一启用绑定，公开键与内部 ID 都解析到唯一应用；新 `wechat` 设置以应用键引用现有绑定，重复、缺失及错配启用项封闭失败。经既有 Bearer 摘要查询绑定有效 `AppId/UserId` 和不透明当前会话引用（非原 bearer，可复验存活）；B1a 合入后核对签名，缺什么才补什么。由可信 actor 或已提交事实验证 `(app_id,user_id)`，再在明确上游操作里临读同应用 OpenID；不把 OpenID 放 actor、DTO、事件或日志。任务需复核同应用主体及域政策，不代造用户会话。原登录仍用 `code2Session`。
2. `POST https://api.weixin.qq.com/cgi-bin/stable_token`，固定 `force_refresh:false`，惰性内存缓存按应用/配置世代隔离。以单调请求起点和返回 `expires_in` 减 30 秒安全余量；提前窗口约两分钟，限制退避和全局并发，不虚增短 TTL。同进程每应用一在途刷新，等待者各自超时/取消；轮换、停用、晚到拒绝按代号 compare-and-invalidate，普通刷新仍返回明确被拒值时隔离退避。只在仍有效且未被拒时可继续用旧票据。拒绝/未发送/未知由端点语义和能否证明出站确定；只读端点逐项允许预算内最多一次补试，副作用不自动重发（包括凭证明确拒绝之后）。不降级传统令牌；无任意主机、重定向、透明重试。固定官方 HTTPS 与本地注入替身分开。
3. 仅 `GET/POST /webhooks/wechat/apps/{app}`；不在 `/api` 归一化错误，不接 Bearer 或云平台头。先选已登记且启用的绑定与独立 Token/EncodingAESKey。GET 用官方 `Token,timestamp,nonce` 签名并逐字节回显解码后 `echostr`，不写库。POST 用 `Token,timestamp,nonce,Encrypt` 验 `msg_signature` 后才用受维护加密原语解密；签名固定时间比较，验官方 32 字节填充、长度、尾段 AppID 和事件中有意义的绑定（`ToUserName` 是原始账号，不是 AppID）。验签不依据外层自报账号；SHA-1 仅用于微信既定协议。外层/解密体上限 64 KiB，查询上限 4 KiB，JSON 深度最多 16；拒绝重复字段、压缩/明文/XML、畸形时间及无合理容差的未来时间；不用固定过去五分钟窗口或 nonce 替代业务去重。参数与密文/明文、密钥、票据不进日志；常量指标与请求 ID 可用。
4. 受验证类型才交窄分派表；启用无 handler 或重复登记应失败。每个域管持久去重和冲突，仅确认提交或已持久判重后回 `200 text/plain success`；明确忽略项可确认，客服流归属未定不得当作可忽略。合成持久消费者独立验收，本底座不建立信封库。采用 [官方推送与公开向量](https://developers.weixin.qq.com/miniprogram/dev/framework/server-ability/message-push.html)、[普通稳定凭证](https://developers.weixin.qq.com/miniprogram/dev/server/API/mp-access-token/api_getstableaccesstoken.html) 和 [客服转发规则](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/customer-message/trans.html)。分析报告另建议路径 `/wechat-callback/{app}`，本规划取与消息报告一致的上述唯一路径。

## 稳定凭证配置

默认不启用。获准启用后，在部署设置中仅引用一个已启用的 `miniapp_sessions.apps[].key`，例如：

```yaml
settings:
  wechat:
    stable_token_apps:
      - example-app
```

多应用逐项列出；未知、停用或重复的键会使启动失败。仍由会话应用登记提供内部 ID、微信 AppID 与 `secret_env`；稳定凭证不接收第二份 AppID 或秘密。启动校对登记后发布同一份进程内缓存，首次有业务需求才向微信取票据。移除键或轮换密钥后重启进程；旧进程退出前仍使用旧配置，停用或泄漏处置时须同时停止旧副本。不承诺跨进程热轮换或同步失效。

## 回调配置与处理器登记

回调默认关闭；路由始终存在，未登记、停用或未配置回调的应用返回 `404`。每项仅引用同一份已启用的小程序登记，不另填微信 AppID，也不读取稳定凭证或验证用户会话：

```yaml
settings:
  wechat_callbacks:
    apps:
      - key: example-app
        token_env: EXAMPLE_WECHAT_CALLBACK_TOKEN
        encoding_aes_key_env: EXAMPLE_WECHAT_CALLBACK_AES_KEY
```

回调 Token、EncodingAESKey 与 AppSecret、微信访问凭证及用户 Bearer 相互独立。配置仅保存秘密引用，部署时为每个应用生成独立的高熵 Token 与 AES Key；启动拒绝缺失、重复或无效的秘密、无效应用引用及启用后没有实际消费者的应用。`settings.wechat` 的稳定凭证配置和未知字段校验不变。修改配置或轮换凭据须重新装配并重启。

业务装配在 `Callbacks::initialize` 前合并一份 `CallbackHandlers` 并放入 `AppContext.shared_store`；按应用键和 `(MsgType, Event)` 登记，重复登记返回错误且须中止启动。M1 登记 `event/wxa_media_check`；K1 和 S2 按各自有明确消费合同的客服消息与订阅事件登记。`CallbackConsumer::receive` 只接收 `VerifiedCallback<AppId>`，按受信应用读取端点 DTO 并持久化；只在事务提交或确认已有持久回执后返回 `Committed` 或 `Duplicate`。业务报文无效可返回 `Malformed`；无法确认持久化返回 `Unavailable`。未明确登记的事件返回 `503`，不能以普通确认代替客服转发；只有明确不需域消费、不影响既有转发的具体类型才登记为忽略。

HTTP 拒绝非 JSON、非 identity 的内容编码，正文按 `Content-Length` 与实际流式字节双重限体。查询拒绝重复与未知参数，解码后回显最多 1024 字节，nonce 与辅助 openid 最多 128 字节；签名为 40 位十六进制。协议允许历史重送，只拒绝超过服务器时间 300 秒的未来时间戳。JSON 根对象计一层；对象与数组各最多 1024 项，键最多 128 字节，内层字符串最多 8192 字节，账号、AppID、消息类型和事件类型最多 128 字节。内部原始账号 `ToUserName` 不替代可信 AppID；媒体审核的内层 `appid` 必须与该 AppID 一致，客服卡片的 `AppId` 属于业务字段。

## Risks / Trade-offs

- 多实例各自刷新、滚动或扩容会放大用量 → 首版独立进程预算，不承诺全局失效同步；先核算所有消费者和副本，严格共享另立项。
- 同 AppID 的 CloudBase 绑定、直接推送和网页客服存在路由竞争 → 核对每种事件实际归属与转发要求、验证可回退切换；普通确认不得替换已部署客服的转发应答。

## Migration Plan

按 [派发图](../../../../docs/miniapp-platform-dispatch-plan.md) 合入，A1 可先准备独占协议缓存，认证/登记/配置接线等 B1a 实际合入交锁。现有入口回归；先合默认关闭代码，再逐应用签收管理者、秘密轮换、出口白名单、HTTPS 域名、推送模式和值班回退。启用前后均无须改登录；故障时关闭受影响能力，不重放未知操作。
