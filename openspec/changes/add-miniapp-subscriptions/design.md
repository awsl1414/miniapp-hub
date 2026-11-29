# Design

## Context

已签收消息报告（messaging-report.md，7a83489）与底座报告共同核对了直连发送与回执。候选生产者是社区指定投稿版本的明确审结，当前只注入已提交的合成业务事实；不改社区生产或客户端项目。

## Goals / Non-Goals

区别用户观察、微信接受请求、可关联的最终结果。无通用消息调度系统、长期模板、营销、已读或真实发送验收。

## Decisions

- 应用/业务语义/配置版本固定一次性模板、参数映射、应用内允许页和落地版本；配置和已归属资源的受信服务端签发意向，意向绑定本人、资源版本、语义、模板配置版本、7 天有效期。宿主替身覆盖用户主动点击时才调用单模板 `wx.requestSubscribeMessage`；不支持、拒绝或封禁不扩大处理能力，不用设置推断余额。
- 唯一 HTTP `PUT /api/v1/apps/{app}/me/subscription-intents/{intent}`，JSON 只接 `{observed_choice}`，枚举 `accept/reject/ban/filter/failed/unsupported`；204 表示已记录，同观察重放 204，不同 409。不存在、不属于本人、已过期或关闭 404，无效/跨应用 bearer 401，额外字段/坏枚举 422；错误信封、请求 ID、no-store。模板及正文无客户端写口，不加公共配置或投递历史 API。
- 内部窄端口只读受信已提交事实，意向与事实前后顺序均可；事实最晚产生后 24 小时发送，与意向期限取更早者。唯一 (app,语义,收件主体,event_key)，模板配置改变不能绕过原键。事务锁定当次授权、应用配置、未撤回和预算并提交尝试后才出站；OpenID 按已归属同应用主体临用。业务事实不依赖消息发送；不同事实的运营预算、最小审计和清理独立，用 Loco 有界 Task 运行。
- queued → dispatching → provider_accepted / rejected / unknown（过期/撤回可停止）。只对明确未出站前失败有界重领；出站开始后不根据超时、崩溃、租约到期、异步失败或转写失败重发。配置换版/可信撤回抑制未出站动作。微信 `43101` 等明确拒绝不送达，发送 `errcode=0` 不证明送达；持久动作和重放期限不靠临时队列记忆。
- 独立消费者处理 popup/change/sent：单对象或数组，无损数值 ID；拒绝胜于同秒歧义，旧观察不能覆盖新取消。已验取消能抑制，但接受不授权业务、不等于余额。不接受任意上报 MsgID。指南称同步返回 MsgID，直连接口表和示例未列；只用可信适配所得准确同应用 ID 关联，复核模板与收件范围；提早回执持久待关联，冲突隔离，未匹配在有限 TTL 内仅诊断，禁止按时间/模板/收件人猜配。

来源：[宿主 API](https://developers.weixin.qq.com/miniprogram/dev/api/open-api/subscribe-message/wx.requestSubscribeMessage.html)、[指南及事件](https://developers.weixin.qq.com/miniprogram/dev/framework/open-ability/subscribe-message.html)、[直连发送](https://developers.weixin.qq.com/miniprogram/dev/server/API/mp-message-management/subscribe-message/api_sendmessage.html)。

## Risks / Trade-offs

- 保守不补发可能漏通知 → 保留受控内部查证，不把未知标失败或以客服替代。
- 精确 ID 缺失可能无法逐条确认 → 逐应用签收实际返回；确需逐条确认而无证据则不开启该生产场景。

## Migration Plan

S1 验意向及合成提交事实，S2 验消费回执。启用前确认真实生产者、模板/类目/字段/额度/真机动作及落地页、作用域、回执与回退；停用保持幂等记录、不补发。
