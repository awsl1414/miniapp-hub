# Design

## 问题定位

真实环境证据：

```
GET  /cgi-bin/token?grant_type=client_credential&appid=wx4019422773c0513e&secret=<...>
     → 200 {"access_token":"110_...","expires_in":7200}
POST /cgi-bin/stable_token  (同一 appid+secret)
     → {"errcode":40125,"errmsg":"invalid appsecret"}
```

同一 AppSecret 在普通端点成功，说明不是秘密错误；`stable_token` 的 `40125` 对该 AppID 等价于「此端点对该主体不可用」。凭证缓存只实现稳定端点的结果，是把端点不可用误判成应用无凭证，最早的失效约束在缓存刷新路径，而不是域名同步任务。

## 回退判定

| 稳定端点失败 | 是否换普通端点 | 理由 |
| --- | --- | --- |
| `Configuration`（含 `40125`） | 是 | 端点/主体组合不成立，另一端点可能可用 |
| `UnexpectedUpstream` / `Malformed` | 是 | 稳定端点协议不成立，普通端点形状不同 |
| `Throttled` / `DailyQuota` / `Busy` / `Timeout` / `Transport` | 否 | 同一主机的共同条件，换端点只放大请求量 |
| `ShortLifetime` / `RejectedToken` / `Saturated` 等缓存侧结论 | 不适用 | 不是端点响应 |

回退只在同一轮刷新内进行，最多一次，不构成重试风暴：稳定端点和普通端点各至多一次，共享原有刷新预算与并发上限。

## 端点记忆

`State` 记录每应用当前使用的端点（默认稳定）。稳定端点明确拒绝配置并成功回退到普通端点后，该应用在进程内固定使用普通端点。普通端点的瞬时失败不改写这一决定，保留「该 AppID 不支持稳定端点」的事实，避免每轮重新打一次必然失败的请求。进程重启后重新从稳定端点探测一次。

## 缓存与安全

- 普通端点与稳定端点共用同一 `Slot`：拒绝指纹、隔离上限、提前刷新、安全余量、`token_for_request` 校验与失效处理保持一致。
- 普通端点响应只接受 `access_token` 非空且无空白/控制字符、`expires_in` 为正整数；错误码 `40001/40002/40013/40125/41002/41004` → `Configuration`，`-1` → `Busy`，`45009` → `DailyQuota`，`45011` → `Throttled`，其余 → `UnexpectedUpstream`。
- 仍使用 `integrations/wechat/http.rs` 的 https-only、`no_proxy`、`redirect none`、`retry never` 与 `read_bounded`；普通端点的 secret 只进固定端点查询串。

## 局部边界

`EnabledApp::stable_token_enabled()` 仍是 `wechat.stable_token` 声明门，文本审核、图片审核、手机号等依赖稳定端点语义的能力不变。域名读取仍以该声明作为建立凭证缓存的前置，但声明不再等同于必须走稳定端点；`NoToken` 只在没有缓存或两种方式都取不到凭证时返回。

## 取舍

- 不为每个应用新增配置开关：普通端点的可用性由端点响应决定，配置开关会引入「该开还是关」的运维负担，且真实环境存在同一部署内混合主体的情况。
- 不做稳定端点与普通端点并发请求：同一 `client_credential` 凭证并发领取既无收益也会放大频控压力。
- 不在普通端点失败后回切稳定端点：回切会让每轮刷新多一次必然失败的请求；进程重启已足以重新探测。
