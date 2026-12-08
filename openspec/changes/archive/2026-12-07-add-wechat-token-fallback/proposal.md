# Proposal

## Why

本机开发库加真实微信 AppID 验证发现：`POST /cgi-bin/stable_token` 对该 AppID 返回 `40125 invalid appsecret`，而同一 AppID + AppSecret 的 `GET /cgi-bin/token` 返回 200 和可用凭证；用后者调用 `POST /wxa/getwxadevinfo {"action":"getserverdomain"}` 成功读到 `requestdomain` 11 条、`wsrequestdomain` 10 条（`wss://node-*.speedtest.cn:51090`）。当前凭证明缓存只调用稳定端点，`precision_speed_domain_sync` 因此把该应用判成 `no_token`，双栏读取永远无法推进。

部分早期或特殊主体的小程序不支持 `stable_token`，这是 AppID 与端点组合的事实，不是 AppSecret 错误，也不是可以靠重试解决的问题。

## What Changes

- 凭证明缓存新增普通端点 `GET https://api.weixin.qq.com/cgi-bin/token` 作为稳定端点的回退。稳定端点明确拒绝配置（`Configuration`）、未知上游或畸形响应时，同一轮内改取普通端点；限流、日配额、超时、传输失败属于同一主机的共同条件，不换端点。
- 回退决定按应用保存在进程内：某应用一旦确认稳定端点不可用，后续刷新直接走普通端点，不再为必然失败的请求继续消耗稳定端点。
- 两种凭证共用同一缓存、拒绝反馈、提前刷新、安全余量与失效处理；普通端点响应解析为 `access_token` + `expires_in`，错误码映射到现有 `TokenError`。
- 安全不变：仍固定官方 HTTPS、`no_proxy`、不重定向、不重试、限体、有界超时；普通端点的 secret 只进固定端点查询串。
- `precision_speed_domain_sync` 的 `NoToken` 语义保留为「没有凭证缓存或两种方式都拿不到凭证」；`wechat.stable_token` 声明仍是建立凭证缓存与启用能力的前置，但不再等同于必须走稳定端点。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- wechat-openapi-foundation：普通稳定令牌要求补充普通端点回退、按应用端点记忆与统一缓存语义。
- precision-speed-testing：微信双栏读取的凭证获取要求明确回退路径及全部失败时才 `no_token`。

## Impact

影响微信凭证明缓存、`EnabledApp` 凭证获取、`precision_speed_domain_sync` 及其回环用例；文本审核、图片审核、手机号等能力门仍按 `wechat.stable_token` 声明判定，本次不改变其前置语义。真实 AppID 的端点可用性仍需按部署环境实测，不由回环替身证明。
